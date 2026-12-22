//! Shallow asynchronous file picker: cached names, bounded lists, no recursive
//! scan, no filesystem work in keyboard/filter handlers. The same picker
//! chooses where to save (Save As, Save of an untitled tab): browse to a
//! folder, type the file name, Enter.
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
};
use unicode_segmentation::UnicodeSegmentation;

const LIMIT: usize = 10_000;
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    folded: String,
    pub directory: bool,
    pub symlink: bool,
    /// A recent file that no longer exists (shown dimmed, removable).
    pub missing: bool,
}
enum Loaded {
    Directory {
        root: PathBuf,
        entries: Vec<Entry>,
        capped: bool,
    },
    File(PathBuf),
    Recent(Vec<Entry>),
}
#[derive(Default)]
pub struct Hits {
    pub list: Rect,
    pub parent: Rect,
    pub open: Rect,
    pub cancel: Rect,
}
/// What saving through the picker does once a path is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMode {
    SaveAs,
    /// From the unsaved-changes dialog of an untitled tab: that tab
    /// (document id) closes once the save succeeds.
    ThenClose(u64),
}

pub struct FilePicker {
    pub root: PathBuf,
    pub query: String,
    pub entries: Vec<Entry>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub top: usize,
    pub height: usize,
    pub status: String,
    pub capped: bool,
    pub hits: Hits,
    /// Showing recent files (Ctrl+R) instead of the folder `root`.
    pub recent_mode: bool,
    recent: Vec<PathBuf>,
    /// Recent entries removed with Delete, for the app to forget.
    pub removed: Vec<PathBuf>,
    pending: Option<Receiver<Result<Loaded, String>>>,
    activate_when_ready: bool,
    /// Choosing where to save: `query` is the file name, the list only
    /// browses folders (a file's name can be taken with Enter or Tab).
    pub save: Option<SaveMode>,
    /// Save mode: the arrows moved onto a list entry, so Enter acts on it.
    pub list_focus: bool,
    /// Save mode: the name offered first, kept when a typed folder opens.
    default_name: String,
}
pub enum Action {
    Keep,
    Cancel,
    Open(PathBuf),
}

fn scan(path: &Path) -> io::Result<Loaded> {
    let root = path.canonicalize()?;
    let mut entries = Vec::new();
    let mut capped = false;
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entries.len() >= LIMIT {
            capped = true;
            break;
        }
        let kind = entry.file_type()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push(Entry {
            path: entry.path(),
            folded: name.to_lowercase(),
            name,
            directory: kind.is_dir() && !kind.is_symlink(),
            symlink: kind.is_symlink(),
            missing: false,
        });
    }
    entries.sort_by(|a, b| {
        (!a.directory, &a.folded, &a.name).cmp(&(!b.directory, &b.folded, &b.name))
    });
    Ok(Loaded::Directory {
        root,
        entries,
        capped,
    })
}
/// Two leading separators start a UNC or device path on Windows: checking
/// it could contact another machine, so such entries are never checked.
fn is_network_path(path: &Path) -> bool {
    let text = crate::paths::text(path);
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('/' | '\\'), Some('/' | '\\'))
    )
}

fn recent_entries(paths: Vec<PathBuf>) -> Vec<Entry> {
    paths
        .into_iter()
        .map(|path| {
            // The file name first, so narrow lists still show it; then its
            // folder (also matched by the filter).
            let name = match (path.file_name(), path.parent()) {
                (Some(file), Some(folder)) => {
                    format!("{}  {}", file.to_string_lossy(), crate::paths::text(folder))
                }
                _ => crate::paths::text(&path),
            };
            Entry {
                missing: !is_network_path(&path) && !path.is_file(),
                folded: name.to_lowercase(),
                name,
                directory: false,
                symlink: false,
                path,
            }
        })
        .collect()
}

impl FilePicker {
    /// The recent-files list (Ctrl+R toggles it with the folder `root`).
    pub fn recent(root: PathBuf, recent: Vec<PathBuf>) -> Self {
        let mut picker = Self::blank(root, recent);
        picker.show_recent();
        picker
    }
    pub fn new(root: PathBuf, recent: Vec<PathBuf>) -> Self {
        let mut picker = Self::blank(root, recent);
        picker.navigate(picker.root.clone());
        picker
    }
    /// Where to save: starts in `root` with `name` ready to edit.
    pub fn save(root: PathBuf, name: String, mode: SaveMode) -> Self {
        let mut picker = Self::blank(root, Vec::new());
        picker.save = Some(mode);
        picker.query = name.clone();
        picker.default_name = name;
        picker.navigate(picker.root.clone());
        picker
    }
    fn blank(root: PathBuf, recent: Vec<PathBuf>) -> Self {
        Self {
            root,
            query: String::new(),
            entries: vec![],
            filtered: vec![],
            selected: 0,
            top: 0,
            height: 12,
            status: String::new(),
            capped: false,
            hits: Hits::default(),
            recent_mode: false,
            recent,
            removed: Vec::new(),
            pending: None,
            activate_when_ready: false,
            save: None,
            list_focus: false,
            default_name: String::new(),
        }
    }
    /// Recent files, checked for existence on a worker (no filesystem work
    /// here; network paths are not checked at all).
    pub fn show_recent(&mut self) {
        if self.busy() {
            return;
        }
        self.recent_mode = true;
        self.query.clear();
        self.entries.clear();
        self.refilter();
        self.status = "Checking recent files…".into();
        let paths = self.recent.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(Ok(Loaded::Recent(recent_entries(paths))));
        });
    }
    /// Ctrl+R: a folder list or check still loading is abandoned (its
    /// worker's result is dropped), so the key is never lost.
    pub fn toggle_recent(&mut self) {
        self.pending = None;
        self.activate_when_ready = false;
        if self.recent_mode {
            self.navigate(self.root.clone());
        } else {
            self.show_recent();
        }
    }
    /// Forget the selected recent entry (Delete in the recent list).
    fn remove_selected(&mut self) {
        let Some(&index) = self.filtered.get(self.selected) else {
            return;
        };
        let entry = self.entries.remove(index);
        self.recent.retain(|p| *p != entry.path);
        self.removed.push(entry.path);
        let selected = self.selected;
        let query = self.query.to_lowercase();
        self.filtered = (0..self.entries.len())
            .filter(|&i| self.entries[i].folded.contains(&query))
            .collect();
        self.selected = selected.min(self.filtered.len().saturating_sub(1));
        self.status = "Removed from recent files".into();
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn navigate(&mut self, path: PathBuf) {
        if self.busy() {
            return;
        }
        self.recent_mode = false;
        if self.save.is_none() {
            self.query.clear();
        }
        self.list_focus = false;
        self.refilter();
        self.status = "Loading files…".into();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(scan(&path).map_err(|e| e.to_string()));
        });
    }
    pub fn poll(&mut self) -> (bool, Option<PathBuf>) {
        let result = self.pending.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("File list worker stopped".into())),
            Err(mpsc::TryRecvError::Empty) => None,
        });
        let Some(result) = result else {
            return (false, None);
        };
        self.pending = None;
        match result {
            Ok(Loaded::Directory {
                root,
                entries,
                capped,
            }) => {
                self.root = root;
                self.entries = entries;
                self.capped = capped;
                self.refilter();
                self.status.clear();
                if self.save.is_some() && self.query.is_empty() {
                    self.query = self.default_name.clone();
                }
            }
            Ok(Loaded::File(path)) => return (true, Some(path)),
            Ok(Loaded::Recent(entries)) => {
                self.entries = entries;
                self.capped = false;
                self.refilter();
                self.status = if self.entries.is_empty() {
                    "No recent files yet".into()
                } else {
                    String::new()
                };
            }
            Err(error) => self.status = format!("Cannot read: {error}"),
        }
        if self.activate_when_ready {
            self.activate_when_ready = false;
            if let Action::Open(path) = self.activate() {
                return (true, Some(path));
            }
        }
        (true, None)
    }
    pub fn refilter(&mut self) {
        // Saving: the typed text is a file name, not a filter.
        let query = if self.save.is_some() {
            String::new()
        } else {
            self.query.to_lowercase()
        };
        self.filtered = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.folded.contains(&query))
            .map(|(i, _)| i)
            .collect();
        self.selected = 0;
        self.top = 0;
    }
    pub fn paste(&mut self, text: &str) {
        self.activate_when_ready = false;
        self.query.push_str(&text.replace(['\r', '\n'], ""));
        self.list_focus = false;
        self.refilter();
    }
    pub fn move_by(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.filtered.len().saturating_sub(1));
    }
    pub fn parent(&mut self) {
        if self.recent_mode {
            self.navigate(self.root.clone());
        } else if let Some(parent) = self.root.parent() {
            self.navigate(parent.to_path_buf());
        }
    }
    pub fn activate(&mut self) -> Action {
        if self.busy() {
            self.activate_when_ready = true;
            return Action::Keep;
        }
        if self.save.is_some() {
            return self.activate_save();
        }
        if let Some(entry) = self
            .filtered
            .get(self.selected)
            .and_then(|&i| self.entries.get(i))
        {
            if entry.directory {
                self.navigate(entry.path.clone());
                return Action::Keep;
            }
            if entry.missing {
                self.status = "File no longer exists · Delete removes it from the list".into();
                return Action::Keep;
            }
            return Action::Open(entry.path.clone());
        }
        if self.query.is_empty() {
            return Action::Keep;
        }
        let path = self.root.join(&self.query);
        self.query.clear();
        self.refilter();
        self.status = "Opening path…".into();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let result = match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => scan(&path),
                Ok(_) => Ok(Loaded::File(path)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Loaded::File(path)),
                Err(e) => Err(e),
            };
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
        Action::Keep
    }
    /// Save mode: Enter on a list entry opens the folder or takes the
    /// file's name; otherwise the typed name (or path) is where to save,
    /// unless it names a folder, which opens.
    fn activate_save(&mut self) -> Action {
        if self.list_focus
            && let Some(entry) = self
                .filtered
                .get(self.selected)
                .and_then(|&i| self.entries.get(i))
        {
            if entry.directory {
                let path = entry.path.clone();
                self.navigate(path);
            } else {
                self.query = entry.name.clone();
                self.list_focus = false;
            }
            return Action::Keep;
        }
        let name = self.query.trim();
        if name.is_empty() {
            self.status = "Type a file name".into();
            return Action::Keep;
        }
        let path = self.root.join(name);
        // Checked on a worker, like an opened path: a folder opens, any
        // other path is where to save.
        self.query.clear();
        self.status = "Checking path…".into();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let result = match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => scan(&path),
                _ => Ok(Loaded::File(path)),
            };
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
        Action::Keep
    }
    fn save_key(&mut self, key: KeyEvent) -> Action {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let moved = |picker: &mut Self, delta: isize| {
            picker.list_focus = true;
            picker.move_by(delta);
        };
        match key.code {
            KeyCode::Esc => return Action::Cancel,
            KeyCode::Enter => return self.activate(),
            KeyCode::Up if key.modifiers.contains(KeyModifiers::ALT) => self.parent(),
            KeyCode::Up if !self.list_focus => moved(self, 0),
            KeyCode::Up => moved(self, -1),
            KeyCode::Down if !self.list_focus => moved(self, 0),
            KeyCode::Down => moved(self, 1),
            KeyCode::PageUp => moved(self, -(self.height as isize)),
            KeyCode::PageDown => moved(self, self.height as isize),
            KeyCode::Backspace if self.query.is_empty() => self.parent(),
            KeyCode::Backspace => {
                if let Some((byte, _)) = self.query.grapheme_indices(true).next_back() {
                    self.query.truncate(byte);
                }
                self.list_focus = false;
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.query.clear();
                self.list_focus = false;
            }
            KeyCode::Tab => {
                if let Some(entry) = self
                    .filtered
                    .get(self.selected)
                    .and_then(|&i| self.entries.get(i))
                    .filter(|_| self.list_focus)
                {
                    if entry.directory {
                        let path = entry.path.clone();
                        self.navigate(path);
                    } else {
                        self.query = entry.name.clone();
                        self.list_focus = false;
                    }
                }
            }
            KeyCode::Char(ch) if plain => {
                self.activate_when_ready = false;
                self.query.push(ch);
                self.list_focus = false;
            }
            _ => {}
        }
        Action::Keep
    }
    pub fn key(&mut self, key: KeyEvent) -> Action {
        if self.save.is_some() {
            return self.save_key(key);
        }
        match key.code {
            KeyCode::Esc => return Action::Cancel,
            KeyCode::Enter => return self.activate(),
            KeyCode::Up if key.modifiers.contains(KeyModifiers::ALT) => self.parent(),
            KeyCode::Up => self.move_by(-1),
            KeyCode::Down => self.move_by(1),
            KeyCode::PageUp => self.move_by(-(self.height as isize)),
            KeyCode::PageDown => self.move_by(self.height as isize),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = self.filtered.len().saturating_sub(1),
            KeyCode::Backspace if self.query.is_empty() => self.parent(),
            KeyCode::Backspace => {
                if let Some((byte, _)) = self.query.grapheme_indices(true).next_back() {
                    self.query.truncate(byte);
                    self.refilter();
                }
            }
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.activate_when_ready = false;
                self.toggle_recent();
            }
            KeyCode::Delete if self.recent_mode && !self.busy() => self.remove_selected(),
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.query.clear();
                self.refilter();
            }
            KeyCode::Tab => {
                if let Some(entry) = self
                    .filtered
                    .get(self.selected)
                    .and_then(|&i| self.entries.get(i))
                {
                    if entry.directory {
                        self.navigate(entry.path.clone());
                    } else {
                        self.query = entry.name.clone();
                        self.refilter();
                    }
                }
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.activate_when_ready = false;
                self.query.push(ch);
                self.refilter();
            }
            _ => {}
        }
        Action::Keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn drain(p: &mut FilePicker) -> Option<PathBuf> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while p.busy() {
            let (_, opened) = p.poll();
            if opened.is_some() {
                return opened;
            }
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(std::time::Duration::from_millis(2));
        }
        None
    }
    #[test]
    fn browses_filters_paths_and_never_changes_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("Việt.md"), "# original").unwrap();
        let mut p = FilePicker::new(dir.path().into(), Vec::new());
        drain(&mut p);
        assert!(p.entries[0].directory);
        p.paste("việt");
        assert_eq!(p.filtered.len(), 1);
        assert!(matches!(p.activate(), Action::Open(path) if path.ends_with("Việt.md")));
        p.query = dir.path().join("src").to_string_lossy().into_owned();
        p.refilter();
        p.activate();
        drain(&mut p);
        assert!(p.root.ends_with("src"));
        p.paste("new.txt");
        p.activate();
        assert!(drain(&mut p).unwrap().ends_with("new.txt"));
        assert!(!p.root.join("new.txt").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("Việt.md")).unwrap(),
            "# original"
        );
    }

    #[test]
    fn ctrl_r_while_a_folder_loads_still_switches() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, "x").unwrap();
        let mut p = FilePicker::new(dir.path().into(), vec![file.clone()]);
        assert!(p.busy());
        p.key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        drain(&mut p);
        assert!(p.recent_mode);
        assert_eq!(p.entries.len(), 1);
        assert_eq!(p.entries[0].path, file);
    }

    #[test]
    fn recent_mode_marks_missing_files_and_forgets_them() {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("Việt kept.md");
        let gone = dir.path().join("gone.txt");
        fs::write(&kept, "x").unwrap();
        let mut p = FilePicker::recent(dir.path().into(), vec![gone.clone(), kept.clone()]);
        assert!(p.recent_mode && p.busy(), "checked on a worker");
        drain(&mut p);
        assert_eq!(p.entries.len(), 2);
        assert!(p.entries[0].missing && !p.entries[1].missing);
        // A missing file does not open; Delete forgets it.
        assert!(matches!(p.activate(), Action::Keep));
        assert!(p.status.starts_with("File no longer exists"));
        p.key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
        assert_eq!(p.removed, vec![gone]);
        assert_eq!(p.entries.len(), 1);
        p.paste("việt");
        assert!(matches!(p.activate(), Action::Open(path) if path == kept));
        // Ctrl+R returns to the folder; Delete there never forgets anything.
        p.key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        drain(&mut p);
        assert!(!p.recent_mode);
        p.key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
        assert_eq!(p.removed.len(), 1);
        p.key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        drain(&mut p);
        assert_eq!(p.entries.len(), 1, "the forgotten entry stays forgotten");
        assert!(is_network_path(Path::new(r"\\server\share\a.txt")));
        assert!(is_network_path(Path::new("//server/share/a.txt")));
        assert!(!is_network_path(&kept));
    }
}
