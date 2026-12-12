//! Find in Files (Notepad++ Search › Find in Files).
//!
//! A form (query, folder, filters, Match case / Whole word / Regex) starts
//! one background search. The worker walks the folder in name order and
//! never follows links, hidden entries (names starting with `.`), or the
//! credential names Agent tools refuse. It skips binary files (a NUL byte),
//! files that are not strict UTF-8 and files over [`MAX_FILE_BYTES`], counting
//! each reason. Files open in a tab are searched as they are in the editor,
//! including unsaved edits. At most [`MAX_LINES`] matching lines are listed
//! and [`MAX_FILES`] files read; Esc cancels and keeps what was found.
//! Network (UNC/device) folders are refused, so a search never makes Windows
//! contact another machine.
use crate::i18n::Locale;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use guinea_core::{ContentSnapshot, SearchOptions};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

/// Matching lines listed in the results tab.
pub const MAX_LINES: usize = 10_000;
/// Files read before the search stops.
pub const MAX_FILES: usize = 50_000;
/// Larger files are skipped (counted as "too large").
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Scalars of a matching line shown in the results.
const PREVIEW: usize = 160;

// ---------------------------------------------------------------------------
// Form
// ---------------------------------------------------------------------------

pub const QUERY: usize = 0;
pub const FOLDER: usize = 1;
pub const FILTERS: usize = 2;
/// The Find All button.
pub const BUTTON: usize = 3;

pub enum FormCommand {
    None,
    Close,
    Search,
}

pub struct Form {
    pub fields: [String; 3],
    caret: [usize; 3],
    /// A field whose whole text is selected (typing replaces it).
    selected: [bool; 3],
    pub focus: usize,
    pub options: SearchOptions,
    pub error: Option<String>,
}

impl Form {
    pub fn new(query: String, folder: String, filters: String, options: SearchOptions) -> Self {
        let caret = [query.len(), folder.len(), filters.len()];
        Self {
            selected: [!query.is_empty(), false, false],
            fields: [query, folder, filters],
            caret,
            focus: QUERY,
            options,
            error: None,
        }
    }

    pub fn selected(&self, index: usize) -> bool {
        self.selected[index]
    }

    pub fn paste(&mut self, text: &str) {
        if self.focus >= BUTTON {
            self.focus = QUERY;
        }
        // Fields are single lines: a pasted newline ends the value.
        let text = text.split(['\r', '\n']).next().unwrap_or("");
        let i = self.focus;
        if self.selected[i] {
            self.fields[i].clear();
            self.caret[i] = 0;
            self.selected[i] = false;
        }
        let at = self.caret[i].min(self.fields[i].len());
        self.fields[i].insert_str(at, text);
        self.caret[i] = at + text.len();
        self.error = None;
    }

    pub fn key(&mut self, key: KeyEvent) -> FormCommand {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Esc => return FormCommand::Close,
            KeyCode::Enter => return FormCommand::Search,
            KeyCode::Char(' ') if self.focus == BUTTON => return FormCommand::Search,
            KeyCode::Char('c' | 'C') if alt && !ctrl => {
                self.options.ignore_case = !self.options.ignore_case
            }
            KeyCode::Char('w' | 'W') if alt && !ctrl => {
                self.options.whole_word = !self.options.whole_word
            }
            KeyCode::Char('r' | 'R') if alt && !ctrl => self.options.regex = !self.options.regex,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Down | KeyCode::Up => {
                let back = matches!(key.code, KeyCode::BackTab | KeyCode::Up) || shift;
                self.focus = (self.focus + if back { BUTTON } else { 1 }) % (BUTTON + 1);
                if self.focus < BUTTON {
                    self.selected[self.focus] = !self.fields[self.focus].is_empty();
                    self.caret[self.focus] = self.fields[self.focus].len();
                }
            }
            _ if self.focus >= BUTTON => {}
            KeyCode::Char('a') if ctrl => self.selected[self.focus] = true,
            KeyCode::Char('u') if ctrl => {
                self.fields[self.focus].clear();
                self.caret[self.focus] = 0;
                self.selected[self.focus] = false;
            }
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::Backspace
            | KeyCode::Delete => {
                let i = self.focus;
                let field = &mut self.fields[i];
                if self.selected[i] && matches!(key.code, KeyCode::Backspace | KeyCode::Delete) {
                    field.clear();
                    self.caret[i] = 0;
                    self.selected[i] = false;
                    return FormCommand::None;
                }
                self.selected[i] = false;
                let at = self.caret[i].min(field.len());
                let prev = field[..at]
                    .grapheme_indices(true)
                    .next_back()
                    .map_or(0, |(b, _)| b);
                let next = at + field[at..].graphemes(true).next().map_or(0, str::len);
                match key.code {
                    KeyCode::Left => self.caret[i] = prev,
                    KeyCode::Right => self.caret[i] = next,
                    KeyCode::Home => self.caret[i] = 0,
                    KeyCode::End => self.caret[i] = field.len(),
                    KeyCode::Backspace => {
                        field.replace_range(prev..at, "");
                        self.caret[i] = prev;
                    }
                    KeyCode::Delete => {
                        field.replace_range(at..next, "");
                        self.caret[i] = at;
                    }
                    _ => {}
                }
                self.error = None;
            }
            KeyCode::Char(ch) if !ctrl && !alt => self.paste(&ch.to_string()),
            _ => {}
        }
        FormCommand::None
    }

    /// The visible part of field `index` with a caret bar, and the caret cell.
    pub fn field(&self, index: usize, width: usize) -> (String, usize) {
        let value = &self.fields[index];
        let at = self.caret[index].min(value.len());
        let left = crate::workspace_render::input_tail(&value[..at], width.saturating_sub(1));
        let cell = ratatui::text::Line::from(left.as_str()).width();
        let right = crate::workspace_render::clipped(&value[at..], width.saturating_sub(cell + 1));
        if self.focus == index {
            (format!("{left}│{right}"), cell)
        } else {
            (crate::workspace_render::clipped(value, width), cell)
        }
    }
}

// ---------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------

/// A file open in a tab: searched as edited, not as saved.
pub struct OpenText {
    pub path: PathBuf,
    pub id: u64,
    pub revision: u64,
    pub text: ContentSnapshot,
}

pub struct Request {
    pub query: String,
    pub options: SearchOptions,
    pub root: PathBuf,
    pub filters: String,
    pub open: Vec<OpenText>,
}

/// One matching line.
#[derive(Debug, Clone)]
pub struct Hit {
    /// Zero-based line.
    pub line: usize,
    /// First match on the line: scalar column and length.
    pub column: usize,
    pub len: usize,
    /// Matches on this line.
    pub count: usize,
    pub preview: String,
}

#[derive(Debug, Clone)]
pub struct FileHits {
    pub path: PathBuf,
    /// Path shown in the results, relative to the searched folder.
    pub shown: String,
    /// `(document id, revision)` when the text came from an open tab.
    pub open: Option<(u64, u64)>,
    pub hits: Vec<Hit>,
    pub matches: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    pub binary: usize,
    pub encoding: usize,
    pub large: usize,
    pub secret: usize,
    pub unreadable: usize,
}

impl Skipped {
    pub fn total(&self) -> usize {
        self.binary + self.encoding + self.large + self.secret + self.unreadable
    }
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub query: String,
    pub options: SearchOptions,
    pub root: PathBuf,
    pub files: Vec<FileHits>,
    pub matches: usize,
    pub searched: usize,
    pub skipped: Skipped,
    /// Stopped at [`MAX_LINES`] lines or [`MAX_FILES`] files.
    pub capped: bool,
    pub cancelled: bool,
    pub elapsed: Duration,
}

pub struct Job {
    receiver: Receiver<Outcome>,
    cancel: Arc<AtomicBool>,
    pub scanned: Arc<AtomicUsize>,
    pub found: Arc<AtomicUsize>,
}

/// Two leading separators (`//`, `\\`) start a UNC or device path.
fn network(path: &str) -> bool {
    let mut chars = path.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('/' | '\\'), Some('/' | '\\'))
    )
}

/// Check a request before any work starts; the error is shown in the form.
pub fn validate(query: &str, options: SearchOptions, folder: &str) -> Result<PathBuf, String> {
    if query.is_empty() {
        return Err("Type the text to find".into());
    }
    guinea_core::search::validate(query, options)?;
    let folder = folder.trim();
    if folder.is_empty() {
        return Err("Type the folder to search".into());
    }
    if network(folder) {
        return Err("Network folders are not searched".into());
    }
    let path = PathBuf::from(folder);
    if !path.is_dir() {
        return Err("Folder not found".into());
    }
    Ok(path)
}

impl Job {
    pub fn start(request: Request) -> Self {
        let (sender, receiver) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let scanned = Arc::new(AtomicUsize::new(0));
        let found = Arc::new(AtomicUsize::new(0));
        let progress = (cancel.clone(), scanned.clone(), found.clone());
        std::thread::spawn(move || {
            // Shares the two-job CPU admission with search and review work.
            let _permit = loop {
                if let Some(permit) = crate::work::Permit::acquire() {
                    break Some(permit);
                }
                if progress.0.load(Ordering::Relaxed) {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let _ = sender.send(run(request, &progress.0, &progress.1, &progress.2));
        });
        Self {
            receiver,
            cancel,
            scanned,
            found,
        }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn poll(&self) -> Option<Result<Outcome, ()>> {
        match self.receiver.try_recv() {
            Ok(outcome) => Some(Ok(outcome)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
        }
    }
}

struct Filters {
    include: Vec<String>,
    exclude: Vec<String>,
}

impl Filters {
    fn parse(text: &str) -> Self {
        let mut include = Vec::new();
        let mut exclude = Vec::new();
        for part in text
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|p| !p.is_empty())
        {
            match part.strip_prefix('!') {
                Some(rest) if !rest.is_empty() => exclude.push(rest.to_lowercase()),
                Some(_) => {}
                None => include.push(part.to_lowercase()),
            }
        }
        Self { include, exclude }
    }
    fn excluded(&self, name: &str) -> bool {
        self.exclude.iter().any(|p| glob(p, name))
    }
    fn included(&self, name: &str) -> bool {
        self.include.is_empty() || self.include.iter().any(|p| glob(p, name))
    }
}

/// Case-insensitive `*` / `?` match of a lowercase `pattern` on `name`.
fn glob(pattern: &str, name: &str) -> bool {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((sp, sn)) = star {
            p = sp + 1;
            n = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Whether two paths name the same file (also through different spellings).
pub fn same_path(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

fn run(
    request: Request,
    cancel: &AtomicBool,
    scanned: &AtomicUsize,
    found: &AtomicUsize,
) -> Outcome {
    let started = Instant::now();
    let filters = Filters::parse(&request.filters);
    // Canonical paths of open tabs, so a file is matched however it was named.
    let open: Vec<(PathBuf, &OpenText)> = request
        .open
        .iter()
        .map(|o| (o.path.canonicalize().unwrap_or_else(|_| o.path.clone()), o))
        .collect();
    let mut outcome = Outcome {
        query: request.query.clone(),
        options: request.options,
        root: request.root.clone(),
        files: Vec::new(),
        matches: 0,
        searched: 0,
        skipped: Skipped::default(),
        capped: false,
        cancelled: false,
        elapsed: Duration::ZERO,
    };
    let mut lines = 0usize;
    let mut stack = vec![request.root.clone()];
    'walk: while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            outcome.skipped.unreadable += 1;
            continue;
        };
        let mut entries: Vec<(String, PathBuf, fs::FileType)> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let kind = e.file_type().ok()?;
                Some((e.file_name().to_string_lossy().into_owned(), e.path(), kind))
            })
            .collect();
        entries.sort_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then(a.0.cmp(&b.0))
        });
        let mut folders = Vec::new();
        for (name, path, kind) in entries {
            let lower = name.to_lowercase();
            // Hidden entries (.git, .cache, …) and links are never entered.
            if name.starts_with('.') && !guinea_service::policy::secret_name(&lower) {
                continue;
            }
            if kind.is_symlink()
                || fs::symlink_metadata(&path)
                    .map(|m| guinea_service::policy::special(&m))
                    .unwrap_or(true)
            {
                continue;
            }
            if guinea_service::policy::secret_name(&lower) {
                outcome.skipped.secret += 1;
                continue;
            }
            if filters.excluded(&name) {
                continue;
            }
            if kind.is_dir() {
                folders.push(path);
                continue;
            }
            if !kind.is_file() || !filters.included(&name) {
                continue;
            }
            if cancel.load(Ordering::Relaxed) {
                outcome.cancelled = true;
                break 'walk;
            }
            if outcome.searched >= MAX_FILES || lines >= MAX_LINES {
                outcome.capped = true;
                break 'walk;
            }
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            let tab = open.iter().find(|(p, _)| *p == canonical).map(|(_, o)| *o);
            let owned;
            let text: &str = match tab {
                Some(open) => {
                    owned = open.text.text();
                    &owned
                }
                None => match read(&path, &mut outcome.skipped) {
                    Some(text) => {
                        owned = text;
                        owned.strip_prefix('\u{feff}').unwrap_or(&owned)
                    }
                    None => continue,
                },
            };
            outcome.searched += 1;
            scanned.store(outcome.searched, Ordering::Relaxed);
            let budget = MAX_LINES - lines;
            let (hits, matches, more) = search(text, &request.query, request.options, budget);
            outcome.capped |= more;
            if !hits.is_empty() {
                lines += hits.len();
                outcome.matches += matches;
                found.store(outcome.matches, Ordering::Relaxed);
                let shown = path
                    .strip_prefix(&request.root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                outcome.files.push(FileHits {
                    open: tab.map(|o| (o.id, o.revision)),
                    path,
                    shown,
                    hits,
                    matches,
                });
            }
        }
        stack.extend(folders.into_iter().rev());
    }
    outcome.elapsed = started.elapsed();
    outcome
}

/// Read a file for searching, or count why it is skipped.
fn read(path: &Path, skipped: &mut Skipped) -> Option<String> {
    let Ok(metadata) = fs::metadata(path) else {
        skipped.unreadable += 1;
        return None;
    };
    if metadata.len() > MAX_FILE_BYTES {
        skipped.large += 1;
        return None;
    }
    let Ok(bytes) = fs::read(path) else {
        skipped.unreadable += 1;
        return None;
    };
    if bytes.contains(&0) {
        skipped.binary += 1;
        return None;
    }
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(_) => {
            skipped.encoding += 1;
            None
        }
    }
}

/// Matching lines of `text` (at most `budget`), the number of matches they
/// hold, and whether more matching lines were left out.
fn search(
    text: &str,
    query: &str,
    options: SearchOptions,
    budget: usize,
) -> (Vec<Hit>, usize, bool) {
    let mut hits: Vec<Hit> = Vec::new();
    let mut matches = 0;
    // Line bookkeeping advances with the matches, which come in order.
    let (mut line, mut line_start, mut scanned) = (0usize, 0usize, 0usize);
    for range in guinea_core::search::find_matches(text, query, options) {
        let segment = &text.as_bytes()[scanned..range.start];
        line += segment.iter().filter(|&&b| b == b'\n').count();
        if let Some(newline) = segment.iter().rposition(|&b| b == b'\n') {
            line_start = scanned + newline + 1;
        }
        scanned = range.start;
        if let Some(last) = hits.last_mut()
            && last.line == line
        {
            last.count += 1;
            matches += 1;
            continue;
        }
        if hits.len() >= budget {
            return (hits, matches, true);
        }
        matches += 1;
        let end = text[line_start..]
            .find('\n')
            .map_or(text.len(), |n| line_start + n);
        let row = text[line_start..end].trim_end_matches('\r');
        let column = text[line_start..range.start].chars().count();
        let len = text[range.clone()].chars().count();
        hits.push(Hit {
            line,
            column,
            len,
            count: 1,
            preview: preview(row, column, len),
        });
    }
    (hits, matches, false)
}

/// `row` shortened to [`PREVIEW`] scalars around the match, tabs as spaces
/// and control characters made visible by the renderer.
fn preview(row: &str, column: usize, len: usize) -> String {
    let chars: Vec<char> = row.chars().collect();
    let text: String = if chars.len() <= PREVIEW {
        chars.iter().collect()
    } else {
        let start = column
            .saturating_sub(PREVIEW / 3)
            .min(chars.len() - PREVIEW);
        let end = (start + PREVIEW).max((column + len).min(chars.len()));
        let mut text = String::new();
        if start > 0 {
            text.push('…');
        }
        text.extend(&chars[start..end.min(chars.len())]);
        if end < chars.len() {
            text.push('…');
        }
        text
    };
    text.replace('\t', "    ").trim().to_string()
}

// ---------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------

/// What a line of the results tab points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A file heading: its first hit.
    File(usize),
    Hit(usize, usize),
}

#[derive(Debug, Clone)]
pub struct Results {
    pub outcome: Outcome,
    /// One entry per line of the results text.
    pub lines: Vec<Option<Target>>,
}

fn count(locale: Locale, n: usize) -> String {
    crate::review::grid_view::count(locale, n)
}

impl Results {
    /// The results text and the line map.
    pub fn build(outcome: Outcome, locale: Locale) -> (String, Self) {
        let vi = locale == Locale::Vi;
        let mut text = String::new();
        let mut lines = Vec::new();
        let mut push = |text: &mut String, line: String, target: Option<Target>| {
            text.push_str(&line);
            text.push('\n');
            lines.push(target);
        };
        let root = crate::paths::text(&outcome.root);
        let files = outcome.files.len();
        let head = if vi {
            format!(
                "Tìm \"{}\" · {} kết quả trong {} file · đã tìm {} file · {root}",
                outcome.query,
                count(locale, outcome.matches),
                count(locale, files),
                count(locale, outcome.searched),
            )
        } else {
            format!(
                "Find \"{}\" · {} {} in {} {} · {} {} searched · {root}",
                outcome.query,
                count(locale, outcome.matches),
                if outcome.matches == 1 {
                    "match"
                } else {
                    "matches"
                },
                count(locale, files),
                if files == 1 { "file" } else { "files" },
                count(locale, outcome.searched),
                if outcome.searched == 1 {
                    "file"
                } else {
                    "files"
                },
            )
        };
        push(&mut text, head, None);
        let mut notes = Vec::new();
        let o = outcome.options;
        if !o.ignore_case {
            notes.push(
                if vi {
                    "Phân biệt hoa thường"
                } else {
                    "Match case"
                }
                .to_string(),
            );
        }
        if o.whole_word {
            notes.push(if vi { "Khớp cả từ" } else { "Whole word" }.to_string());
        }
        if o.regex {
            notes.push("Regex".to_string());
        }
        let s = outcome.skipped;
        if s.total() > 0 {
            let mut parts = Vec::new();
            for (n, en, vi_label) in [
                (s.binary, "binary", "nhị phân"),
                (s.encoding, "not UTF-8", "không phải UTF-8"),
                (s.large, "over 16 MiB", "trên 16 MiB"),
                (s.secret, "credentials", "chứa thông tin bí mật"),
                (s.unreadable, "unreadable", "không đọc được"),
            ] {
                if n > 0 {
                    parts.push(format!(
                        "{} {}",
                        count(locale, n),
                        if vi { vi_label } else { en }
                    ));
                }
            }
            notes.push(format!(
                "{} {}",
                if vi { "Bỏ qua:" } else { "Skipped:" },
                parts.join(", ")
            ));
        }
        if outcome.cancelled {
            notes.push(
                if vi {
                    "Đã hủy (Esc), kết quả chưa đủ"
                } else {
                    "Cancelled (Esc); results are partial"
                }
                .to_string(),
            );
        } else if outcome.capped {
            notes.push(if vi {
                format!(
                    "Dừng ở {} dòng / {} file",
                    count(locale, MAX_LINES),
                    count(locale, MAX_FILES)
                )
            } else {
                format!(
                    "Stopped at {} lines / {} files",
                    count(locale, MAX_LINES),
                    count(locale, MAX_FILES)
                )
            });
        }
        notes.push(
            if vi {
                "Enter mở kết quả"
            } else {
                "Enter opens a result"
            }
            .to_string(),
        );
        push(&mut text, notes.join(" · "), None);
        if outcome.files.is_empty() {
            push(&mut text, String::new(), None);
            push(
                &mut text,
                if vi {
                    "Không có kết quả".into()
                } else {
                    "No matches".into()
                },
                None,
            );
        }
        for (f, file) in outcome.files.iter().enumerate() {
            push(&mut text, String::new(), None);
            let heading = format!(
                "{} ({}){}",
                file.shown,
                count(locale, file.matches),
                if file.open.is_some() {
                    if vi { " · đang mở" } else { " · open" }
                } else {
                    ""
                }
            );
            push(&mut text, heading, Some(Target::File(f)));
            let digits = file
                .hits
                .last()
                .map_or(1, |h| (h.line + 1).to_string().len());
            for (h, hit) in file.hits.iter().enumerate() {
                push(
                    &mut text,
                    format!("  {:>digits$}: {}", hit.line + 1, hit.preview),
                    Some(Target::Hit(f, h)),
                );
            }
        }
        (text, Self { outcome, lines })
    }

    /// The file and hit a results line points at.
    pub fn target(&self, line: usize) -> Option<(&FileHits, &Hit)> {
        let (file, hit) = match self.lines.get(line).copied().flatten()? {
            Target::File(f) => (f, 0),
            Target::Hit(f, h) => (f, h),
        };
        let file = self.outcome.files.get(file)?;
        Some((file, file.hits.get(hit)?))
    }

    /// The next (or previous) results line that points at a hit.
    pub fn step(&self, line: usize, forward: bool) -> Option<usize> {
        let hit = |l: &usize| matches!(self.lines[*l], Some(Target::Hit(..)));
        if forward {
            (line + 1..self.lines.len()).find(hit)
        } else {
            (0..line).rev().find(hit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(job: Job) -> Outcome {
        let started = Instant::now();
        loop {
            if let Some(result) = job.poll() {
                return result.expect("worker finished");
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "search finished"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn request(root: &Path, query: &str, filters: &str) -> Request {
        Request {
            query: query.into(),
            options: SearchOptions {
                ignore_case: true,
                ..SearchOptions::default()
            },
            root: root.into(),
            filters: filters.into(),
            open: Vec::new(),
        }
    }

    #[test]
    fn globs_match_names_case_insensitively() {
        assert!(glob("*.rs", "Main.RS"));
        assert!(glob("a?c*", "abcdef"));
        assert!(!glob("*.rs", "main.rsx"));
        assert!(glob("*", ""));
        assert!(glob("target", "TARGET"));
    }

    #[test]
    fn searches_folders_in_order_and_skips_what_it_must() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::write(root.join("b.txt"), "Xin chào\nchào bạn, chào\n").unwrap();
        fs::write(root.join("a.md"), "\u{feff}# Chào\r\n").unwrap();
        fs::write(root.join("src/deep/x.rs"), "fn chào() {}\n").unwrap();
        fs::write(root.join(".git/config"), "chào").unwrap();
        fs::write(root.join("target/out.txt"), "chào").unwrap();
        fs::write(root.join(".env"), "chào=1").unwrap();
        fs::write(root.join("key.pem"), "chào").unwrap();
        fs::write(root.join("bin.dat"), "cha\0o chào".as_bytes()).unwrap();
        fs::write(root.join("latin1.txt"), b"ch\xe0o").unwrap();
        let outcome = wait(Job::start(request(root, "CHÀO", "!target")));
        let shown: Vec<_> = outcome
            .files
            .iter()
            .map(|f| f.shown.replace('\\', "/"))
            .collect();
        assert_eq!(shown, ["a.md", "b.txt", "src/deep/x.rs"]);
        assert_eq!(outcome.matches, 5);
        let b = &outcome.files[1];
        assert_eq!(b.hits.len(), 2, "one entry per line");
        assert_eq!(
            (b.hits[1].line, b.hits[1].column, b.hits[1].count),
            (1, 0, 2)
        );
        assert_eq!(b.hits[0].column, 4, "columns count scalars");
        assert_eq!(
            outcome.files[0].hits[0].preview, "# Chào",
            "BOM and CR removed"
        );
        assert_eq!(outcome.skipped.binary, 1);
        assert_eq!(outcome.skipped.encoding, 1);
        assert_eq!(outcome.skipped.secret, 2);
        let only_rs = wait(Job::start(request(root, "chào", "*.rs")));
        assert_eq!(only_rs.files.len(), 1);
    }

    #[test]
    fn open_tabs_are_searched_as_edited_and_results_map_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "old\n").unwrap();
        let mut document = guinea_core::Document::from_text("old\nnew needle\n");
        document.path = Some(path.clone());
        let mut req = request(dir.path(), "needle", "");
        req.open.push(OpenText {
            path: path.clone(),
            id: document.id,
            revision: document.revision(),
            text: document.snapshot_buffer(),
        });
        let outcome = wait(Job::start(req));
        assert_eq!(
            outcome.files[0].open,
            Some((document.id, document.revision()))
        );
        let (text, results) = Results::build(outcome, Locale::En);
        assert!(text.starts_with("Find \"needle\" · 1 match in 1 file · 1 file searched"));
        let line = text
            .lines()
            .position(|l| l.contains("2: new needle"))
            .unwrap();
        let (file, hit) = results.target(line).unwrap();
        assert_eq!((file.path.clone(), hit.line, hit.column), (path, 1, 4));
        assert_eq!(results.step(0, true), Some(line));
        assert_eq!(
            results.target(line - 1).unwrap().1.line,
            1,
            "heading opens the first hit"
        );
        let (vi, _) = Results::build(
            Outcome {
                files: Vec::new(),
                matches: 0,
                ..results.outcome.clone()
            },
            Locale::Vi,
        );
        assert!(vi.contains("Không có kết quả"));
    }

    #[test]
    fn caps_cancel_and_validation_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let many: String = (0..MAX_LINES + 5).map(|i| format!("hit {i}\n")).collect();
        fs::write(dir.path().join("many.txt"), many).unwrap();
        let outcome = wait(Job::start(request(dir.path(), "hit", "")));
        assert!(outcome.capped);
        assert_eq!(outcome.files[0].hits.len(), MAX_LINES);
        let job = Job::start(request(dir.path(), "hit", ""));
        job.cancel();
        let cancelled = wait(job);
        assert!(cancelled.cancelled || cancelled.searched <= 1);
        let opts = SearchOptions::default();
        assert!(validate("", opts, ".").is_err());
        assert!(validate("x", opts, "\\\\server\\share").is_err());
        assert!(validate("x", opts, "//server/share").is_err());
        assert!(
            validate(
                "(",
                SearchOptions {
                    regex: true,
                    ..opts
                },
                "."
            )
            .is_err()
        );
        assert!(validate("x", opts, "/definitely/not/here").is_err());
        assert!(validate("x", opts, &dir.path().to_string_lossy()).is_ok());
    }

    #[test]
    fn form_edits_fields_toggles_options_and_submits() {
        use crossterm::event::KeyEvent;
        let mut form = Form::new(
            "old".into(),
            "/tmp".into(),
            String::new(),
            SearchOptions::default(),
        );
        form.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert_eq!(
            form.fields[QUERY], "n",
            "typing replaces the selected query"
        );
        form.key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::ALT));
        assert!(form.options.regex);
        form.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        form.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        form.paste("*.rs !target\nignored");
        assert_eq!(form.fields[FILTERS], "*.rs !target");
        form.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(form.fields[FILTERS], "*.rs !targe");
        assert!(matches!(
            form.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            FormCommand::Search
        ));
        assert!(matches!(
            form.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            FormCommand::Close
        ));
    }
}
