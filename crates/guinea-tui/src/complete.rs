//! Word completion (Notepad++ Edit › Auto-Completion › Word Completion):
//! words from the open tabs, offered for the word ending at the caret.
//!
//! Each document revision is indexed once, on a worker, into a sorted list of
//! distinct words; the UI keeps the indexes of the open tabs and looks up a
//! prefix by binary search, so a popup never scans text on the input thread
//! and typing goes on while an index is being built.
use guinea_core::{ContentSnapshot, Document, TextBuffer};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

/// Longest word indexed or completed, in scalars.
pub const MAX_WORD: usize = 64;
/// Shortest word worth offering.
const MIN_WORD: usize = 2;
/// Text indexed per document (the rest of a larger document is skipped).
const MAX_SCAN_BYTES: usize = 32 << 20;
/// Distinct words kept per document.
const MAX_WORDS: usize = 200_000;
/// Index entries visited per document for one prefix.
const MAX_VISIT: usize = 20_000;
/// Candidates kept for one prefix.
pub const MAX_CANDIDATES: usize = 500;
/// Rows the popup shows at once.
pub const SHOWN: usize = 8;

/// Letters, digits, `_` and combining marks (so NFD Vietnamese stays whole).
pub fn word_char(c: char) -> bool {
    c.is_alphanumeric()
        || c == '_'
        || matches!(
            c,
            '\u{300}'..='\u{36f}'
                | '\u{1ab0}'..='\u{1aff}'
                | '\u{1dc0}'..='\u{1dff}'
                | '\u{20d0}'..='\u{20ff}'
                | '\u{fe20}'..='\u{fe2f}'
        )
}

/// A word starts with a letter or `_` (numbers are not offered).
fn word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

/// The word ending at the caret: its first scalar index and its text. None
/// with a selection, without a word, or for a word longer than [`MAX_WORD`].
pub fn prefix(document: &Document) -> Option<(usize, String)> {
    if !document.selection().is_empty() {
        return None;
    }
    let caret = document.cursor();
    let buffer = document.buffer();
    let line_start = buffer.line_to_char(buffer.char_to_line(caret).ok()?).ok()?;
    let from = line_start.max(caret.saturating_sub(MAX_WORD + 1));
    let text = buffer.slice(from..caret).ok()?;
    let chars: Vec<char> = text.chars().collect();
    let count = chars.iter().rev().take_while(|c| word_char(**c)).count();
    if count == 0 || count > MAX_WORD {
        return None;
    }
    let word: String = chars[chars.len() - count..].iter().collect();
    let start = caret - count;
    (word.chars().next().is_some_and(word_start) && document.is_grapheme_boundary(start))
        .then_some((start, word))
}

struct Entry {
    /// Lower-case form, the sort and lookup key.
    key: Box<str>,
    word: Box<str>,
    count: u32,
}

/// Distinct words of one document revision, sorted by lower-case key.
pub struct Index {
    words: Vec<Entry>,
}

impl Index {
    /// None when cancelled.
    pub fn build(text: &ContentSnapshot, cancel: &AtomicBool) -> Option<Self> {
        let mut counts: HashMap<Box<str>, u32> = HashMap::new();
        let mut word = String::new();
        let mut length = 0;
        let mut scanned = 0;
        let mut cancelled = false;
        let mut full = false;
        let mut add = |word: &mut String, length: &mut usize, full: &mut bool| {
            if (MIN_WORD..=MAX_WORD).contains(length) && word.chars().next().is_some_and(word_start)
            {
                if let Some(count) = counts.get_mut(word.as_str()) {
                    *count = count.saturating_add(1);
                } else if counts.len() < MAX_WORDS {
                    counts.insert(word.as_str().into(), 1);
                } else {
                    *full = true;
                }
            }
            word.clear();
            *length = 0;
        };
        text.visit_chunks(&mut |chunk| {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                return false;
            }
            for c in chunk.chars() {
                if word_char(c) {
                    if length < MAX_WORD {
                        word.push(c);
                    }
                    length += 1;
                } else if length > 0 {
                    add(&mut word, &mut length, &mut full);
                }
            }
            scanned += chunk.len();
            scanned < MAX_SCAN_BYTES && !full
        });
        if cancelled {
            return None;
        }
        if length > 0 {
            add(&mut word, &mut length, &mut full);
        }
        let mut words: Vec<Entry> = counts
            .into_iter()
            .map(|(word, count)| Entry {
                key: word.to_lowercase().into(),
                word,
                count,
            })
            .collect();
        words.sort_unstable_by(|a, b| a.key.cmp(&b.key).then_with(|| a.word.cmp(&b.word)));
        Some(Self { words })
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.words.len()
    }

    /// Adds the words starting with `key` (lower case) to `scores`.
    fn collect(&self, key: &str, weight: u32, scores: &mut HashMap<Box<str>, u64>) {
        let start = self.words.partition_point(|e| &*e.key < key);
        for entry in self.words[start..]
            .iter()
            .take(MAX_VISIT)
            .take_while(|e| e.key.starts_with(key))
        {
            let score = u64::from(entry.count) * u64::from(weight);
            *scores.entry(entry.word.clone()).or_default() += score;
        }
    }
}

/// Words completing `prefix`, best first: those that start with it exactly
/// (case included), then by how often they occur (the active tab counts
/// more), then shorter, then alphabetical. The prefix itself is left out.
pub fn candidates(sources: &[(Arc<Index>, u32)], prefix: &str) -> Vec<String> {
    let key = prefix.to_lowercase();
    let mut scores = HashMap::new();
    for (index, weight) in sources {
        index.collect(&key, *weight, &mut scores);
    }
    let mut words: Vec<(Box<str>, u64)> = scores
        .into_iter()
        .filter(|(word, _)| &**word != prefix)
        .collect();
    words.sort_unstable_by(|(a, x), (b, y)| {
        (!a.starts_with(prefix))
            .cmp(&!b.starts_with(prefix))
            .then(y.cmp(x))
            .then(a.chars().count().cmp(&b.chars().count()))
            .then(a.cmp(b))
    });
    words.truncate(MAX_CANDIDATES);
    words.into_iter().map(|(word, _)| word.into()).collect()
}

/// A document to index: id, revision, weight in the ranking, text.
pub struct Pending {
    pub id: u64,
    pub revision: u64,
    pub weight: u32,
    pub text: ContentSnapshot,
}

/// A built index: id, revision, weight, index.
pub type Built = (u64, u64, u32, Arc<Index>);

/// Indexes documents on a worker, under the shared CPU permit.
pub struct Job {
    rx: mpsc::Receiver<Vec<Built>>,
    cancel: Arc<AtomicBool>,
}

impl Job {
    pub fn start(pending: Vec<Pending>) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let _permit = loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(permit) = crate::work::Permit::acquire() {
                    break permit;
                }
                std::thread::sleep(Duration::from_millis(2));
            };
            let mut built = Vec::with_capacity(pending.len());
            for item in pending {
                let Some(index) = Index::build(&item.text, &stop) else {
                    return;
                };
                built.push((item.id, item.revision, item.weight, Arc::new(index)));
            }
            let _ = tx.send(built);
        });
        Self { rx, cancel }
    }

    /// Some(Ok) once built, Some(Err) if the worker stopped without a result.
    pub fn poll(&self) -> Option<Result<Vec<Built>, ()>> {
        match self.rx.try_recv() {
            Ok(built) => Some(Ok(built)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The completion popup of the active document.
pub struct Popup {
    pub doc: u64,
    /// First scalar of the word being completed.
    pub start: usize,
    pub prefix: String,
    pub items: Vec<String>,
    pub selected: usize,
    pub top: usize,
    pub sources: Vec<(Arc<Index>, u32)>,
    /// Indexes still being built; the popup shows a waiting row meanwhile.
    pub job: Option<Job>,
    /// Completions from the language server (listed first), and whether
    /// they are still awaited.
    pub server: Vec<String>,
    pub waiting_server: bool,
}

impl Popup {
    pub fn refilter(&mut self) {
        let words = candidates(&self.sources, &self.prefix);
        if self.server.is_empty() {
            self.items = words;
        } else {
            // The server's items that start with the typed text (any case),
            // in its order, then the words it did not offer.
            let prefix = self.prefix.to_lowercase();
            let mut items: Vec<String> = self
                .server
                .iter()
                .filter(|item| *item != &self.prefix && item.to_lowercase().starts_with(&prefix))
                .take(MAX_CANDIDATES)
                .cloned()
                .collect();
            let known: std::collections::HashSet<&str> = items.iter().map(String::as_str).collect();
            let rest: Vec<String> = words
                .into_iter()
                .filter(|w| !known.contains(w.as_str()))
                .collect();
            items.extend(rest);
            items.truncate(MAX_CANDIDATES);
            self.items = items;
        }
        self.selected = 0;
        self.top = 0;
    }

    /// Moves the selection, wrapping at both ends for single steps.
    pub fn step(&mut self, delta: isize) {
        let len = self.items.len();
        if len == 0 {
            return;
        }
        self.selected = if delta.abs() == 1 {
            (self.selected as isize + delta).rem_euclid(len as isize) as usize
        } else {
            (self.selected as isize + delta).clamp(0, len as isize - 1) as usize
        };
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + SHOWN {
            self.top = self.selected + 1 - SHOWN;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(text: &str) -> Arc<Index> {
        let document = Document::from_text(text);
        Arc::new(Index::build(&document.snapshot_buffer(), &AtomicBool::new(false)).unwrap())
    }

    #[test]
    fn index_counts_distinct_words_and_skips_numbers_short_and_long_words() {
        let long = "x".repeat(MAX_WORD + 1);
        let idx = index(&format!(
            "alpha beta alpha a 2026 x1 _private {long} tiếng tiếng"
        ));
        let words = candidates(&[(idx.clone(), 1)], "");
        // Equal counts: shorter first.
        assert_eq!(words, ["alpha", "tiếng", "x1", "beta", "_private"]);
        assert_eq!(idx.len(), 5);
    }

    #[test]
    fn candidates_rank_exact_case_then_frequency_and_merge_tabs() {
        let active = index("format Format formula formula forma");
        let other = index("formula fortune for");
        let sources = [(active, 4), (other, 1)];
        // "for" itself is left out; exact-case starts first, then by score.
        assert_eq!(
            candidates(&sources, "for"),
            ["formula", "forma", "format", "fortune", "Format"]
        );
        // No exact-case start: by score, shorter, then alphabetical.
        assert_eq!(
            candidates(&sources, "FOR"),
            ["formula", "forma", "Format", "format", "for", "fortune"]
        );
        assert!(candidates(&sources, "zz").is_empty());
    }

    #[test]
    fn vietnamese_nfc_nfd_and_crlf_words_stay_whole() {
        let nfd = "Vie\u{323}\u{302}t";
        let idx = index(&format!("Việt Nam\r\n{nfd} nam\r\nViệc"));
        let words = candidates(&[(idx, 1)], "Vi");
        assert!(words.contains(&"Việt".to_string()));
        assert!(words.contains(&nfd.to_string()));
        assert!(words.contains(&"Việc".to_string()));
    }

    #[test]
    fn prefix_is_the_word_before_the_caret() {
        let mut document = Document::from_text("let số_lượng = cou\nfoo");
        document.select(18, 18).unwrap();
        assert_eq!(prefix(&document), Some((15, "cou".into())));
        document.select(16, 16).unwrap();
        assert_eq!(prefix(&document), Some((15, "c".into())));
        document.select(15, 15).unwrap();
        assert_eq!(prefix(&document), None, "after a space");
        document.select(14, 18).unwrap();
        assert_eq!(prefix(&document), None, "a selection");
        document.select(19, 19).unwrap();
        assert_eq!(prefix(&document), None, "line start");
        let mut digits = Document::from_text("x 12ab");
        digits.select(6, 6).unwrap();
        assert_eq!(prefix(&digits), None, "starts with a digit");
        let mut long = Document::from_text(&"y".repeat(MAX_WORD + 1));
        long.select(MAX_WORD + 1, MAX_WORD + 1).unwrap();
        assert_eq!(prefix(&long), None);
    }

    #[test]
    fn popup_steps_wrap_and_keep_the_selection_visible() {
        let mut popup = Popup {
            server: Vec::new(),
            waiting_server: false,
            doc: 1,
            start: 0,
            prefix: "w".into(),
            items: (0..20).map(|i| format!("w{i}")).collect(),
            selected: 0,
            top: 0,
            sources: Vec::new(),
            job: None,
        };
        popup.step(-1);
        assert_eq!((popup.selected, popup.top), (19, 12));
        popup.step(1);
        assert_eq!((popup.selected, popup.top), (0, 0));
        popup.step(SHOWN as isize);
        assert_eq!((popup.selected, popup.top), (8, 1));
        popup.step(100);
        assert_eq!(popup.selected, 19);
    }

    #[test]
    fn a_cancelled_build_returns_nothing_and_a_job_delivers_indexes() {
        let document = Document::from_text("one two three");
        assert!(Index::build(&document.snapshot_buffer(), &AtomicBool::new(true)).is_none());
        let job = Job::start(vec![Pending {
            id: 7,
            revision: 3,
            weight: 4,
            text: document.snapshot_buffer(),
        }]);
        let built = loop {
            if let Some(result) = job.poll() {
                break result.unwrap();
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(built.len(), 1);
        assert_eq!((built[0].0, built[0].1, built[0].2), (7, 3, 4));
        assert_eq!(built[0].3.len(), 3);
    }
}
