//! Notepad++-style "remember current session": the open file tabs, each
//! caret position and the active tab are written on a normal exit and reopened
//! by a later launch without file arguments. Unsaved text never lives here:
//! with hot exit, each unsaved tab's text is a recovery draft (kept instead of
//! discarded) and the session only names that draft, its file and its place
//! among the tabs, so the next launch reopens the tabs in order as they were.
use crate::app::Tab;
use guinea_core::Fingerprint;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

/// Upper bound on restored tabs, so a damaged file cannot queue unbounded work.
const MAX_FILES: usize = 64;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Stored {
    version: u32,
    /// Index into `files` of the active tab, if it was a file tab (read by
    /// 0.1.11 and earlier, which know only `files`).
    active: Option<usize>,
    files: Vec<Entry>,
    /// Place (`at`) of the active tab among every restored tab.
    active_tab: Option<usize>,
    /// Unsaved tabs kept by hot exit.
    drafts: Vec<Draft>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub struct Entry {
    pub path: PathBuf,
    /// 0-based line.
    pub line: usize,
    /// 0-based grapheme column, matching Go to line.
    pub column: usize,
    /// Place among every restored tab (absent before hot exit: file order).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<usize>,
}

/// An unsaved tab kept by hot exit: its recovery draft, the file it edits
/// (none for an untitled tab) and that file's fingerprint when the edits
/// began, so saving still refuses to overwrite a file changed meanwhile.
#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub struct Draft {
    pub checkpoint: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    pub at: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<StoredFingerprint>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
struct StoredFingerprint {
    size: u64,
    /// Seconds and nanoseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modified: Option<(u64, u32)>,
    /// XXH3-128 as 32 hex digits.
    hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<[u64; 2]>,
}

impl StoredFingerprint {
    fn of(fingerprint: &Fingerprint) -> Self {
        Self {
            size: fingerprint.size,
            modified: fingerprint
                .modified
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .map(|d| (d.as_secs(), d.subsec_nanos())),
            hash: fingerprint
                .hash
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            identity: fingerprint.identity,
        }
    }

    fn fingerprint(&self) -> Option<Fingerprint> {
        if self.hash.len() != 32 || !self.hash.is_ascii() {
            return None;
        }
        let mut hash = [0u8; 16];
        for (i, byte) in hash.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&self.hash[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Fingerprint {
            size: self.size,
            modified: self
                .modified
                .and_then(|(s, n)| UNIX_EPOCH.checked_add(Duration::new(s, n.min(999_999_999)))),
            hash,
            identity: self.identity,
        })
    }
}

/// Where the session lives: `GUINEANOTE_SESSION`; next to explicit
/// preferences (PTY fixtures stay self-contained); else the per-user state
/// directory used by recovery drafts.
pub fn path(preferences: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("GUINEANOTE_SESSION") {
        return Some(path.into());
    }
    if std::env::var_os("GUINEANOTE_PREFERENCES").is_some() {
        return preferences.and_then(|p| p.parent().map(|p| p.join("session.toml")));
    }
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")));
    base.map(|p| p.join("GuineaNote/session.toml"))
}

/// What a kept draft restores onto its recovered document.
pub struct DraftTarget {
    pub path: Option<PathBuf>,
    pub fingerprint: Option<Fingerprint>,
}

/// Files to reopen and the positions to restore once each has opened.
#[derive(Debug, Default)]
pub struct Restore {
    /// Path → (line, column, place among the tabs).
    positions: HashMap<PathBuf, (usize, usize, usize)>,
    active: Option<PathBuf>,
    /// Files not yet opened (or failed); `active` is applied when it empties.
    outstanding: usize,
    /// Tabs reopened so far: files queued plus kept drafts found.
    pub total: usize,
    /// Of `total`, the unsaved tabs (kept drafts).
    pub unsaved: usize,
    /// Session files skipped because they no longer exist or failed to open.
    pub missing: usize,
    /// Kept drafts not matched yet.
    drafts: Vec<Draft>,
    /// Kept drafts arrive with crash recovery's first load.
    drafts_pending: bool,
    /// Document id → place among the tabs, as each tab arrives.
    slots: HashMap<u64, usize>,
    active_at: Option<usize>,
    /// Restore the saved tab order and active tab (false when files were
    /// named on the command line: only the unsaved tabs come back).
    pub ordered: bool,
}

impl Restore {
    /// Reads the session; missing or unreadable sessions restore nothing.
    /// Returns the existing files to queue and how many were skipped.
    pub fn load(path: &Path) -> (Vec<PathBuf>, Self, usize) {
        let stored = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str::<Stored>(&text).ok())
            .unwrap_or_default();
        Self::from_stored(stored)
    }

    fn from_stored(stored: Stored) -> (Vec<PathBuf>, Self, usize) {
        let mut restore = Self {
            ordered: true,
            ..Self::default()
        };
        let mut files = Vec::new();
        let mut missing = 0;
        for (index, entry) in stored.files.into_iter().take(MAX_FILES).enumerate() {
            let normalized = key(&entry.path);
            if !entry.path.is_file() || restore.positions.contains_key(&normalized) {
                missing += usize::from(!entry.path.is_file());
                continue;
            }
            if stored.active == Some(index) {
                restore.active = Some(normalized.clone());
            }
            let at = entry.at.unwrap_or(index);
            restore
                .positions
                .insert(normalized, (entry.line, entry.column, at));
            files.push(entry.path);
        }
        let mut drafts = stored.drafts;
        drafts.truncate(MAX_FILES);
        drafts.dedup_by(|a, b| a.checkpoint == b.checkpoint);
        restore.drafts_pending = !drafts.is_empty();
        restore.drafts = drafts;
        restore.active_at = stored.active_tab;
        restore.outstanding = files.len();
        restore.total = files.len();
        restore.missing = missing;
        (files, restore, missing)
    }

    /// Files were named on the command line: they open instead of the
    /// session's files, and only the kept unsaved tabs come back (appended).
    pub fn drafts_only(mut self) -> Self {
        self.positions.clear();
        self.active = None;
        self.active_at = None;
        self.outstanding = 0;
        self.total = 0;
        self.missing = 0;
        self.ordered = false;
        self
    }

    /// Nothing more to wait for: every file opened or failed and the kept
    /// drafts (if any) were matched.
    pub fn is_empty(&self) -> bool {
        self.outstanding == 0 && !self.drafts_pending
    }

    /// Whether kept drafts are still awaited.
    pub fn has_drafts(&self) -> bool {
        self.drafts_pending
    }

    /// Position to apply to a just-opened file, if it was part of the session.
    pub fn opened(&mut self, path: &Path, id: u64) -> Option<(usize, usize)> {
        let (line, column, at) = self.positions.remove(&key(path))?;
        self.outstanding = self.outstanding.saturating_sub(1);
        self.slots.insert(id, at);
        Some((line, column))
    }

    /// A recovered draft: when hot exit kept it, where it belongs and which
    /// file it edits.
    pub fn draft(&mut self, checkpoint: &Path, id: u64) -> Option<DraftTarget> {
        let index = self
            .drafts
            .iter()
            .position(|d| d.checkpoint == checkpoint)?;
        let draft = self.drafts.swap_remove(index);
        self.slots.insert(id, draft.at);
        self.total += 1;
        self.unsaved += 1;
        Some(DraftTarget {
            path: draft.path,
            fingerprint: draft.fingerprint.and_then(|f| f.fingerprint()),
        })
    }

    /// Crash recovery's first load finished (or recovery is off): kept
    /// drafts not found by now are reported as skipped.
    pub fn drafts_loaded(&mut self) {
        if self.drafts_pending {
            self.drafts_pending = false;
            self.missing += self.drafts.len();
            self.drafts.clear();
        }
    }

    /// A queued session file failed to open: it is reported as skipped and
    /// no longer blocks the active-tab choice.
    pub fn failed(&mut self, path: &Path) {
        if self.positions.remove(&key(path)).is_some() {
            self.outstanding = self.outstanding.saturating_sub(1);
            self.total = self.total.saturating_sub(1);
            self.missing += 1;
        }
    }

    /// A queued session file waits for a large-file confirmation; it opens
    /// (at its start) if confirmed, so it is neither restored nor skipped.
    pub fn deferred(&mut self, path: &Path) {
        if self.positions.remove(&key(path)).is_some() {
            self.outstanding = self.outstanding.saturating_sub(1);
        }
    }

    /// The tab to activate (by path) once every session file has been
    /// handled; only for sessions without a saved tab order.
    pub fn take_active(&mut self) -> Option<PathBuf> {
        if self.is_empty() {
            self.active.take()
        } else {
            None
        }
    }

    /// Saved places of the restored tabs (document id → place) and the place
    /// of the active tab, once everything has arrived.
    pub fn take_order(&mut self) -> (HashMap<u64, usize>, Option<usize>) {
        (std::mem::take(&mut self.slots), self.active_at.take())
    }
}

/// The comparable form of a file path: canonical when the file exists (on
/// Windows this also expands 8.3 short names such as `RUNNER~1`, which a
/// TEMP-based path may use while opened documents carry the long name),
/// otherwise absolute; on Windows without the verbatim `\\?\` prefix, so a
/// session entry `C:\a.txt` matches the opened document `\\?\C:\a.txt`.
pub(crate) fn key(path: &Path) -> PathBuf {
    let path = path
        .canonicalize()
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf());
    crate::paths::display(&path)
}

/// Snapshot of the open tabs. `position` maps a tab to its caret line and
/// grapheme column; `kept` maps a document id to its hot-exit draft. Review
/// tabs, and untitled or recovered tabs without a kept draft, are left out.
fn capture(
    tabs: &[Tab],
    active: usize,
    position: impl Fn(&Tab) -> (usize, usize),
    kept: &HashMap<u64, PathBuf>,
) -> Stored {
    let mut stored = Stored {
        version: 2,
        ..Stored::default()
    };
    let mut at = 0;
    for (index, tab) in tabs.iter().enumerate() {
        if tab.review_source.is_some() || at == MAX_FILES {
            continue;
        }
        let document = &tab.document;
        // TOML strings are UTF-8; a non-UTF-8 path cannot round-trip.
        let path = document
            .path
            .as_deref()
            .map(key)
            .filter(|p| p.to_str().is_some());
        if let Some(checkpoint) = kept
            .get(&document.id)
            .filter(|c| c.to_str().is_some())
            .filter(|_| document.path.is_none() || path.is_some())
        {
            if index == active {
                stored.active_tab = Some(at);
            }
            stored.drafts.push(Draft {
                checkpoint: checkpoint.clone(),
                path,
                at,
                fingerprint: document.fingerprint.as_ref().map(StoredFingerprint::of),
            });
            at += 1;
            continue;
        }
        let Some(path) = path else {
            continue;
        };
        if stored.files.iter().any(|e| e.path == path) {
            continue;
        }
        if index == active {
            stored.active = Some(stored.files.len());
            stored.active_tab = Some(at);
        }
        let (line, column) = position(tab);
        stored.files.push(Entry {
            path,
            line,
            column,
            at: Some(at),
        });
        at += 1;
    }
    stored
}

/// Writes the session atomically (temp file + rename in the same folder).
/// `kept` names the hot-exit draft of each unsaved tab (empty when unsaved
/// tabs were not kept).
pub fn save(
    path: &Path,
    tabs: &[Tab],
    active: usize,
    kept: &HashMap<u64, PathBuf>,
) -> io::Result<()> {
    let stored = capture(tabs, active, |tab| tab.document.position(), kept);
    let text = toml::to_string(&stored).map_err(io::Error::other)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use guinea_core::Document;

    fn tab(path: Option<&Path>, text: &str) -> Tab {
        let mut document = Document::from_text(text);
        document.path = path.map(Path::to_path_buf);
        Tab::new(document)
    }

    #[test]
    fn saves_file_tabs_with_positions_and_restores_existing_ones() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("Việt b.txt");
        std::fs::write(&a, "one\ntwo\n").unwrap();
        std::fs::write(&b, "e\u{301}x\n").unwrap();
        let mut first = tab(Some(&a), "one\ntwo\n");
        first.document.select(6, 6).unwrap();
        let mut second = tab(Some(&b), "e\u{301}x\n");
        second.document.select(2, 2).unwrap();
        let mut review = tab(Some(&a), "one\ntwo\n");
        review.review_source = Some(first.document.id);
        let tabs = vec![first, tab(None, "draft"), second, review];
        let session = dir.path().join("state/session.toml");
        save(&session, &tabs, 2, &HashMap::new()).unwrap();

        let (files, mut restore, missing) = Restore::load(&session);
        // Saved in the comparable form: canonical long names, no verbatim prefix.
        assert_eq!(files, vec![key(&a), key(&b)]);
        assert_eq!(missing, 0);
        assert_eq!(restore.opened(&a, 1), Some((1, 2)));
        assert_eq!(restore.take_active(), None, "b is still outstanding");
        assert_eq!(restore.opened(&b, 2), Some((0, 1)), "grapheme column");
        assert_eq!(restore.take_active(), Some(key(&b)));
        assert!(restore.is_empty());
    }

    #[test]
    fn missing_files_and_damaged_sessions_restore_nothing_harmful() {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("kept.txt");
        std::fs::write(&kept, "x").unwrap();
        let stored = Stored {
            version: 1,
            active: Some(0),
            files: vec![
                Entry {
                    path: dir.path().join("gone.txt"),
                    line: 3,
                    column: 0,
                    at: None,
                },
                Entry {
                    path: kept.clone(),
                    line: 0,
                    column: 0,
                    at: None,
                },
                Entry {
                    path: kept.clone(),
                    line: 9,
                    column: 9,
                    at: None,
                },
            ],
            ..Stored::default()
        };
        let (files, mut restore, missing) = Restore::from_stored(stored);
        assert_eq!(files, vec![kept.clone()]);
        assert_eq!(missing, 1);
        restore.failed(&kept);
        assert!(restore.is_empty());
        assert_eq!(
            (restore.total, restore.missing),
            (0, 2),
            "failures are skipped"
        );
        assert_eq!(restore.take_active(), None, "the active file was missing");

        let damaged = dir.path().join("session.toml");
        std::fs::write(&damaged, "files = 3\n[[[").unwrap();
        let (files, restore, missing) = Restore::load(&damaged);
        assert!(files.is_empty() && restore.is_empty() && missing == 0);
        let (files, _, _) = Restore::load(&dir.path().join("absent.toml"));
        assert!(files.is_empty());
    }

    #[test]
    fn kept_drafts_are_stored_in_tab_order_with_their_file_and_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        std::fs::write(&a, "a").unwrap();
        let mut edited = tab(Some(&a), "a");
        let fingerprint = Fingerprint {
            size: 1,
            modified: Some(UNIX_EPOCH + Duration::new(1_700_000_000, 123)),
            hash: [7; 16],
            identity: Some([1, 2]),
        };
        edited.document.fingerprint = Some(fingerprint.clone());
        let untitled = tab(None, "draft");
        let clean = tab(Some(&dir.path().join("b.txt")), "b");
        let ids = (edited.document.id, untitled.document.id);
        let kept = HashMap::from([
            (ids.0, dir.path().join("r/1.gnr")),
            (ids.1, dir.path().join("r/2.gnr")),
        ]);
        let stored = capture(&[untitled, edited, clean], 1, |_| (0, 0), &kept);
        assert_eq!(stored.version, 2);
        assert_eq!(stored.active_tab, Some(1));
        assert_eq!(stored.active, None, "the active tab is a draft, not a file");
        assert_eq!(stored.files.len(), 1);
        assert_eq!(stored.files[0].at, Some(2));
        assert_eq!(stored.drafts.len(), 2);
        assert_eq!(
            (stored.drafts[0].at, stored.drafts[0].path.clone()),
            (0, None)
        );
        assert_eq!(stored.drafts[1].path, Some(key(&a)));
        let text = toml::to_string(&stored).unwrap();
        let back: Stored = toml::from_str(&text).unwrap();
        assert_eq!(back, stored);
        let (files, mut restore, _) = Restore::from_stored(back);
        assert!(files.is_empty(), "b.txt does not exist");
        assert!(restore.has_drafts() && !restore.is_empty());
        let target = restore.draft(&dir.path().join("r/1.gnr"), 41).unwrap();
        assert_eq!(target.path, Some(key(&a)));
        assert_eq!(target.fingerprint, Some(fingerprint));
        assert!(restore.draft(&dir.path().join("r/9.gnr"), 42).is_none());
        restore.drafts_loaded();
        assert!(restore.is_empty());
        assert_eq!((restore.total, restore.unsaved, restore.missing), (1, 1, 2));
        let (slots, active) = restore.take_order();
        assert_eq!(slots.get(&41), Some(&1));
        assert_eq!(active, Some(1));
        // A session written by 0.1.11 (no places, no drafts) still loads.
        let old: Stored = toml::from_str(&format!(
            "version = 1\nactive = 0\n[[files]]\npath = {:?}\nline = 0\ncolumn = 0\n",
            a.to_str().unwrap()
        ))
        .unwrap();
        let (files, restore, _) = Restore::from_stored(old);
        assert_eq!(files.len(), 1);
        assert!(!restore.has_drafts());
    }

    #[test]
    fn saving_replaces_the_previous_session_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        std::fs::write(&a, "a").unwrap();
        let session = dir.path().join("session.toml");
        save(&session, &[tab(Some(&a), "a")], 0, &HashMap::new()).unwrap();
        save(&session, &[tab(None, "")], 0, &HashMap::new()).unwrap();
        let (files, _, _) = Restore::load(&session);
        assert!(
            files.is_empty(),
            "closing every file tab clears the session"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_document_paths_match_session_entries() {
        let plain = Path::new(r"C:\notes\Việt.txt");
        assert_eq!(key(Path::new(r"\\?\C:\notes\Việt.txt")), plain);
        assert_eq!(key(plain), plain);
        assert_eq!(
            key(Path::new(r"\\?\UNC\server\share\a.txt")),
            Path::new(r"\\server\share\a.txt")
        );
        // Other verbatim forms (device paths) are left alone.
        assert_eq!(
            key(Path::new(r"\\?\Volume{0}\a.txt")),
            Path::new(r"\\?\Volume{0}\a.txt")
        );
        // A real canonicalized file matches its plain spelling.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(key(&file.canonicalize().unwrap()), key(&file));
    }
}
