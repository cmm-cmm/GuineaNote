//! A read-only view of a file too large to load: a worker thread indexes
//! line starts (one offset every [`STRIDE`] lines), and only the lines on
//! screen are read from disk. Memory stays at the index plus one screen,
//! whatever the file size.
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use unicode_width::UnicodeWidthChar;

/// Lines between two indexed offsets. Reading a screen skips at most this
/// many lines from the nearest offset.
pub const STRIDE: u64 = 256;
/// The longest part of one line that is read and shown; the rest is cut
/// (single-line JSON or logs of hundreds of megabytes stay cheap).
pub const LINE_CAP: usize = 64 * 1024;
const CHUNK: usize = 4 << 20;

/// Line starts, filled by the indexing thread while the view is used.
#[derive(Default)]
struct Index {
    /// `offsets[k]` is the byte offset of line `k * STRIDE`.
    offsets: Mutex<Vec<u64>>,
    /// Complete lines found so far (newlines counted).
    lines: AtomicU64,
    scanned: AtomicU64,
    done: AtomicBool,
    cancel: AtomicBool,
    error: Mutex<Option<String>>,
}

fn build_index(path: &Path, index: &Index) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0u8; CHUNK];
    let mut base = 0u64;
    let mut lines = 0u64;
    let mut pending = Vec::new();
    loop {
        if index.cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let read = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        for at in memchr::memchr_iter(b'\n', &buffer[..read]) {
            lines += 1;
            if lines.is_multiple_of(STRIDE) {
                pending.push(base + at as u64 + 1);
            }
        }
        base += read as u64;
        if !pending.is_empty() {
            index.offsets.lock().expect("index").append(&mut pending);
        }
        index.lines.store(lines, Ordering::Release);
        index.scanned.store(base, Ordering::Release);
    }
    Ok(())
}

/// Where indexing stands, for the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Lines that can be shown now (all of them once `done`).
    pub lines: u64,
    pub scanned: u64,
    pub size: u64,
    pub done: bool,
}

/// One search over the file, run on its own thread.
struct Search {
    scanned: Arc<AtomicU64>,
    total: u64,
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<io::Result<Option<Hit>>>>>,
    handle: Option<JoinHandle<()>>,
}

/// A match: its line, and its byte range within that line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub line: u64,
    pub start: usize,
    pub len: usize,
}

/// What a finished search reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Hit(Hit),
    /// No match anywhere in the file.
    None,
    Failed(String),
}

pub struct LargeView {
    pub path: PathBuf,
    pub size: u64,
    index: Arc<Index>,
    indexer: Option<JoinHandle<()>>,
    /// First line on screen and the highlighted line, 0-based.
    pub top: u64,
    pub line: u64,
    /// First display cell shown.
    pub left: usize,
    pub query: String,
    pub hit: Option<Hit>,
    /// Shift+arrows: the other end of a line range, for copying.
    pub anchor: Option<u64>,
    search: Option<Search>,
    /// Whether the end of indexing was already reported (one redraw).
    reported_done: bool,
    /// Lines read for the last screen: (first line, lines, whether cut).
    cache: Option<(u64, Vec<(String, bool)>)>,
}

impl LargeView {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let metadata = std::fs::metadata(&path)?;
        let index = Arc::new(Index::default());
        index.offsets.lock().expect("index").push(0);
        let worker = Arc::clone(&index);
        let thread_path = path.clone();
        let indexer = std::thread::Builder::new()
            .name("guinea-large-index".into())
            .spawn(move || {
                if let Err(error) = build_index(&thread_path, &worker) {
                    *worker.error.lock().expect("index") = Some(error.to_string());
                }
                worker.done.store(true, Ordering::Release);
            })?;
        Ok(Self {
            path,
            size: metadata.len(),
            index,
            indexer: Some(indexer),
            top: 0,
            line: 0,
            left: 0,
            query: String::new(),
            hit: None,
            anchor: None,
            search: None,
            reported_done: false,
            cache: None,
        })
    }

    pub fn progress(&self) -> Progress {
        let done = self.index.done.load(Ordering::Acquire);
        let lines = self.index.lines.load(Ordering::Acquire);
        Progress {
            // The last line has no newline after it; it counts once the end
            // is known.
            lines: if done { lines + 1 } else { lines.max(1) },
            scanned: self.index.scanned.load(Ordering::Acquire),
            size: self.size,
            done,
        }
    }

    pub fn error(&self) -> Option<String> {
        self.index.error.lock().expect("index").clone()
    }

    /// Whether a worker is still running (indexing or searching), or the
    /// end of indexing has not been shown yet.
    pub fn busy(&self) -> bool {
        !self.reported_done || self.search.is_some()
    }

    /// True once, when indexing has finished: the screen shows the final
    /// line count after that.
    pub fn take_indexed(&mut self) -> bool {
        if !self.reported_done && self.index.done.load(Ordering::Acquire) {
            self.reported_done = true;
            return true;
        }
        false
    }

    /// Lines that can be shown now.
    pub fn lines(&self) -> u64 {
        self.progress().lines
    }

    /// The indexed line at or before `line`, and its byte offset.
    fn offset_of(&self, line: u64) -> (u64, u64) {
        let offsets = self.index.offsets.lock().expect("index");
        let k = (line / STRIDE).min(offsets.len() as u64 - 1);
        (k * STRIDE, offsets[k as usize])
    }

    /// The byte offset where `line` starts.
    fn line_start(&self, line: u64) -> io::Result<u64> {
        let (mut at_line, offset) = self.offset_of(line);
        let mut reader = BufReader::with_capacity(64 * 1024, File::open(&self.path)?);
        reader.seek(SeekFrom::Start(offset))?;
        let mut position = offset;
        while at_line < line {
            let buffer = reader.fill_buf()?;
            if buffer.is_empty() {
                break;
            }
            match memchr::memchr(b'\n', buffer) {
                Some(at) => {
                    reader.consume(at + 1);
                    position += at as u64 + 1;
                    at_line += 1;
                }
                None => {
                    let length = buffer.len();
                    reader.consume(length);
                    position += length as u64;
                }
            }
        }
        Ok(position)
    }

    /// Reads `count` lines from `first`, each cut at [`LINE_CAP`] bytes and
    /// cleaned for display (lossy UTF-8, no CR). The bool says it was cut.
    pub fn read_lines(&self, first: u64, count: usize) -> io::Result<Vec<(String, bool)>> {
        let start = self.line_start(first)?;
        let mut reader = BufReader::with_capacity(64 * 1024, File::open(&self.path)?);
        reader.seek(SeekFrom::Start(start))?;
        let available = self.lines().saturating_sub(first);
        let mut out = Vec::with_capacity(count.min(available as usize));
        while (out.len() as u64) < available && out.len() < count {
            let mut bytes = Vec::new();
            let mut cut = false;
            let mut ended = false;
            loop {
                let buffer = reader.fill_buf()?;
                if buffer.is_empty() {
                    break;
                }
                let (take, newline) = match memchr::memchr(b'\n', buffer) {
                    Some(at) => (at, true),
                    None => (buffer.len(), false),
                };
                let room = LINE_CAP.saturating_sub(bytes.len());
                if take > room {
                    cut = true;
                }
                bytes.extend_from_slice(&buffer[..take.min(room)]);
                reader.consume(take + usize::from(newline));
                if newline {
                    ended = true;
                    break;
                }
            }
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
            out.push((String::from_utf8_lossy(&bytes).into_owned(), cut));
            if !ended {
                break;
            }
        }
        Ok(out)
    }

    /// The lines on a screen of `height` rows, read once per position.
    pub fn screen(&mut self, height: usize) -> &[(String, bool)] {
        let lines = self.lines();
        let fresh = self.cache.as_ref().is_some_and(|(first, cached)| {
            *first == self.top
                && (cached.len() >= height || self.top + cached.len() as u64 >= lines)
        });
        if !fresh {
            let read = self.read_lines(self.top, height).unwrap_or_default();
            self.cache = Some((self.top, read));
        }
        &self.cache.as_ref().expect("filled").1
    }

    /// The text of the highlighted line (cut at [`LINE_CAP`]).
    pub fn current_text(&self) -> io::Result<(String, bool)> {
        Ok(self
            .read_lines(self.line, 1)?
            .into_iter()
            .next()
            .unwrap_or_default())
    }

    /// The selected lines, first and last (the highlighted line alone when
    /// nothing is selected).
    pub fn range(&self) -> (u64, u64) {
        let anchor = self.anchor.unwrap_or(self.line);
        (anchor.min(self.line), anchor.max(self.line))
    }

    /// The text of lines `first..=last`, at most `limit` bytes; the bool
    /// says it stopped early.
    pub fn text_of(&self, first: u64, last: u64, limit: usize) -> io::Result<(String, bool)> {
        let mut text = String::new();
        let mut line = first;
        let mut short = false;
        while line <= last {
            let batch = (last - line + 1).min(4096) as usize;
            let lines = self.read_lines(line, batch)?;
            if lines.is_empty() {
                break;
            }
            for (content, cut) in &lines {
                if text.len() + content.len() + 1 > limit {
                    return Ok((text, true));
                }
                if line > first {
                    text.push('\n');
                }
                text.push_str(content);
                short |= cut;
                line += 1;
            }
        }
        Ok((text, short))
    }

    /// Moves the highlighted line, keeping it on a screen of `height` rows.
    pub fn go_to(&mut self, line: u64, height: usize) {
        let last = self.lines().saturating_sub(1);
        self.line = line.min(last);
        let height = height.max(1) as u64;
        if self.line < self.top {
            self.top = self.line;
        } else if self.line >= self.top + height {
            self.top = self.line + 1 - height;
        }
    }

    pub fn scroll(&mut self, delta: i64, height: usize) {
        let last = self.lines().saturating_sub(1);
        let max_top = self.lines().saturating_sub(height.max(1) as u64);
        self.top = self.top.saturating_add_signed(delta).min(max_top.min(last));
        let height = height.max(1) as u64;
        if self.line < self.top {
            self.line = self.top;
        } else if self.line >= self.top + height {
            self.line = (self.top + height - 1).min(last);
        }
    }

    /// Starts a search for `query` after (or before) the highlighted line,
    /// wrapping around the file. Case is ignored for A to Z when the query
    /// has no capital letter.
    pub fn search(&mut self, query: &str, forward: bool) {
        self.cancel_search();
        self.query = query.to_owned();
        if query.is_empty() {
            return;
        }
        let path = self.path.clone();
        let needle = query.as_bytes().to_vec();
        let fold = !query.chars().any(char::is_uppercase);
        let from_line = if forward { self.line + 1 } else { self.line };
        let (base_line, base_offset) = self.offset_of(from_line);
        let scanned = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let result = Arc::new(Mutex::new(None));
        let (s, c, r) = (
            Arc::clone(&scanned),
            Arc::clone(&cancel),
            Arc::clone(&result),
        );
        let current = self.line;
        let handle = std::thread::Builder::new()
            .name("guinea-large-search".into())
            .spawn(move || {
                let found = if forward {
                    scan(
                        &path,
                        base_offset,
                        base_line,
                        u64::MAX,
                        &needle,
                        fold,
                        true,
                        from_line,
                        &s,
                        &c,
                    )
                    .and_then(|hit| match hit {
                        Some(hit) => Ok(Some(hit)),
                        None => scan(&path, 0, 0, u64::MAX, &needle, fold, true, 0, &s, &c),
                    })
                } else {
                    scan(&path, 0, 0, current, &needle, fold, false, 0, &s, &c).and_then(|hit| {
                        match hit {
                            Some(hit) => Ok(Some(hit)),
                            None => scan(&path, 0, 0, u64::MAX, &needle, fold, false, 0, &s, &c),
                        }
                    })
                };
                *r.lock().expect("search") = Some(found);
            });
        let Ok(handle) = handle else {
            return;
        };
        self.search = Some(Search {
            scanned,
            total: self.size.max(1),
            cancel,
            result,
            handle: Some(handle),
        });
    }

    /// Share of the running search done, 0 to 100.
    pub fn search_percent(&self) -> Option<u64> {
        self.search
            .as_ref()
            .map(|s| (s.scanned.load(Ordering::Relaxed).saturating_mul(100) / s.total).min(100))
    }

    pub fn cancel_search(&mut self) -> bool {
        let Some(mut search) = self.search.take() else {
            return false;
        };
        // The thread checks the flag every chunk and ends on its own.
        search.cancel.store(true, Ordering::Relaxed);
        search.handle.take();
        true
    }

    /// A finished search, once: moves to the match.
    pub fn poll_search(&mut self, height: usize) -> Option<Found> {
        let done = self
            .search
            .as_ref()
            .and_then(|s| s.result.lock().expect("search").take())?;
        self.search = None;
        Some(match done {
            Ok(Some(hit)) => {
                self.hit = Some(hit);
                self.go_to(hit.line, height);
                Found::Hit(hit)
            }
            Ok(None) => {
                self.hit = None;
                Found::None
            }
            Err(error) => Found::Failed(error.to_string()),
        })
    }
}

impl Drop for LargeView {
    fn drop(&mut self) {
        self.index.cancel.store(true, Ordering::Relaxed);
        self.cancel_search();
        // Detach: the threads stop at their next chunk.
        self.indexer.take();
    }
}

/// Scans from `offset` (the start of line `line`) for `needle`. Forward
/// returns the first match on or after line `from`; backward returns the
/// last match on a line before `until`.
#[allow(clippy::too_many_arguments)]
fn scan(
    path: &Path,
    offset: u64,
    mut line: u64,
    until: u64,
    needle: &[u8],
    fold: bool,
    forward: bool,
    from: u64,
    scanned: &AtomicU64,
    cancel: &AtomicBool,
) -> io::Result<Option<Hit>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let pattern = if fold {
        needle.to_ascii_lowercase()
    } else {
        needle.to_vec()
    };
    let finder = memchr::memmem::Finder::new(&pattern);
    let keep = needle.len().saturating_sub(1);
    let mut buffer: Vec<u8> = Vec::with_capacity(CHUNK + keep);
    // Byte offset of buffer[0], and of the start of `line`.
    let mut base = offset;
    let mut line_start = offset;
    let mut last = None;
    let mut chunk = vec![0u8; CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let read = match file.read(&mut chunk) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        // `buffer` keeps the last `keep` bytes of the previous chunk, whose
        // newlines are already counted.
        let counted = buffer.len();
        buffer.extend_from_slice(&chunk[..read]);
        let folded;
        let hay: &[u8] = if fold {
            folded = buffer.to_ascii_lowercase();
            &folded
        } else {
            &buffer
        };
        let mut lines_iter = memchr::memchr_iter(b'\n', &buffer[counted..]).map(|at| at + counted);
        let mut next_newline = lines_iter.next();
        for found in finder.find_iter(hay) {
            while let Some(at) = next_newline.filter(|&at| at < found) {
                line += 1;
                line_start = base + at as u64 + 1;
                next_newline = lines_iter.next();
            }
            if line >= until {
                return Ok(last);
            }
            // A match across a newline is not a line match.
            if memchr::memchr(b'\n', &buffer[found..found + needle.len()]).is_some() {
                continue;
            }
            let hit = Hit {
                line,
                start: (base + found as u64 - line_start) as usize,
                len: needle.len(),
            };
            if forward {
                if line >= from {
                    return Ok(Some(hit));
                }
            } else {
                last = Some(hit);
            }
        }
        while let Some(at) = next_newline {
            line += 1;
            line_start = base + at as u64 + 1;
            next_newline = lines_iter.next();
        }
        scanned.fetch_add(read as u64, Ordering::Relaxed);
        if read == 0 || line >= until {
            return Ok(last);
        }
        let drop_bytes = buffer.len().saturating_sub(keep);
        // A match found in the kept tail is found again next chunk; skip
        // past what was already reported by only keeping bytes that could
        // start a new match.
        buffer.drain(..drop_bytes);
        base += drop_bytes as u64;
    }
}

/// `text` from display cell `left`, at most `width` cells; tabs expand to
/// `tab` cells and control characters show as `·`.
pub fn visible(text: &str, left: usize, width: usize, tab: usize) -> String {
    let mut out = String::new();
    let mut cell = 0usize;
    for c in text.chars() {
        let (shown, w) = match c {
            '\t' => {
                let w = tab.max(1) - cell % tab.max(1);
                (None, w)
            }
            c if c.is_control() => (Some('·'), 1),
            c => (Some(c), c.width().unwrap_or(0)),
        };
        let end = cell + w;
        if end > left && cell >= left {
            if end - left > width {
                break;
            }
            match shown {
                Some(c) => out.push(c),
                None => out.extend(std::iter::repeat_n(' ', w)),
            }
        } else if end > left {
            // A wide character or tab cut by the left edge.
            out.extend(std::iter::repeat_n(' ', end - left));
        }
        cell = end;
        if cell >= left + width {
            break;
        }
    }
    out
}

/// Display cells of `text` up to byte `byte`.
pub fn cells_to(text: &str, byte: usize, tab: usize) -> usize {
    let mut cell = 0usize;
    for (at, c) in text.char_indices() {
        if at >= byte {
            break;
        }
        cell += match c {
            '\t' => tab.max(1) - cell % tab.max(1),
            c if c.is_control() => 1,
            c => c.width().unwrap_or(0),
        };
    }
    cell
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn wait(view: &LargeView) {
        for _ in 0..500 {
            if view.progress().done {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("indexing did not finish");
    }

    fn file(text: &str) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file
    }

    fn search(view: &mut LargeView, query: &str, forward: bool) -> Found {
        view.search(query, forward);
        for _ in 0..500 {
            if let Some(found) = view.poll_search(10) {
                return found;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("search did not finish");
    }

    #[test]
    fn reads_any_line_from_the_sparse_index() {
        let text: String = (0..2000).map(|n| format!("line {n}\r\n")).collect();
        let f = file(&text);
        let mut view = LargeView::open(f.path().to_path_buf()).unwrap();
        wait(&view);
        // 2000 lines, then the empty line after the last newline.
        assert_eq!(view.lines(), 2001);
        let lines = view.read_lines(1234, 3).unwrap();
        assert_eq!(lines[0].0, "line 1234");
        assert_eq!(lines[2].0, "line 1236");
        view.go_to(1999, 10);
        assert_eq!(view.top, 1990);
        assert_eq!(view.screen(10)[9].0, "line 1999");
        view.scroll(-5, 10);
        assert_eq!((view.top, view.line), (1985, 1994));
        assert_eq!(view.current_text().unwrap().0, "line 1994");
    }

    #[test]
    fn cuts_very_long_lines() {
        let text = format!("{}\nnext", "x".repeat(LINE_CAP + 10));
        let f = file(&text);
        let view = LargeView::open(f.path().to_path_buf()).unwrap();
        wait(&view);
        let lines = view.read_lines(0, 5).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].0.len(), LINE_CAP);
        assert!(lines[0].1);
        assert_eq!(lines[1], ("next".to_string(), false));
    }

    #[test]
    fn search_wraps_and_ignores_ascii_case() {
        let text: String = (0..3000)
            .map(|n| match n {
                10 => "an Error here\n".to_string(),
                2500 => "Việt ERROR again\n".to_string(),
                n => format!("row {n}\n"),
            })
            .collect();
        let f = file(&text);
        let mut view = LargeView::open(f.path().to_path_buf()).unwrap();
        wait(&view);
        assert_eq!(
            search(&mut view, "error", true),
            Found::Hit(Hit {
                line: 10,
                start: 3,
                len: 5
            })
        );
        let Found::Hit(hit) = search(&mut view, "error", true) else {
            panic!()
        };
        assert_eq!((hit.line, hit.start), (2500, "Việt ".len()));
        // Wraps to the top.
        assert!(matches!(search(&mut view, "error", true), Found::Hit(h) if h.line == 10));
        // Backward from line 10 wraps to the bottom.
        assert!(matches!(search(&mut view, "error", false), Found::Hit(h) if h.line == 2500));
        // A capital letter makes the search exact.
        assert!(matches!(search(&mut view, "Error", true), Found::Hit(h) if h.line == 10));
        assert_eq!(search(&mut view, "nothing", true), Found::None);
        assert_eq!(view.hit, None);
    }

    #[test]
    fn shows_cells_from_the_left_edge() {
        assert_eq!(visible("a\tb", 0, 10, 4), "a   b");
        assert_eq!(visible("abcdef", 2, 3, 4), "cde");
        assert_eq!(visible("日本語", 1, 4, 4), " 本");
        assert_eq!(cells_to("a\tb", 2, 4), 4);
    }
}
