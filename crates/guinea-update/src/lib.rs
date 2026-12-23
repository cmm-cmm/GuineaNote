//! Is there a newer Guinea Note, and how does this copy get it?
//!
//! * **Which version is out** comes from the GitHub release's
//!   `release-manifest.json` (unpacked archives, source builds) or from the
//!   npm registry (npm installs, so a version is offered only once npm has
//!   it). Nothing about this computer is sent: no version, no identifier.
//! * **Network** is the system's `curl` over https (`fetch.rs`), so there is
//!   no TLS stack in the editor and the system's certificates and proxy
//!   variables apply.
//! * **An unpacked release** is updated in place: download, check the
//!   SHA-256 of the archive and of every file, start the new program once
//!   (`--version`), then swap the files, putting the old ones back if any
//!   step fails (`archive.rs`).
//! * **npm** updates its own installs. The npm launcher does that after the
//!   editor has ended, because Windows cannot replace a running program: the
//!   program exits with [`NPM_UPDATE_EXIT`] and `bin/guinea.js` takes over.
//! * Anything else (a build from source, a project's `node_modules`, `npx`)
//!   is only told the command to run.
mod archive;
mod fetch;
mod install;
mod unpack;

pub use archive::{Step, clean_up, update};
pub use fetch::{Curl, Fetch};
pub use install::{Install, detect};

use std::{fmt, path::PathBuf};

/// Built by the release workflow (or `scripts/release/linux-musl.sh`): only
/// these programs check for updates by themselves and replace themselves.
pub const OFFICIAL_BUILD: bool = option_env!("GUINEANOTE_OFFICIAL_BUILD").is_some();

/// Exit code that asks the npm launcher to run `npm install -g` and start
/// the editor again (`packaging/npm/guinea-note/bin/guinea.js`).
pub const NPM_UPDATE_EXIT: u8 = 86;

pub const REPOSITORY: &str = "https://github.com/cmm-cmm/GuineaNote";
const NPM_LATEST: &str = "https://registry.npmjs.org/guinea-note/latest";

/// A released version, `major.minor.patch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// This program's version.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self(0, 0, 0))
    }

    /// Strictly three numbers: releases have no other form, and the text
    /// becomes part of a URL and a file name.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            (!part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit()))
                .then(|| part.parse().ok())
                .flatten()
        });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }

    /// The release page with this version's notes and downloads.
    pub fn page(self) -> String {
        format!("{REPOSITORY}/releases/tag/v{self}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `curl` is not on this computer.
    NoCurl,
    /// No connection, unknown host or no answer in time.
    Offline,
    /// The server answered with an error (404, 500 …).
    Http,
    /// The certificate or TLS connection was refused.
    Tls,
    /// Another curl failure: its exit code.
    Network(i32),
    /// The answer is not what a Guinea Note release looks like.
    BadAnswer(&'static str),
    /// The download does not match the release's SHA-256.
    Checksum(String),
    /// This folder cannot be written by this user.
    NotWritable(PathBuf),
    /// The downloaded program does not start here.
    DoesNotStart(String),
    /// No release for this kind of computer.
    NoBuild,
    /// This copy is not one that can replace itself.
    NotSupported,
    Io(String),
}

impl Error {
    pub fn describe(&self, vi: bool) -> String {
        let t = |en: String, vi_text: String| if vi { vi_text } else { en };
        match self {
            Error::NoCurl => t(
                "curl is needed to look for a new version and was not found".into(),
                "Cần curl để kiểm tra bản mới, nhưng máy này không có".into(),
            ),
            Error::Offline => t(
                "No connection to the release server; try again when online".into(),
                "Không kết nối được máy chủ phát hành; thử lại khi có mạng".into(),
            ),
            Error::Http => t(
                "The release server answered with an error; try again later".into(),
                "Máy chủ phát hành báo lỗi; thử lại sau".into(),
            ),
            Error::Tls => t(
                "The secure connection to the release server was refused (certificate)".into(),
                "Kết nối bảo mật tới máy chủ phát hành bị từ chối (chứng chỉ)".into(),
            ),
            Error::Network(code) => t(
                format!("The download failed (curl error {code})"),
                format!("Tải không thành công (curl lỗi {code})"),
            ),
            Error::BadAnswer(what) => t(
                format!("The release data could not be read ({what})"),
                format!("Không đọc được dữ liệu bản phát hành ({what})"),
            ),
            Error::Checksum(name) => t(
                format!("{name} does not match its SHA-256; nothing was changed"),
                format!("{name} không khớp mã SHA-256; chưa thay đổi gì"),
            ),
            Error::NotWritable(folder) => t(
                format!(
                    "{} cannot be written by this user; nothing was changed",
                    folder.display()
                ),
                format!(
                    "Tài khoản này không ghi được vào {}; chưa thay đổi gì",
                    folder.display()
                ),
            ),
            Error::DoesNotStart(why) => t(
                format!("The new version does not start here ({why}); nothing was changed"),
                format!("Bản mới không chạy được trên máy này ({why}); chưa thay đổi gì"),
            ),
            Error::NoBuild => t(
                "The latest release has no build for this computer".into(),
                "Bản phát hành mới nhất không có bản cho máy này".into(),
            ),
            Error::NotSupported => t(
                "This copy cannot update itself".into(),
                "Bản này không tự cập nhật được".into(),
            ),
            Error::Io(error) => t(
                format!("{error}; the previous version is kept"),
                format!("{error}; bản cũ được giữ lại"),
            ),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// The latest version this kind of install can get.
pub fn latest(install: &Install, fetch: &dyn Fetch) -> Result<Version, Error> {
    if install.from_npm() {
        let answer = fetch.get(NPM_LATEST, 1024 * 1024, false)?;
        let value: serde_json::Value =
            serde_json::from_slice(&answer).map_err(|_| Error::BadAnswer("npm"))?;
        value["version"]
            .as_str()
            .and_then(Version::parse)
            .ok_or(Error::BadAnswer("npm version"))
    } else {
        archive::manifest(fetch).map(|manifest| manifest.version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_three_numbers_and_compare_by_value() {
        assert_eq!(Version::parse("0.4.3"), Some(Version(0, 4, 3)));
        assert!(Version::parse("0.10.0") > Version::parse("0.9.12"));
        assert!(Version::parse("1.0.0") > Version::parse("0.99.99"));
        assert_eq!(Version(0, 10, 2).to_string(), "0.10.2");
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1.2.3-rc1",
            "1.2.x",
            "1..3",
            "+1.2.3",
            "1.2.3/../x",
            "99999999999.0.0",
            " 1.2.3",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    struct Answer(&'static str, &'static str);
    impl Fetch for Answer {
        fn get(&self, url: &str, _: u64, _: bool) -> Result<Vec<u8>, Error> {
            assert_eq!(url, self.0);
            Ok(self.1.as_bytes().to_vec())
        }
    }

    #[test]
    fn npm_installs_ask_npm_and_the_others_the_release_page() {
        let npm = Answer(NPM_LATEST, r#"{"name":"guinea-note","version":"9.8.7"}"#);
        assert_eq!(latest(&Install::NpmGlobal, &npm), Ok(Version(9, 8, 7)));
        assert_eq!(latest(&Install::Npx, &npm), Ok(Version(9, 8, 7)));
        let odd = Answer(NPM_LATEST, r#"{"version":"9.8.7-beta"}"#);
        assert!(matches!(
            latest(&Install::NpmGlobal, &odd),
            Err(Error::BadAnswer(_))
        ));
        let github = Answer(
            "https://github.com/cmm-cmm/GuineaNote/releases/latest/download/release-manifest.json",
            r#"{"name":"guinea","version":"9.8.7","targets":{}}"#,
        );
        assert_eq!(latest(&Install::Source, &github), Ok(Version(9, 8, 7)));
    }
}
