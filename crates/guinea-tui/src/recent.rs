//! Recently opened files (Notepad++ File → Recent Files): the last
//! [`MAX`] paths opened or saved, newest first, stored beside the session file
//! and shown by the file picker (Ctrl+R) and F2 `open-recent`. Only paths are
//! stored; nothing leaves the machine. Like the session it is written on a
//! normal exit, merged with what another instance may have written meanwhile.
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const MAX: usize = 20;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Stored {
    version: u32,
    files: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Recent {
    path: Option<PathBuf>,
    files: Vec<PathBuf>,
    /// Removed this run, so a merge with the stored list does not bring
    /// them back.
    removed: Vec<PathBuf>,
    changed: bool,
}

/// `recent.toml` beside the session file (none when sessions are off).
pub fn path(session: Option<&Path>) -> Option<PathBuf> {
    session.map(|p| p.with_file_name("recent.toml"))
}

fn read(path: &Path) -> Vec<PathBuf> {
    let stored = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str::<Stored>(&text).ok())
        .unwrap_or_default();
    let mut files = Vec::new();
    for file in stored.files {
        if files.len() == MAX {
            break;
        }
        if file.is_absolute() && !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

impl Recent {
    /// Reads the list; a missing or damaged file gives an empty one.
    pub fn load(path: Option<PathBuf>) -> Self {
        let files = path.as_deref().map(read).unwrap_or_default();
        Self {
            path,
            files,
            ..Self::default()
        }
    }

    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// `path` was opened or saved: it moves to the front. Paths are kept as
    /// the user would type them (no `\\?\` on Windows); non-UTF-8 paths
    /// cannot be stored in TOML and are skipped. No filesystem access.
    pub fn touch(&mut self, path: &Path) {
        let path = crate::paths::display(path);
        if path.to_str().is_none() || !path.is_absolute() {
            return;
        }
        if self.files.first() == Some(&path) {
            return;
        }
        self.files.retain(|p| *p != path);
        self.removed.retain(|p| *p != path);
        self.files.insert(0, path);
        self.files.truncate(MAX);
        self.changed = true;
    }

    pub fn remove(&mut self, path: &Path) {
        let before = self.files.len();
        self.files.retain(|p| p != path);
        if self.files.len() != before {
            self.removed.push(path.to_path_buf());
            self.changed = true;
        }
    }

    /// Writes the list atomically if it changed this run: this run's order
    /// first, then entries another instance stored meanwhile.
    pub fn save(&self) -> io::Result<()> {
        let Some(path) = self.path.as_deref().filter(|_| self.changed) else {
            return Ok(());
        };
        let mut files = self.files.clone();
        for file in read(path) {
            if files.len() == MAX {
                break;
            }
            if !files.contains(&file) && !self.removed.contains(&file) {
                files.push(file);
            }
        }
        let text = toml::to_string(&Stored { version: 1, files }).map_err(io::Error::other)?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_bounded_and_merged_with_another_instance() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("recent.toml");
        let file = |name: &str| dir.path().join(name);
        let mut first = Recent::load(Some(store.clone()));
        assert!(first.files().is_empty());
        first.touch(&file("a.txt"));
        first.touch(&file("Việt b.md"));
        first.touch(&file("a.txt"));
        assert_eq!(first.files(), [file("a.txt"), file("Việt b.md")]);
        first.touch(Path::new("relative.txt"));
        assert_eq!(first.files().len(), 2, "relative paths are not stored");
        // Another instance stored its own list meanwhile.
        let mut other = Recent::load(Some(store.clone()));
        other.touch(&file("c.txt"));
        other.touch(&file("Việt b.md"));
        other.save().unwrap();
        first.remove(&file("Việt b.md"));
        first.save().unwrap();
        let loaded = Recent::load(Some(store.clone()));
        assert_eq!(
            loaded.files(),
            [file("a.txt"), file("c.txt")],
            "removed here stays removed; the other instance's file is kept"
        );
        // Bounded to MAX, newest first.
        let mut many = Recent::load(Some(store.clone()));
        for n in 0..MAX + 5 {
            many.touch(&file(&format!("{n}.txt")));
        }
        assert_eq!(many.files().len(), MAX);
        assert_eq!(many.files()[0], file(&format!("{}.txt", MAX + 4)));
        many.save().unwrap();
        assert_eq!(Recent::load(Some(store)).files().len(), MAX);
    }

    #[test]
    fn unchanged_lists_are_not_written_and_damage_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("recent.toml");
        Recent::load(Some(store.clone())).save().unwrap();
        assert!(!store.exists(), "nothing changed, nothing written");
        std::fs::write(&store, "files = 3\n[[[").unwrap();
        assert!(Recent::load(Some(store.clone())).files().is_empty());
        let mut none = Recent::load(None);
        none.touch(&dir.path().join("a.txt"));
        none.save().unwrap();
        assert_eq!(path(Some(&dir.path().join("session.toml"))), Some(store));
    }
}
