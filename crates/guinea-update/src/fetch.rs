//! https downloads through the system's `curl`.
use crate::Error;
use std::{
    io::Read,
    process::{Command, Stdio},
};

/// Where answers come from (a test gives its own).
pub trait Fetch {
    /// The body at `url`, at most `max` bytes; `progress` shows curl's
    /// progress bar on the terminal.
    fn get(&self, url: &str, max: u64, progress: bool) -> Result<Vec<u8>, Error>;
}

/// The system's curl: part of Windows 10 1803 and later, and of nearly
/// every Linux.
pub struct Curl;

/// Windows' own curl by its full path, so a `curl.exe` left in another
/// folder never runs instead.
#[cfg(windows)]
fn program() -> std::ffi::OsString {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&root)
        .join(r"System32\curl.exe")
        .into_os_string()
}
#[cfg(not(windows))]
fn program() -> std::ffi::OsString {
    "curl".into()
}

/// https only, also after a redirect; `-q` first: no `.curlrc`, whose
/// options (`insecure`, an output file) could change what this does.
fn arguments(url: &str, max: u64, progress: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "-q",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "5",
        "--user-agent",
        "guinea-note",
        "--connect-timeout",
        "10",
    ]
    .map(String::from)
    .to_vec();
    if progress {
        // A large file: no total limit, but give up when nothing arrives.
        args.extend(
            [
                "--progress-bar",
                "--speed-limit",
                "500",
                "--speed-time",
                "30",
            ]
            .map(Into::into),
        );
    } else {
        args.extend(["--silent", "--max-time", "20"].map(Into::into));
    }
    args.extend(["--max-filesize".into(), max.to_string()]);
    args.extend(["--url".into(), url.into()]);
    args
}

fn failure(code: Option<i32>) -> Error {
    match code {
        Some(5 | 6 | 7 | 28 | 52 | 55 | 56) => Error::Offline,
        Some(22) => Error::Http,
        Some(35 | 51 | 58 | 59 | 60 | 77 | 83 | 90 | 91) => Error::Tls,
        Some(63) => Error::BadAnswer("too large"),
        code => Error::Network(code.unwrap_or(-1)),
    }
}

impl Fetch for Curl {
    fn get(&self, url: &str, max: u64, progress: bool) -> Result<Vec<u8>, Error> {
        if !url.starts_with("https://") {
            return Err(Error::BadAnswer("not https"));
        }
        let mut command = Command::new(program());
        command
            .args(arguments(url, max, progress))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(if progress {
                Stdio::inherit()
            } else {
                Stdio::null()
            });
        #[cfg(windows)]
        if !progress {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: the editor's console stays its own.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Error::NoCurl,
            _ => Error::Io(format!("curl: {error}")),
        })?;
        let mut body = Vec::new();
        let read = child
            .stdout
            .take()
            .expect("piped")
            .take(max + 1)
            .read_to_end(&mut body);
        if read.is_err() || body.len() as u64 > max {
            let _ = child.kill();
            let _ = child.wait();
            read?;
            return Err(Error::BadAnswer("too large"));
        }
        let status = child.wait()?;
        if !status.success() {
            return Err(failure(status.code()));
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_gets_https_only_options_and_reads_no_config_file() {
        let args = arguments("https://example.org/a", 10, false);
        assert_eq!(args[0], "-q");
        let after = |name: &str| {
            let at = args.iter().position(|a| a == name).unwrap();
            args[at + 1].clone()
        };
        assert_eq!(after("--proto"), "=https");
        assert_eq!(after("--proto-redir"), "=https");
        assert_eq!(after("--max-filesize"), "10");
        assert_eq!(after("--url"), "https://example.org/a");
        // Nothing about this computer or this copy is sent.
        assert_eq!(after("--user-agent"), "guinea-note");
        assert!(!args.iter().any(|a| a.contains(env!("CARGO_PKG_VERSION"))));
        assert!(!args.iter().any(|a| a == "--insecure" || a == "-k"));
        assert_eq!(
            Curl.get("http://example.org/a", 10, false),
            Err(Error::BadAnswer("not https"))
        );
    }

    #[test]
    fn curl_failures_are_told_apart() {
        assert_eq!(failure(Some(6)), Error::Offline);
        assert_eq!(failure(Some(28)), Error::Offline);
        assert_eq!(failure(Some(22)), Error::Http);
        assert_eq!(failure(Some(60)), Error::Tls);
        assert_eq!(failure(Some(2)), Error::Network(2));
        assert_eq!(failure(None), Error::Network(-1));
    }
}
