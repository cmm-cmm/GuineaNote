//! How this copy was installed.
use crate::{OFFICIAL_BUILD, REPOSITORY, Version};
use std::path::{Path, PathBuf};

/// Set by the npm launcher: `global`, `npx` or `local`.
const NPM: &str = "GUINEANOTE_NPM";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// The program of an unpacked release archive.
    Archive(PathBuf),
    /// `npm install -g guinea-note`.
    NpmGlobal,
    /// `npx guinea-note`: npm's cache.
    Npx,
    /// Another node package manager, or a project's own `node_modules`.
    NpmOther,
    /// Built from source.
    Source,
}

/// The running program's install.
pub fn detect() -> Install {
    let program = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .ok();
    let npm = std::env::var(NPM).ok();
    classify(program.as_deref(), npm.as_deref(), OFFICIAL_BUILD)
}

fn classify(program: Option<&Path>, npm: Option<&str>, official: bool) -> Install {
    let Some(program) = program else {
        return Install::Source;
    };
    // The variable alone is not enough: a program started from an editor
    // that npm installed would inherit it.
    let in_npm = program
        .components()
        .any(|part| part.as_os_str() == "node_modules");
    if in_npm {
        return match npm {
            Some("global") => Install::NpmGlobal,
            Some("npx") => Install::Npx,
            _ => Install::NpmOther,
        };
    }
    if official {
        Install::Archive(program.to_path_buf())
    } else {
        Install::Source
    }
}

impl Install {
    pub fn from_npm(&self) -> bool {
        matches!(self, Self::NpmGlobal | Self::Npx | Self::NpmOther)
    }

    /// "Update now" does it; the others are told [`Install::command`].
    pub fn updates_itself(&self) -> bool {
        matches!(self, Self::Archive(_) | Self::NpmGlobal)
    }

    /// The command that updates this install by hand (for an archive: the
    /// page to download from).
    pub fn command(&self, version: Version) -> String {
        match self {
            Self::Archive(_) => version.page(),
            Self::NpmGlobal => "npm install -g guinea-note@latest".into(),
            Self::Npx => "npx guinea-note@latest".into(),
            Self::NpmOther => "npm install guinea-note@latest".into(),
            Self::Source => {
                format!("cargo install --git {REPOSITORY} --tag v{version} --locked guineanote")
            }
        }
    }

    pub fn name(&self, vi: bool) -> &'static str {
        match (self, vi) {
            (Self::Archive(_), false) => "downloaded release",
            (Self::Archive(_), true) => "bản tải về",
            (Self::NpmGlobal, _) => "npm (global)",
            (Self::Npx, _) => "npx",
            (Self::NpmOther, false) => "node_modules of a project or another package manager",
            (Self::NpmOther, true) => "node_modules của dự án hoặc trình quản lý gói khác",
            (Self::Source, false) => "built from source",
            (Self::Source, true) => "tự build từ mã nguồn",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_are_told_apart_by_place_launcher_and_build() {
        let npm = Path::new(
            "/usr/lib/node_modules/guinea-note/node_modules/@cmm_cmm/guinea-note-linux-x64/bin/guinea",
        );
        let plain = Path::new("/home/an/bin/guinea");
        assert_eq!(
            classify(Some(npm), Some("global"), true),
            Install::NpmGlobal
        );
        assert_eq!(classify(Some(npm), Some("npx"), true), Install::Npx);
        assert_eq!(classify(Some(npm), Some("local"), true), Install::NpmOther);
        // The program started directly, without the launcher.
        assert_eq!(classify(Some(npm), None, true), Install::NpmOther);
        // The variable inherited by another copy changes nothing.
        assert_eq!(
            classify(Some(plain), Some("global"), true),
            Install::Archive(plain.into())
        );
        assert_eq!(classify(Some(plain), None, false), Install::Source);
        assert_eq!(classify(None, None, true), Install::Source);
        assert!(Install::Archive(plain.into()).updates_itself());
        assert!(!Install::Npx.updates_itself());
        assert!(
            Install::Source
                .command(Version(1, 2, 3))
                .contains("--tag v1.2.3 ")
        );
    }
}
