//! Notepad++-style "remember current session": the open file tabs, each
//! caret position and the active tab, reopened by a later launch without file
//! arguments. It is written on exit and, on a worker, while the editor runs
//! (within a second of a tab opening, closing or changing), so a closed
//! terminal window or a crash brings the tabs back too. Unsaved text never
//! lives here: each unsaved tab's text is a recovery draft and the session
//! only names that draft, its file and its place among the tabs, so the next
//! launch reopens the tabs in order as they were. What makes a tab more than
//! its text is kept with it ([`TabState`]): an AI prompt's variable values,
//! an AI answer's name and prompt, the view it was read in.
use crate::app::{App, Tab};
use crate::config::Config;
use crate::i18n::Msg;
use crate::review::ViewMode;
use guinea_core::{Document, Fingerprint, TextBuffer};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    thread::JoinHandle,
    time::{Duration, Instant, UNIX_EPOCH},
};

/// Upper bound on restored tabs, so a damaged file cannot queue unbounded work.
const MAX_FILES: usize = 64;
/// Variable values kept for one prompt tab at most (all of them or none).
const MAX_VALUES: usize = 256 * 1024;
/// While the editor runs: how soon a tab change is written, and how often
/// carets that only moved are.
const TABS_INTERVAL: Duration = Duration::from_secs(1);
const CARETS_INTERVAL: Duration = Duration::from_secs(10);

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
    /// The file was not written yet and the tab had no text (a new prompt):
    /// it reopens as that blank tab instead of being skipped as missing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new: bool,
    #[serde(default, skip_serializing_if = "TabState::is_default")]
    pub tab: TabState,
}

/// What a tab was besides its text and caret.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Clone)]
#[serde(default)]
pub struct TabState {
    /// `split` or `review`; absent for the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<String>,
    /// The number of an "Untitled N" tab.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub untitled: Option<usize>,
    /// The name a tab without a file shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Variable values filled in for an AI prompt.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
    /// The tab is an AI answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
}

impl TabState {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn view(&self) -> ViewMode {
        match self.view.as_deref() {
            Some("split") => ViewMode::Split,
            Some("review") => ViewMode::Review,
            _ => ViewMode::Source,
        }
    }

    fn of(tab: &Tab, values: Option<&BTreeMap<String, String>>) -> Self {
        let nameless = tab.document.path.is_none();
        Self {
            view: match tab.review.mode {
                ViewMode::Source => None,
                ViewMode::Split => Some("split".into()),
                ViewMode::Review => Some("review".into()),
            },
            untitled: (nameless && tab.title_override.is_none()).then_some(tab.untitled),
            title: tab.title_override.clone().filter(|_| nameless),
            values: values
                .filter(|v| v.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>() <= MAX_VALUES)
                .cloned()
                .unwrap_or_default(),
            answer: tab.local_ai.as_deref().map(|answer| Answer {
                name: answer.name.clone(),
                model: answer.model.clone(),
                prompt: None,
                untouched: answer.finished == Some(tab.document.revision()),
                context: answer.context.clone(),
                took: answer.took,
            }),
        }
    }
}

/// An AI answer tab: what it answers, so sending again finds it.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Clone)]
#[serde(default)]
pub struct Answer {
    pub name: String,
    pub model: String,
    /// Place of the tab it answers among every restored tab.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<usize>,
    /// Left as it came: sending again may overwrite it.
    pub untouched: bool,
    /// The context it was asked with, and the seconds it took.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub context: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub took: Option<f32>,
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
    /// Caret as 0-based line and grapheme column (the draft itself holds the
    /// caret of its last change).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caret: Option<(usize, usize)>,
    #[serde(default, skip_serializing_if = "TabState::is_default")]
    pub tab: TabState,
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
    pub caret: Option<(usize, usize)>,
    pub tab: TabState,
}

/// Files to reopen and the positions to restore once each has opened.
#[derive(Debug, Default)]
pub struct Restore {
    /// Comparable path → its entry, whose `at` is always set.
    positions: HashMap<PathBuf, Entry>,
    /// Blank tabs on files that were never written, to recreate at once.
    blanks: Vec<Entry>,
    /// AI answers whose prompt tab may arrive later: (answer's document id,
    /// place of the prompt).
    answers: Vec<(u64, usize)>,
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
        Self::from_stored(read(path))
    }

    fn from_stored(stored: Stored) -> (Vec<PathBuf>, Self, usize) {
        let mut restore = Self {
            ordered: true,
            ..Self::default()
        };
        let mut files = Vec::new();
        let mut missing = 0;
        for (index, mut entry) in stored.files.into_iter().take(MAX_FILES).enumerate() {
            let normalized = key(&entry.path);
            entry.at.get_or_insert(index);
            if entry.new && matches!(entry.path.try_exists(), Ok(false)) {
                restore.blanks.push(entry);
                continue;
            }
            if !entry.path.is_file() || restore.positions.contains_key(&normalized) {
                missing += usize::from(!entry.path.is_file());
                continue;
            }
            if stored.active == Some(index) {
                restore.active = Some(normalized.clone());
            }
            files.push(entry.path.clone());
            restore.positions.insert(normalized, entry);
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
        self.blanks.clear();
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
        self.outstanding == 0 && !self.drafts_pending && self.blanks.is_empty()
    }

    /// The blank tabs to recreate now (see [`Self::placed`]).
    pub fn take_blanks(&mut self) -> Vec<Entry> {
        std::mem::take(&mut self.blanks)
    }

    /// A blank tab was recreated as document `id`.
    pub fn placed(&mut self, id: u64, at: Option<usize>) {
        self.slots.insert(id, at.unwrap_or(usize::MAX - 1));
        self.total += 1;
    }

    /// Whether kept drafts are still awaited.
    pub fn has_drafts(&self) -> bool {
        self.drafts_pending
    }

    /// Position to apply to a just-opened file, if it was part of the session.
    pub fn opened(&mut self, path: &Path, id: u64) -> Option<Entry> {
        let entry = self.positions.remove(&key(path))?;
        self.outstanding = self.outstanding.saturating_sub(1);
        self.slots.insert(id, entry.at.unwrap_or(usize::MAX - 1));
        Some(entry)
    }

    /// Document `id` is the AI answer of the tab at place `prompt`.
    pub fn answers(&mut self, id: u64, prompt: usize) {
        self.answers.push((id, prompt));
    }

    /// (answer's document id, its prompt's document id) of every restored
    /// answer whose prompt came back.
    pub fn take_answers(&mut self) -> Vec<(u64, u64)> {
        let by_place: HashMap<usize, u64> = self.slots.iter().map(|(id, at)| (*at, *id)).collect();
        std::mem::take(&mut self.answers)
            .into_iter()
            .filter_map(|(id, at)| Some((id, *by_place.get(&at)?)))
            .collect()
    }

    /// A recovered draft: when the session names it, where it belongs and
    /// which file it edits. A crash between a draft moving to a new store and
    /// the session naming it there leaves the old name: then the one draft of
    /// the same `source` file whose old checkpoint is gone is meant.
    pub fn draft(
        &mut self,
        checkpoint: &Path,
        source: Option<&Path>,
        id: u64,
    ) -> Option<DraftTarget> {
        let index =
            self.drafts
                .iter()
                .position(|d| d.checkpoint == checkpoint)
                .or_else(|| {
                    let source = key(source?);
                    let mut moved = self.drafts.iter().enumerate().filter(|(_, d)| {
                        d.path.as_ref() == Some(&source) && !d.checkpoint.exists()
                    });
                    let found = moved.next()?.0;
                    moved.next().is_none().then_some(found)
                })?;
        let draft = self.drafts.swap_remove(index);
        self.slots.insert(id, draft.at);
        self.total += 1;
        self.unsaved += 1;
        Some(DraftTarget {
            path: draft.path,
            fingerprint: draft.fingerprint.and_then(|f| f.fingerprint()),
            caret: draft.caret,
            tab: draft.tab,
        })
    }

    /// Crash recovery's first load finished (or recovery is off): kept
    /// drafts not found by now are reported as skipped, except those still on
    /// disk: they are open in another window.
    pub fn drafts_loaded(&mut self) {
        if self.drafts_pending {
            self.drafts_pending = false;
            self.missing += self
                .drafts
                .iter()
                .filter(|d| !d.checkpoint.is_file())
                .count();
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

/// The comparable form of a file path: canonical when the file exists, with
/// its folder canonical when it is still to be written (on
/// Windows this also expands 8.3 short names such as `RUNNER~1`, which a
/// TEMP-based path may use while opened documents carry the long name),
/// otherwise absolute; on Windows without the verbatim `\\?\` prefix, so a
/// session entry `C:\a.txt` matches the opened document `\\?\C:\a.txt`.
pub(crate) fn key(path: &Path) -> PathBuf {
    let path = path
        .canonicalize()
        .or_else(|_| guinea_io::absolute_path(path))
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf());
    crate::paths::display(&path)
}

/// One tab as the UI thread hands it over: cheap to take, the caret's column
/// and the comparable path are worked out where it is written.
struct Shot {
    /// Its [`Tab::id`], and the one of the tab an AI answer answers.
    id: u64,
    source: Option<u64>,
    document: Document,
    /// The caret when already known.
    caret: Option<(usize, usize)>,
    /// The draft holding its unsaved text.
    draft: Option<PathBuf>,
    state: TabState,
    active: bool,
}

/// The open tabs at one moment, ready to be written on any thread.
#[derive(Default)]
pub struct Snapshot {
    shots: Vec<Shot>,
    /// Session files and drafts that had not reopened yet.
    waiting: Vec<Entry>,
    waiting_drafts: Vec<Draft>,
    /// Places of the tabs already restored, while others still wait.
    slots: HashMap<u64, usize>,
    active_at: Option<usize>,
    /// Drafts this editor holds or loaded, and the folder of its own ones:
    /// every other draft the file on disk names belongs to another window.
    own: HashSet<PathBuf>,
    own_folder: Option<PathBuf>,
}

impl Snapshot {
    /// `kept` names the draft of each unsaved document; `carets` works out
    /// the caret columns now (their display index is at hand) instead of
    /// where the snapshot is written.
    pub fn of(
        tabs: &[Tab],
        active: usize,
        kept: impl Fn(u64) -> Option<PathBuf>,
        values: &HashMap<u64, BTreeMap<String, String>>,
        carets: bool,
    ) -> Self {
        let shots = tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.review_source.is_none())
            // Large views, search results and comparisons are not documents.
            .filter(|(_, tab)| tab.document.path.is_some() || kept(tab.document.id).is_some())
            .map(|(index, tab)| Shot {
                id: tab.id,
                source: tab.local_ai.as_ref().and_then(|answer| answer.source),
                caret: carets.then(|| tab.document.position()),
                draft: kept(tab.document.id),
                state: TabState::of(tab, values.get(&tab.id)),
                document: tab.document.worker_snapshot(),
                active: index == active,
            })
            .collect();
        Self {
            shots,
            ..Self::default()
        }
    }

    /// Quitting before the previous session finished reopening: what had not
    /// arrived yet stays in the session, in its place.
    pub fn with_waiting(mut self, restore: &Restore) -> Self {
        if restore.ordered {
            self.waiting = restore
                .positions
                .values()
                .chain(&restore.blanks)
                .cloned()
                .collect();
            self.waiting_drafts = restore.drafts.clone();
            self.slots = restore.slots.clone();
            self.active_at = restore.active_at;
        }
        self
    }

    pub fn with_own(mut self, own: HashSet<PathBuf>, folder: Option<PathBuf>) -> Self {
        self.own = own;
        self.own_folder = folder;
        self
    }

    /// Review tabs, and tabs with neither a file nor a draft, are left out.
    fn stored(self, before: Stored) -> Stored {
        enum Item {
            Open(Box<Shot>),
            Waiting(Entry),
            WaitingDraft(Draft),
        }
        let mut items: Vec<(usize, Item)> = self
            .shots
            .into_iter()
            .map(|shot| {
                let place = self.slots.get(&shot.document.id).copied();
                (place.unwrap_or(usize::MAX - 1), Item::Open(Box::new(shot)))
            })
            .chain(
                self.waiting
                    .into_iter()
                    .map(|entry| (entry.at.unwrap_or(usize::MAX - 1), Item::Waiting(entry))),
            )
            .chain(
                self.waiting_drafts
                    .into_iter()
                    .filter(|draft| draft.checkpoint.is_file())
                    .map(|draft| (draft.at, Item::WaitingDraft(draft))),
            )
            .collect();
        // Stable: with nothing waiting the tabs keep their order.
        items.sort_by_key(|(place, _)| *place);
        let waited = items
            .iter()
            .any(|(place, item)| Some(*place) == self.active_at && !matches!(item, Item::Open(_)));
        let mut stored = Stored {
            version: 2,
            ..Stored::default()
        };
        let mut at = 0;
        // Tab id → place, and the answers waiting for their prompt's place.
        let mut places = HashMap::new();
        let mut answers: Vec<(u64, bool, usize)> = Vec::new();
        for (place, item) in items {
            if at == MAX_FILES {
                break;
            }
            let active = if waited {
                Some(place) == self.active_at
            } else {
                matches!(&item, Item::Open(shot) if shot.active)
            };
            match item {
                Item::Waiting(entry) => {
                    if active {
                        stored.active = Some(stored.files.len());
                        stored.active_tab = Some(at);
                    }
                    // The place an answer named may have moved: unlink it.
                    let mut entry = entry;
                    if let Some(answer) = &mut entry.tab.answer {
                        answer.prompt = None;
                    }
                    stored.files.push(Entry {
                        at: Some(at),
                        ..entry
                    });
                }
                Item::WaitingDraft(mut draft) => {
                    if active {
                        stored.active_tab = Some(at);
                    }
                    draft.at = at;
                    if let Some(answer) = &mut draft.tab.answer {
                        answer.prompt = None;
                    }
                    stored.drafts.push(draft);
                }
                Item::Open(shot) => {
                    let shot = *shot;
                    let document = &shot.document;
                    // TOML strings are UTF-8; a non-UTF-8 path cannot round-trip.
                    let path = document
                        .path
                        .as_deref()
                        .map(key)
                        .filter(|p| p.to_str().is_some());
                    let draft = shot
                        .draft
                        .filter(|c| c.to_str().is_some())
                        .filter(|_| document.path.is_none() || path.is_some());
                    let caret = || shot.caret.unwrap_or_else(|| document.position());
                    if let Some(checkpoint) = draft {
                        if let Some(source) = shot.source {
                            answers.push((source, true, stored.drafts.len()));
                        }
                        stored.drafts.push(Draft {
                            checkpoint,
                            path,
                            at,
                            fingerprint: document.fingerprint.as_ref().map(StoredFingerprint::of),
                            caret: Some(caret()),
                            tab: shot.state,
                        });
                        if active {
                            stored.active_tab = Some(at);
                        }
                    } else {
                        let Some(path) = path else {
                            continue;
                        };
                        // A file that was never written: a blank new tab, or
                        // text discarded on quitting (nothing to reopen).
                        let unwritten = document.fingerprint.is_none();
                        if stored.files.iter().any(|e| e.path == path)
                            || (unwritten && document.is_dirty())
                        {
                            continue;
                        }
                        if let Some(source) = shot.source {
                            answers.push((source, false, stored.files.len()));
                        }
                        if active {
                            stored.active = Some(stored.files.len());
                            stored.active_tab = Some(at);
                        }
                        let (line, column) = caret();
                        stored.files.push(Entry {
                            path,
                            line,
                            column,
                            at: Some(at),
                            new: unwritten && document.buffer().len_chars() == 0,
                            tab: shot.state,
                        });
                    }
                    places.insert(shot.id, at);
                }
            }
            at += 1;
        }
        for (source, draft, index) in answers {
            let state = if draft {
                &mut stored.drafts[index].tab
            } else {
                &mut stored.files[index].tab
            };
            if let Some(answer) = &mut state.answer {
                answer.prompt = places.get(&source).copied();
            }
        }
        // Another window's unsaved tabs: whichever window writes last must
        // not make the others' drafts nameless.
        for mut draft in before.drafts {
            if at == MAX_FILES {
                break;
            }
            let checkpoint = &draft.checkpoint;
            if self.own.contains(checkpoint)
                || (self.own_folder.is_some() && checkpoint.parent() == self.own_folder.as_deref())
                || stored.drafts.iter().any(|d| d.checkpoint == *checkpoint)
                || !checkpoint.is_file()
            {
                continue;
            }
            draft.at = at;
            if let Some(answer) = &mut draft.tab.answer {
                answer.prompt = None;
            }
            stored.drafts.push(draft);
            at += 1;
        }
        stored
    }

    /// Writes the session atomically (temp file + rename in the same folder).
    pub fn write(self, path: &Path) -> io::Result<()> {
        let stored = self.stored(read(path));
        let text = toml::to_string(&stored).map_err(io::Error::other)?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        // Windows refuses to replace a file another window is reading or
        // writing at that moment.
        let mut attempt = 0;
        loop {
            match file.persist(path) {
                Ok(_) => return Ok(()),
                Err(error)
                    if attempt < 10 && error.error.kind() == io::ErrorKind::PermissionDenied =>
                {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(20));
                    file = error.file;
                }
                Err(error) => return Err(error.error),
            }
        }
    }
}

/// The stored session; a missing or damaged one is empty.
fn read(path: &Path) -> Stored {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str::<Stored>(&text).ok())
        .unwrap_or_default()
}

/// What decides whether the session file is out of date.
#[derive(Debug, PartialEq, Clone)]
struct Mark {
    id: u64,
    path: Option<PathBuf>,
    draft: Option<PathBuf>,
    view: ViewMode,
    named: bool,
    answered: Option<bool>,
}

/// Keeps the session file up to date while the editor runs, so closing the
/// terminal window or a crash loses no tab. A worker writes it; the newest
/// snapshot wins.
pub struct Live {
    path: PathBuf,
    sender: Option<Sender<Snapshot>>,
    worker: Option<JoinHandle<()>>,
    checked: Option<Instant>,
    written: Option<Instant>,
    marks: (Vec<Mark>, usize, u64),
    carets: Vec<usize>,
}

impl Live {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            sender: None,
            worker: None,
            checked: None,
            written: None,
            marks: (Vec::new(), 0, 0),
            carets: Vec::new(),
        }
    }

    /// Hands a snapshot to the worker when the tabs changed (or, less often,
    /// when only carets moved).
    pub fn poll(&mut self, app: &App) {
        // Until the previous session is back, its file is the better record.
        if app.session.is_some() || app.exit {
            return;
        }
        if self.checked.is_some_and(|at| at.elapsed() < TABS_INTERVAL) {
            return;
        }
        self.checked = Some(Instant::now());
        let open = || app.tabs.iter().filter(|t| t.review_source.is_none());
        let marks = open()
            .map(|t| Mark {
                id: t.document.id,
                path: t.document.path.clone(),
                draft: app
                    .draft_of(t.document.id)
                    .filter(|_| t.document.is_dirty()),
                view: t.review.mode,
                named: t.title_override.is_some(),
                answered: t.local_ai.as_ref().map(|a| a.running),
            })
            .collect();
        let marks = (marks, app.active, app.prompt_values_revision);
        let carets: Vec<usize> = open().map(|t| t.document.cursor()).collect();
        let due = marks != self.marks
            || (carets != self.carets
                && self
                    .written
                    .is_none_or(|at| at.elapsed() >= CARETS_INTERVAL));
        if !due {
            return;
        }
        let sender = self.sender.get_or_insert_with(|| {
            let (sender, receiver) = mpsc::channel::<Snapshot>();
            let path = self.path.clone();
            self.worker = std::thread::Builder::new()
                .name("guineanote-session".into())
                .spawn(move || {
                    while let Ok(mut snapshot) = receiver.recv() {
                        while let Ok(newer) = receiver.try_recv() {
                            snapshot = newer;
                        }
                        let _span = crate::trace::span("session_live");
                        // Best effort, like the write on exit.
                        let _ = snapshot.write(&path);
                    }
                })
                .ok();
            sender
        });
        let _ = sender.send(app.session_snapshot(false));
        self.marks = marks;
        self.carets = carets;
        self.written = Some(Instant::now());
    }

    /// A draft appeared or moved: the session names it without waiting for
    /// the next regular check.
    pub fn hurry(&mut self) {
        self.checked = None;
    }

    /// Writes now what the next check would, and waits for it.
    #[cfg(test)]
    pub fn flush(&mut self, app: &App) {
        self.checked = None;
        self.written = None;
        self.poll(app);
        self.finish();
    }

    /// Waits for the worker, so the write on exit is the last one.
    pub fn finish(&mut self) {
        self.sender = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.finish();
    }
}

/// The editor with the previous session on its way back. Notepad++-style: it
/// is reopened only when no files were named; unsaved tabs come back either
/// way (appended after the named files).
pub fn start(files: Vec<PathBuf>, readonly: bool, config: Config, path: Option<&Path>) -> App {
    let mut files = files;
    let mut restore = None;
    if let Some(path) = path {
        let (queued, loaded, _) = Restore::load(path);
        if files.is_empty() {
            files = queued;
            restore = Some(loaded);
        } else if loaded.has_drafts() {
            restore = Some(loaded.drafts_only());
        }
    }
    let mut app = App::new(files, readonly, config);
    app.start_tab = Some(app.document().id);
    app.session_enabled = path.is_some();
    app.session_file = path.map(|path| Live::new(path.to_path_buf()));
    if let Some(restore) = restore {
        if restore.is_empty() {
            if restore.missing > 0 {
                app.message = app.config.language.render(Msg::SessionRestored {
                    files: 0,
                    unsaved: 0,
                    missing: restore.missing,
                });
            }
        } else {
            app.restore_session(restore);
        }
    }
    app
}

/// Writes the session on exit. Best effort: a failed write must not lose the
/// exit status of the drafts, and there is no screen left to report on.
pub fn leave(app: &mut App, path: &Path) {
    if let Some(mut live) = app.session_file.take() {
        live.finish();
    }
    let _ = app.session_snapshot(true).write(path);
}

/// Writes the session of `tabs`, `kept` naming the draft of each unsaved one.
#[cfg(test)]
pub fn save(
    path: &Path,
    tabs: &[Tab],
    active: usize,
    kept: &HashMap<u64, PathBuf>,
) -> io::Result<()> {
    Snapshot::of(
        tabs,
        active,
        |id| kept.get(&id).cloned(),
        &HashMap::new(),
        true,
    )
    .write(path)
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
        let caret = |entry: Option<Entry>| entry.map(|e| (e.line, e.column));
        assert_eq!(caret(restore.opened(&a, 1)), Some((1, 2)));
        assert_eq!(restore.take_active(), None, "b is still outstanding");
        assert_eq!(
            caret(restore.opened(&b, 2)),
            Some((0, 1)),
            "grapheme column"
        );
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
                    new: false,
                    tab: TabState::default(),
                },
                Entry {
                    path: kept.clone(),
                    line: 0,
                    column: 0,
                    at: None,
                    new: false,
                    tab: TabState::default(),
                },
                Entry {
                    path: kept.clone(),
                    line: 9,
                    column: 9,
                    at: None,
                    new: false,
                    tab: TabState::default(),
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
        let stored = Snapshot::of(
            &[untitled, edited, clean],
            1,
            |id| kept.get(&id).cloned(),
            &HashMap::new(),
            true,
        )
        .stored(Stored::default());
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
        let target = restore
            .draft(&dir.path().join("r/1.gnr"), None, 41)
            .unwrap();
        assert_eq!(target.path, Some(key(&a)));
        assert_eq!(target.fingerprint, Some(fingerprint));
        assert!(
            restore
                .draft(&dir.path().join("r/9.gnr"), None, 42)
                .is_none()
        );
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
