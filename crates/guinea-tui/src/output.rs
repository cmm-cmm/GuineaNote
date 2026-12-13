//! Terminal output: one write per frame, inside a synchronized update.
//!
//! The standard output handle buffers 1 KiB, so a full-screen frame went to
//! the terminal as a dozen writes, and a slow terminal (the Windows console
//! above all) could show the top of a new frame over the bottom of the old
//! one. Frames are now collected here and sent in one write, wrapped in
//! synchronized-update marks (DEC mode 2026) that terminals supporting them
//! use to show the frame only once it is complete. Terminals without the mode
//! ignore it.

use std::cell::Cell;
use std::io::{self, Write};
use std::rc::Rc;

const BEGIN_SYNC: &[u8] = b"\x1b[?2026h";
const END_SYNC: &[u8] = b"\x1b[?2026l";

pub struct FrameWriter<W: Write> {
    inner: W,
    buffer: Vec<u8>,
    frame: Frame,
}

/// Opens and closes frames on a [`FrameWriter`] that the terminal backend
/// owns: inside a frame, flushes wait for [`Frame::end`].
#[derive(Clone)]
pub struct Frame {
    open: Rc<Cell<bool>>,
    /// Escape sequences reach a terminal that understands them. A Windows
    /// console in legacy mode does not: commands then run through the
    /// console API between flushes, so frames are neither held nor marked.
    vt: bool,
}

impl Frame {
    pub fn begin(&self, out: &mut impl Write) -> io::Result<()> {
        if self.vt {
            out.write_all(BEGIN_SYNC)?;
            self.open.set(true);
        }
        Ok(())
    }

    pub fn end(&self, out: &mut impl Write) -> io::Result<()> {
        if self.open.replace(false) {
            out.write_all(END_SYNC)?;
        }
        out.flush()
    }
}

impl<W: Write> FrameWriter<W> {
    pub fn new(inner: W, vt: bool) -> (Self, Frame) {
        let frame = Frame {
            open: Rc::new(Cell::new(false)),
            vt,
        };
        let writer = Self {
            inner,
            buffer: Vec::with_capacity(64 * 1024),
            frame: frame.clone(),
        };
        (writer, frame)
    }

    fn send(&mut self) -> io::Result<()> {
        if !self.buffer.is_empty() {
            let result = self.inner.write_all(&self.buffer);
            self.buffer.clear();
            result?;
        }
        self.inner.flush()
    }
}

impl<W: Write> Write for FrameWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.frame.open.get() {
            Ok(())
        } else {
            self.send()
        }
    }
}

impl<W: Write> Drop for FrameWriter<W> {
    fn drop(&mut self) {
        // A frame cut short by a panic would land on the restored screen.
        if !std::thread::panicking() {
            if self.frame.open.replace(false) {
                self.buffer.extend_from_slice(END_SYNC);
            }
            let _ = self.send();
        }
    }
}

/// Whether the terminal takes escape sequences (always outside Windows).
pub fn virtual_terminal() -> bool {
    #[cfg(windows)]
    {
        crossterm::ansi_support::supports_ansi()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        writes: Vec<Vec<u8>>,
        flushes: usize,
    }
    impl Write for &mut Recorder {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.writes.push(bytes.to_vec());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    #[test]
    fn a_frame_is_one_marked_write_and_flushes_inside_it_wait() {
        let mut recorder = Recorder::default();
        {
            let (mut out, frame) = FrameWriter::new(&mut recorder, true);
            frame.begin(&mut out).unwrap();
            out.write_all(b"row one").unwrap();
            out.flush().unwrap();
            out.write_all(b"row two").unwrap();
            out.flush().unwrap();
            frame.end(&mut out).unwrap();
            out.write_all(b"osc").unwrap();
            out.flush().unwrap();
        }
        assert_eq!(
            recorder.writes,
            [
                b"\x1b[?2026hrow onerow two\x1b[?2026l".to_vec(),
                b"osc".to_vec()
            ]
        );
        assert_eq!(recorder.flushes, 2 + 1);
    }

    #[test]
    fn legacy_consoles_get_plain_flushes_and_no_marks() {
        let mut recorder = Recorder::default();
        {
            let (mut out, frame) = FrameWriter::new(&mut recorder, false);
            frame.begin(&mut out).unwrap();
            out.write_all(b"text").unwrap();
            out.flush().unwrap();
            out.write_all(b"more").unwrap();
            frame.end(&mut out).unwrap();
        }
        assert_eq!(recorder.writes, [b"text".to_vec(), b"more".to_vec()]);
    }

    #[test]
    fn an_unfinished_frame_is_closed_on_drop_but_not_after_a_panic() {
        let mut recorder = Recorder::default();
        {
            let (mut out, frame) = FrameWriter::new(&mut recorder, true);
            frame.begin(&mut out).unwrap();
            out.write_all(b"x").unwrap();
        }
        assert_eq!(recorder.writes, [b"\x1b[?2026hx\x1b[?2026l".to_vec()]);
        let mut recorder = Recorder::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (mut out, frame) = FrameWriter::new(&mut recorder, true);
            frame.begin(&mut out).unwrap();
            out.write_all(b"half").unwrap();
            panic!("draw failed");
        }));
        assert!(result.is_err());
        assert!(recorder.writes.is_empty());
    }
}
