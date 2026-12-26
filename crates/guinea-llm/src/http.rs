//! A minimal HTTP/1.1 client over `std::net::TcpStream`, enough for one
//! request to a local server: a request with `Content-Length`, then a
//! response read with its status, headers and a body that is chunked,
//! sized or ends when the server closes.
//!
//! Every read waits at most [`TICK`], so a cancel is seen within that time
//! and the stage deadlines (first byte, gap between bytes) are exact. No
//! proxy settings are read and redirects are not followed: the request goes
//! to the local address it names and nowhere else.
use crate::{Endpoint, Error, Stage};
use std::{
    io::{ErrorKind, Read, Write},
    net::{Shutdown, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(crate) const TICK: Duration = Duration::from_millis(50);
/// Status line and headers together.
const MAX_HEAD: usize = 64 * 1024;
/// An error body is read up to this size for its message.
pub(crate) const MAX_ERROR_BODY: usize = 64 * 1024;

pub(crate) struct Conn {
    stream: TcpStream,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framing {
    Chunked,
    Length(u64),
    Close,
}

pub(crate) struct Head {
    pub status: u16,
    pub framing: Framing,
    pub content_type: String,
}

/// How long the response may take: until the first byte, and between later
/// bytes once something arrived.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wait {
    pub first: Duration,
    pub idle: Duration,
}

/// What the caller of [`Conn::body`] waits for now.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Waiting {
    /// The first content; since when, if the server said since the response
    /// began that it is at work on the prompt.
    First(Option<Instant>),
    /// The next part of it.
    Next,
}

impl Conn {
    pub(crate) fn open(
        endpoint: &Endpoint,
        connect: Duration,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // On loopback a closed port is refused at once on Linux, but Windows
        // retries for about two seconds and then times out: either way
        // nothing is listening there. A name may give several addresses.
        let addresses = endpoint.resolve()?;
        let mut last = String::new();
        let mut stream = None;
        for address in addresses {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            match TcpStream::connect_timeout(&address, connect) {
                Ok(s) => {
                    stream = Some(s);
                    break;
                }
                Err(e) => last = e.to_string(),
            }
        }
        let Some(stream) = stream else {
            return Err(Error::Unreachable {
                endpoint: endpoint.to_string(),
                detail: last,
            });
        };
        stream.set_nodelay(true).ok();
        stream
            .set_read_timeout(Some(TICK))
            .map_err(|e| Error::Io(e.to_string()))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| Error::Io(e.to_string()))?;
        Ok(Self {
            stream,
            buf: Vec::with_capacity(16 * 1024),
            pos: 0,
            eof: false,
        })
    }

    pub(crate) fn send(
        &mut self,
        endpoint: &Endpoint,
        method: &str,
        target: &str,
        body: Option<&[u8]>,
    ) -> Result<(), Error> {
        let mut head = format!(
            "{method} {target} HTTP/1.1\r\nHost: {}\r\nUser-Agent: guinea-note\r\nAccept: text/event-stream, application/json\r\nConnection: close\r\n",
            endpoint.authority()
        );
        if let Some(body) = body {
            head.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        head.push_str("\r\n");
        let write = |stream: &mut TcpStream, bytes: &[u8]| {
            stream
                .write_all(bytes)
                .map_err(|e| Error::Io(e.to_string()))
        };
        write(&mut self.stream, head.as_bytes())?;
        if let Some(body) = body {
            write(&mut self.stream, body)?;
        }
        self.stream.flush().map_err(|e| Error::Io(e.to_string()))
    }

    /// Reads more bytes into the buffer; `Ok(0)` at the end of the stream.
    fn fill(
        &mut self,
        deadline: Instant,
        stage: Stage,
        cancel: &AtomicBool,
    ) -> Result<usize, Error> {
        if self.eof {
            return Ok(0);
        }
        if self.pos > 0 && self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        }
        let mut chunk = [0u8; 16 * 1024];
        loop {
            if cancel.load(Ordering::Acquire) {
                let _ = self.stream.shutdown(Shutdown::Both);
                return Err(Error::Cancelled);
            }
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    self.eof = true;
                    return Ok(0);
                }
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    return Ok(n);
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if Instant::now() >= deadline {
                        let _ = self.stream.shutdown(Shutdown::Both);
                        return Err(Error::Timeout { stage, seconds: 0 });
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                    ) =>
                {
                    self.eof = true;
                    return Ok(0);
                }
                Err(e) => return Err(Error::Io(e.to_string())),
            }
        }
    }

    fn pending(&self) -> &[u8] {
        &self.buf[self.pos..]
    }

    /// One CRLF- (or LF-) terminated line, without its ending.
    fn line(
        &mut self,
        limit: usize,
        deadline: Instant,
        stage: Stage,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, Error> {
        loop {
            if let Some(at) = self.pending().iter().position(|b| *b == b'\n') {
                let mut line = self.pending()[..at].to_vec();
                self.pos += at + 1;
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return Ok(line);
            }
            if self.pending().len() > limit {
                return Err(Error::Protocol("header line too long".into()));
            }
            if self.fill(deadline, stage, cancel)? == 0 {
                return Err(Error::Protocol("connection closed early".into()));
            }
        }
    }

    pub(crate) fn head(&mut self, wait: Wait, cancel: &AtomicBool) -> Result<Head, Error> {
        let deadline = Instant::now() + wait.first;
        let mut used = 0;
        // 1xx responses (100 Continue) come before the real one.
        loop {
            let line = self.line(MAX_HEAD, deadline, Stage::FirstToken, cancel)?;
            used += line.len();
            let text = String::from_utf8_lossy(&line);
            let mut parts = text.split_whitespace();
            let version = parts.next().unwrap_or("");
            if !version.starts_with("HTTP/1.") {
                return Err(Error::Protocol(format!(
                    "not an HTTP response: {}",
                    clip(&text, 60)
                )));
            }
            let status: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let mut framing = Framing::Close;
            let mut content_type = String::new();
            loop {
                let line = self.line(MAX_HEAD, deadline, Stage::FirstToken, cancel)?;
                used += line.len();
                if used > MAX_HEAD {
                    return Err(Error::Protocol("response headers too large".into()));
                }
                if line.is_empty() {
                    break;
                }
                let text = String::from_utf8_lossy(&line);
                let Some((name, value)) = text.split_once(':') else {
                    continue;
                };
                let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
                match name.as_str() {
                    "transfer-encoding" if value.to_ascii_lowercase().contains("chunked") => {
                        framing = Framing::Chunked
                    }
                    "content-length" if framing != Framing::Chunked => {
                        if let Ok(n) = value.parse() {
                            framing = Framing::Length(n);
                        }
                    }
                    "content-type" => content_type = value.to_ascii_lowercase(),
                    _ => {}
                }
            }
            if !(100..200).contains(&status) {
                return Ok(Head {
                    status,
                    framing,
                    content_type,
                });
            }
        }
    }

    /// Streams the body to `sink` until it ends, `sink` asks to stop
    /// (returns `false`) or a deadline passes. `waiting` tells whether the
    /// caller has seen content yet: before that the first-byte wait applies
    /// to every gap (a model may still be loading), after it the idle wait.
    pub(crate) fn body(
        &mut self,
        framing: Framing,
        wait: Wait,
        cancel: &AtomicBool,
        waiting: &dyn Fn() -> Waiting,
        sink: &mut dyn FnMut(&[u8]) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        let started = Instant::now();
        let mut last = Instant::now();
        let deadline = |last: Instant| match waiting() {
            Waiting::Next => (last + wait.idle, Stage::Idle),
            Waiting::First(since) => (
                since.map_or(started, |at| at.max(started)) + wait.first,
                Stage::FirstToken,
            ),
        };
        match framing {
            Framing::Length(mut left) => {
                while left > 0 {
                    if self.pending().is_empty() {
                        let (at, stage) = deadline(last);
                        if self.fill(at, stage, cancel)? == 0 {
                            return Ok(());
                        }
                        last = Instant::now();
                    }
                    let take = (self.pending().len() as u64).min(left) as usize;
                    let bytes = self.pending()[..take].to_vec();
                    self.pos += take;
                    left -= take as u64;
                    if !sink(&bytes)? {
                        return Ok(());
                    }
                }
                Ok(())
            }
            Framing::Close => loop {
                if self.pending().is_empty() {
                    let (at, stage) = deadline(last);
                    if self.fill(at, stage, cancel)? == 0 {
                        return Ok(());
                    }
                    last = Instant::now();
                }
                let bytes = self.pending().to_vec();
                self.pos = self.buf.len();
                if !sink(&bytes)? {
                    return Ok(());
                }
            },
            Framing::Chunked => loop {
                let (at, stage) = deadline(last);
                let size_line = self.line(1024, at, stage, cancel)?;
                last = Instant::now();
                let size_text = String::from_utf8_lossy(&size_line);
                let size_text = size_text.split(';').next().unwrap_or("").trim();
                let mut left = u64::from_str_radix(size_text, 16)
                    .map_err(|_| Error::Protocol("bad chunk size".into()))?;
                if left == 0 {
                    return Ok(());
                }
                while left > 0 {
                    if self.pending().is_empty() {
                        let (at, stage) = deadline(last);
                        if self.fill(at, stage, cancel)? == 0 {
                            return Err(Error::Protocol("connection closed inside a chunk".into()));
                        }
                        last = Instant::now();
                    }
                    let take = (self.pending().len() as u64).min(left) as usize;
                    let bytes = self.pending()[..take].to_vec();
                    self.pos += take;
                    left -= take as u64;
                    if !sink(&bytes)? {
                        return Ok(());
                    }
                }
                // The CRLF after the chunk data.
                let (at, stage) = deadline(last);
                self.line(16, at, stage, cancel)?;
            },
        }
    }

    pub(crate) fn close(self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

pub(crate) fn clip(text: &str, chars: usize) -> String {
    let mut out: String = text.chars().take(chars).collect();
    if text.chars().count() > chars {
        out.push('…');
    }
    out
}
