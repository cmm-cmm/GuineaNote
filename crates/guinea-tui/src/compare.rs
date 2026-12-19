//! Compare two tabs (like the Notepad++ Compare plugin): a line diff of two
//! documents shown as a unified view in a read-only tab, with the changed
//! part of paired lines marked.
//!
//! The diff is Myers' O((N+M)·D) algorithm after trimming the common start
//! and end, with D capped at [`MAX_DISTANCE`]; beyond it the differing middle
//! is shown as one block. Lines are compared without their line endings.
use crate::i18n::Locale;
use guinea_core::ContentSnapshot;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

/// Each document compared at most this large.
pub const MAX_BYTES: usize = 32 << 20;
/// Edit distance (changed lines) the exact diff handles.
const MAX_DISTANCE: usize = 2_000;
/// Unchanged lines shown around each change.
const CONTEXT: usize = 3;
/// Output bounds, like review output.
const MAX_LINES: usize = 100_000;
const MAX_OUTPUT_BYTES: usize = 16 << 20;
/// Longer lines are cut in the view (and get no in-line marks).
const MAX_LINE_CHARS: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Header,
    Context,
    Removed,
    Added,
}

/// One side of the comparison.
#[derive(Debug, Clone)]
pub struct Side {
    pub id: u64,
    pub revision: u64,
    pub name: String,
}

pub struct Request {
    pub a: (Side, ContentSnapshot),
    pub b: (Side, ContentSnapshot),
    pub locale: Locale,
}

/// What the compare tab knows about its lines.
pub struct Diff {
    pub a: Side,
    pub b: Side,
    pub kinds: Vec<Kind>,
    /// (old line, new line) of each output line, 0-based.
    pub lines: Vec<(Option<u32>, Option<u32>)>,
    /// Changed scalars inside output lines, sorted by line.
    pub marks: Vec<(usize, Range<usize>)>,
    /// Output lines of the change headers.
    pub hunks: Vec<usize>,
    pub changes: usize,
    pub removed: usize,
    pub added: usize,
}

impl Diff {
    pub fn kind(&self, line: usize) -> Kind {
        self.kinds.get(line).copied().unwrap_or(Kind::Info)
    }

    /// The in-line mark of `line`, if any.
    pub fn mark(&self, line: usize) -> Option<Range<usize>> {
        let at = self.marks.partition_point(|(l, _)| *l < line);
        self.marks
            .get(at)
            .filter(|(l, _)| *l == line)
            .map(|(_, r)| r.clone())
    }

    /// The next (or previous) change header from `line`, wrapping.
    pub fn step(&self, line: usize, forward: bool) -> Option<usize> {
        if forward {
            self.hunks
                .iter()
                .copied()
                .find(|&h| h > line)
                .or(self.hunks.first().copied())
        } else {
            self.hunks
                .iter()
                .rev()
                .copied()
                .find(|&h| h < line)
                .or(self.hunks.last().copied())
        }
    }

    /// Where Enter on `line` goes: (true for the new side, line). A header
    /// goes to the first line of its change.
    pub fn target(&self, line: usize) -> Option<(bool, usize)> {
        let line = if self.kind(line) == Kind::Header {
            line + 1
                + (line + 1..self.kinds.len())
                    .take_while(|&l| self.kinds[l] == Kind::Context)
                    .count()
        } else {
            line
        };
        let (old, new) = *self.lines.get(line)?;
        match self.kind(line) {
            Kind::Removed => old.map(|l| (false, l as usize)),
            Kind::Added | Kind::Context => new.map(|l| (true, l as usize)),
            _ => None,
        }
    }
}

/// Lines without their endings, and whether any line ended in CRLF.
fn lines(text: &str) -> (Vec<&str>, bool) {
    let mut crlf = false;
    let mut out: Vec<&str> = text
        .split('\n')
        .map(|line| {
            if let Some(line) = line.strip_suffix('\r') {
                crlf = true;
                line
            } else {
                line
            }
        })
        .collect();
    // A final newline does not start another line here.
    if out.len() > 1 && out.last() == Some(&"") {
        out.pop();
    }
    if text.is_empty() {
        out.clear();
    }
    (out, crlf)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Equal,
    Delete,
    Insert,
}

/// Myers' shortest edit script for `a` → `b`, or None past `max` edits.
/// The trace keeps only the diagonals each round can reach (O(D²) memory).
fn myers(a: &[u32], b: &[u32], max: usize, cancel: &AtomicBool) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (max as isize).min(n + m);
    // v[k] for k in -max-1..=max+1.
    let offset = max + 1;
    let mut v = vec![0isize; (2 * max + 3) as usize];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'outer: for d in 0..=max {
        if d % 64 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        trace.push(v[(offset - d - 1) as usize..=(offset + d + 1) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let at = (offset + k) as usize;
            let mut x = if k == -d || (k != d && v[at - 1] < v[at + 1]) {
                v[at + 1]
            } else {
                v[at - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[at] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }
    let found = found?;
    let mut ops = Vec::with_capacity((n + m) as usize);
    let (mut x, mut y) = (n, m);
    for d in (0..=found).rev() {
        let row = &trace[d as usize];
        let get = |k: isize| row[(k + d + 1) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && get(k - 1) < get(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = get(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            ops.push(Op::Equal);
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            ops.push(if x == prev_x { Op::Insert } else { Op::Delete });
        }
        x = prev_x;
        y = prev_y;
    }
    ops.reverse();
    Some(ops)
}

/// The scalars that differ between two paired lines: the part between
/// their common start and common end, for each side.
fn inline_change(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (prefix..a.len() - suffix, prefix..b.len() - suffix)
}

/// Outcome of a comparison: the tab text and its line data.
pub struct Outcome {
    pub text: String,
    pub diff: Diff,
}

struct Writer {
    text: String,
    kinds: Vec<Kind>,
    lines: Vec<(Option<u32>, Option<u32>)>,
    marks: Vec<(usize, Range<usize>)>,
    hunks: Vec<usize>,
    digits: usize,
    full: bool,
}

impl Writer {
    fn room(&self) -> bool {
        self.kinds.len() < MAX_LINES && self.text.len() < MAX_OUTPUT_BYTES
    }

    fn push(&mut self, kind: Kind, numbers: (Option<u32>, Option<u32>), line: &str) {
        if !self.room() {
            self.full = true;
            return;
        }
        self.text.push_str(line);
        self.text.push('\n');
        self.kinds.push(kind);
        self.lines.push(numbers);
    }

    /// A diff row: old and new numbers, a marker and the line, with the
    /// changed scalars of the line (relative to it) marked.
    fn row(
        &mut self,
        kind: Kind,
        numbers: (Option<u32>, Option<u32>),
        text: &str,
        mark: Option<Range<usize>>,
    ) {
        let number = |n: Option<u32>| n.map_or(String::new(), |n| (n + 1).to_string());
        let marker = match kind {
            Kind::Removed => '−',
            Kind::Added => '+',
            _ => ' ',
        };
        let (shown, cut) = match text.char_indices().nth(MAX_LINE_CHARS) {
            Some((at, _)) => (&text[..at], true),
            None => (text, false),
        };
        let head = format!(
            "{:>w$} {:>w$} {marker} ",
            number(numbers.0),
            number(numbers.1),
            w = self.digits
        );
        let line = self.kinds.len();
        let row = format!("{head}{shown}{}", if cut { "…" } else { "" });
        self.push(kind, numbers, &row);
        if let Some(mark) = mark.filter(|m| !m.is_empty() && !cut) {
            let at = head.chars().count();
            if self.kinds.len() > line {
                self.marks.push((line, at + mark.start..at + mark.end));
            }
        }
    }
}

/// Compares the two sides; None when cancelled.
pub fn compare(request: &Request, cancel: &AtomicBool) -> Option<Outcome> {
    let locale = request.locale;
    let a_text = request.a.1.text();
    let b_text = request.b.1.text();
    let (a_lines, a_crlf) = lines(&a_text);
    let (b_lines, b_crlf) = lines(&b_text);
    // Equal starts and ends are trimmed by comparing the lines themselves;
    // only the middle is interned, so its lines compare as integer ids.
    let prefix = a_lines
        .iter()
        .zip(&b_lines)
        .take_while(|(x, y)| x == y)
        .count();
    let suffix = a_lines[prefix..]
        .iter()
        .rev()
        .zip(b_lines[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let a_middle = &a_lines[prefix..a_lines.len() - suffix];
    let b_middle = &b_lines[prefix..b_lines.len() - suffix];
    let mut ids: HashMap<&str, u32> = HashMap::new();
    fn intern<'t>(ids: &mut HashMap<&'t str, u32>, lines: &[&'t str]) -> Vec<u32> {
        lines
            .iter()
            .map(|line| {
                let next = ids.len() as u32;
                *ids.entry(line).or_insert(next)
            })
            .collect()
    }
    let a_ids = intern(&mut ids, a_middle);
    let b_ids = intern(&mut ids, b_middle);
    let (a_mid, b_mid) = (&a_ids[..], &b_ids[..]);
    let mut coarse = false;
    let middle = match myers(a_mid, b_mid, MAX_DISTANCE, cancel) {
        Some(ops) => ops,
        None if cancel.load(Ordering::Relaxed) => return None,
        None => {
            coarse = true;
            let mut ops = vec![Op::Delete; a_mid.len()];
            ops.extend(std::iter::repeat_n(Op::Insert, b_mid.len()));
            ops
        }
    };
    let mut ops = vec![Op::Equal; prefix];
    ops.extend(middle);
    ops.extend(std::iter::repeat_n(Op::Equal, suffix));

    // Runs of changes: (start in ops, end in ops).
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while i < ops.len() {
        if ops[i] == Op::Equal {
            i += 1;
            continue;
        }
        let start = i;
        while i < ops.len() && ops[i] != Op::Equal {
            i += 1;
        }
        runs.push(start..i);
    }
    let removed = ops.iter().filter(|o| **o == Op::Delete).count();
    let added = ops.iter().filter(|o| **o == Op::Insert).count();
    // Line numbers before each op.
    let mut at = Vec::with_capacity(ops.len() + 1);
    let (mut x, mut y) = (0u32, 0u32);
    for op in &ops {
        at.push((x, y));
        match op {
            Op::Equal => {
                x += 1;
                y += 1;
            }
            Op::Delete => x += 1,
            Op::Insert => y += 1,
        }
    }
    at.push((x, y));
    let digits = a_lines.len().max(b_lines.len()).max(1).to_string().len();
    let mut out = Writer {
        text: String::new(),
        kinds: Vec::new(),
        lines: Vec::new(),
        marks: Vec::new(),
        hunks: Vec::new(),
        digits,
        full: false,
    };
    // Changes closer than two contexts share a header.
    let mut groups: Vec<Range<usize>> = Vec::new();
    for run in &runs {
        match groups.last_mut() {
            Some(last) if run.start - last.end <= 2 * CONTEXT => last.end = run.end,
            _ => groups.push(run.clone()),
        }
    }
    let (a, b) = (&request.a.0, &request.b.0);
    let summary = match locale {
        Locale::Vi => format!(
            "So sánh {} ↔ {} · {} chỗ khác · −{removed} +{added} dòng",
            a.name,
            b.name,
            groups.len()
        ),
        Locale::En => format!(
            "Compare {} ↔ {} · {} {} · −{removed} +{added} lines",
            a.name,
            b.name,
            groups.len(),
            if groups.len() == 1 {
                "change"
            } else {
                "changes"
            }
        ),
    };
    out.push(Kind::Info, (None, None), &summary);
    let mut notes = Vec::new();
    let changes = groups.len();
    if groups.is_empty() {
        notes.push(match locale {
            Locale::Vi => "Hai thẻ giống nhau".to_string(),
            Locale::En => "The tabs are identical".to_string(),
        });
    } else {
        notes.push(match locale {
            Locale::Vi => {
                "Enter mở dòng trong thẻ của nó · n / p chỗ khác sau / trước · r so sánh lại"
                    .to_string()
            }
            Locale::En => {
                "Enter opens the line in its tab · n / p next / previous change · r compare again"
                    .to_string()
            }
        });
    }
    if a_crlf != b_crlf {
        notes.push(match locale {
            Locale::Vi => "Kiểu xuống dòng khác nhau (LF và CRLF); nội dung dòng được so không tính kiểu xuống dòng".into(),
            Locale::En => "Line endings differ (LF and CRLF); lines are compared without them".into(),
        });
    }
    if coarse {
        notes.push(match locale {
            Locale::Vi => {
                format!("Hơn {MAX_DISTANCE} dòng khác nhau: phần giữa hiện thành một khối")
            }
            Locale::En => {
                format!("More than {MAX_DISTANCE} lines differ: the middle is shown as one block")
            }
        });
    }
    out.push(Kind::Info, (None, None), &notes.join(" · "));
    for group in groups {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let from = group.start.saturating_sub(CONTEXT);
        let to = (group.end + CONTEXT).min(ops.len());
        let (a0, b0) = at[from];
        let (a1, b1) = at[to];
        out.push(Kind::Info, (None, None), "");
        out.hunks.push(out.kinds.len());
        out.push(
            Kind::Header,
            (None, None),
            &format!("@@ −{},{} +{},{} @@", a0 + 1, a1 - a0, b0 + 1, b1 - b0),
        );
        let mut i = from;
        while i < to {
            if ops[i] == Op::Equal {
                let (x, y) = at[i];
                out.row(Kind::Context, (Some(x), Some(y)), b_lines[y as usize], None);
                i += 1;
                continue;
            }
            // A run: deletions, then insertions; pairs get in-line marks.
            let start = i;
            while i < to && ops[i] != Op::Equal {
                i += 1;
            }
            let run = &ops[start..i];
            let old: Vec<u32> = (start..i)
                .filter(|&j| ops[j] == Op::Delete)
                .map(|j| at[j].0)
                .collect();
            let new: Vec<u32> = (start..i)
                .filter(|&j| ops[j] == Op::Insert)
                .map(|j| at[j].1)
                .collect();
            debug_assert_eq!(old.len() + new.len(), run.len());
            let pairs = old.len().min(new.len());
            let mut marks = Vec::with_capacity(pairs);
            for p in 0..pairs {
                let (o, n) = (a_lines[old[p] as usize], b_lines[new[p] as usize]);
                marks.push((o.len() + n.len() <= 2 * MAX_LINE_CHARS).then(|| inline_change(o, n)));
            }
            for (p, line) in old.iter().enumerate() {
                let mark = marks.get(p).cloned().flatten().map(|(m, _)| m);
                out.row(
                    Kind::Removed,
                    (Some(*line), None),
                    a_lines[*line as usize],
                    mark,
                );
            }
            for (p, line) in new.iter().enumerate() {
                let mark = marks.get(p).cloned().flatten().map(|(_, m)| m);
                out.row(
                    Kind::Added,
                    (None, Some(*line)),
                    b_lines[*line as usize],
                    mark,
                );
            }
        }
        if out.full {
            break;
        }
    }
    if out.full {
        out.full = false;
        out.kinds.pop();
        out.lines.pop();
        let note = match locale {
            Locale::Vi => format!("… chỉ hiện {MAX_LINES} dòng đầu"),
            Locale::En => format!("… output limited to {MAX_LINES} lines"),
        };
        out.text.push_str(&note);
        out.text.push('\n');
        out.kinds.push(Kind::Info);
        out.lines.push((None, None));
    }
    Some(Outcome {
        text: out.text,
        diff: Diff {
            a: a.clone(),
            b: b.clone(),
            kinds: out.kinds,
            lines: out.lines,
            marks: out.marks,
            hunks: out.hunks,
            changes,
            removed,
            added,
        },
    })
}

/// Compares on a worker under the shared CPU permit.
pub struct Job {
    rx: mpsc::Receiver<Outcome>,
    cancel: Arc<AtomicBool>,
}

impl Job {
    pub fn start(request: Request) -> Self {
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
            if let Some(outcome) = compare(&request, &stop) {
                let _ = tx.send(outcome);
            }
        });
        Self { rx, cancel }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Some(Ok) when done, Some(Err) when the worker stopped without one.
    pub fn poll(&self) -> Option<Result<Outcome, ()>> {
        match self.rx.try_recv() {
            Ok(outcome) => Some(Ok(outcome)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guinea_core::Document;

    fn side(id: u64, name: &str, text: &str) -> (Side, ContentSnapshot) {
        (
            Side {
                id,
                revision: 0,
                name: name.into(),
            },
            Document::from_text(text).snapshot_buffer(),
        )
    }

    fn run(a: &str, b: &str) -> Outcome {
        let request = Request {
            a: side(1, "a.txt", a),
            b: side(2, "b.txt", b),
            locale: Locale::En,
        };
        compare(&request, &AtomicBool::new(false)).unwrap()
    }

    fn apply(a: &[u32], b: &[u32], ops: &[Op]) -> (Vec<u32>, Vec<u32>) {
        let (mut x, mut y) = (0, 0);
        let (mut from_a, mut from_b) = (Vec::new(), Vec::new());
        for op in ops {
            match op {
                Op::Equal => {
                    assert_eq!(a[x], b[y]);
                    from_a.push(a[x]);
                    from_b.push(b[y]);
                    x += 1;
                    y += 1;
                }
                Op::Delete => {
                    from_a.push(a[x]);
                    x += 1;
                }
                Op::Insert => {
                    from_b.push(b[y]);
                    y += 1;
                }
            }
        }
        (from_a, from_b)
    }

    #[test]
    fn myers_finds_a_shortest_script() {
        let a = [1, 2, 3, 1, 2, 2, 1];
        let b = [3, 2, 1, 2, 1, 3];
        let ops = myers(&a, &b, 100, &AtomicBool::new(false)).unwrap();
        let (x, y) = apply(&a, &b, &ops);
        assert_eq!((x.as_slice(), y.as_slice()), (&a[..], &b[..]));
        // The classic example has distance 5.
        assert_eq!(ops.iter().filter(|o| **o != Op::Equal).count(), 5);
        assert!(myers(&a, &b, 4, &AtomicBool::new(false)).is_none());
        assert_eq!(myers(&[], &[], 10, &AtomicBool::new(false)).unwrap(), []);
        assert_eq!(
            myers(&[], &[1, 2], 10, &AtomicBool::new(false)).unwrap(),
            [Op::Insert, Op::Insert]
        );
    }

    #[test]
    fn unified_view_lists_changes_with_numbers_and_inline_marks() {
        let a = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\n";
        let b = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nTEN!\neleven\ntwelve\nthirteen\n";
        let outcome = run(a, b);
        let lines: Vec<&str> = outcome.text.lines().collect();
        assert_eq!(lines[0], "Compare a.txt ↔ b.txt · 1 change · −1 +2 lines");
        let diff = &outcome.diff;
        assert_eq!(diff.hunks.len(), 1);
        let header = diff.hunks[0];
        assert_eq!(lines[header], "@@ −7,6 +7,7 @@");
        let removed = lines.iter().position(|l| l.ends_with("− ten")).unwrap();
        assert_eq!(lines[removed], "10    − ten");
        assert_eq!(diff.kind(removed), Kind::Removed);
        assert_eq!(lines[removed + 1], "   10 + TEN!");
        assert_eq!(diff.kind(removed + 1), Kind::Added);
        // "ten" → "TEN!": everything differs in the pair.
        assert_eq!(diff.mark(removed), Some(8..11));
        assert_eq!(diff.mark(removed + 1), Some(8..12));
        assert_eq!(lines[removed + 4], "   13 + thirteen");
        assert_eq!(diff.mark(removed + 4), None, "unpaired line");
        // Enter targets: removed → old side, added and context → new side.
        assert_eq!(diff.target(removed), Some((false, 9)));
        assert_eq!(diff.target(removed + 1), Some((true, 9)));
        assert_eq!(diff.target(header), Some((false, 9)), "header → its change");
        assert_eq!(diff.target(0), None);
        assert_eq!(diff.step(0, true), Some(header));
        assert_eq!(diff.step(header, true), Some(header), "wraps");
    }

    #[test]
    fn inline_marks_are_unicode_scalars_and_crlf_is_not_a_change() {
        let outcome = run("xin chào thế giới\r\nb\r\n", "xin chào Việt Nam\nb\n");
        let diff = &outcome.diff;
        let lines: Vec<&str> = outcome.text.lines().collect();
        assert!(lines[1].contains("Line endings differ"));
        assert_eq!(diff.changes, 1);
        let removed = diff.kinds.iter().position(|k| *k == Kind::Removed).unwrap();
        let head = "1   − ".chars().count();
        assert_eq!(diff.mark(removed), Some(head + 9..head + 17));
        let marked: String = lines[removed].chars().skip(head + 9).take(8).collect();
        assert_eq!(marked, "thế giới");
    }

    #[test]
    fn identical_tabs_say_so_and_far_changes_get_separate_headers() {
        let same = run("a\nb\n", "a\nb\n");
        assert!(same.text.contains("The tabs are identical"));
        assert!(same.diff.hunks.is_empty());
        let a: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let b = a.replace("line 10\n", "changed\n").replace("line 80\n", "");
        let outcome = run(&a, &b);
        assert_eq!(outcome.diff.hunks.len(), 2);
        assert_eq!((outcome.diff.removed, outcome.diff.added), (2, 1));
        let back = outcome.diff.step(outcome.diff.hunks[0], false);
        assert_eq!(back, Some(outcome.diff.hunks[1]));
    }

    #[test]
    fn too_many_differences_become_one_block_and_cancel_stops() {
        let a: String = (0..3000).map(|i| format!("a{i}\n")).collect();
        let b: String = (0..3000).map(|i| format!("b{i}\n")).collect();
        let outcome = run(&format!("same\n{a}end\n"), &format!("same\n{b}end\n"));
        assert!(outcome.text.contains("the middle is shown as one block"));
        assert_eq!((outcome.diff.removed, outcome.diff.added), (3000, 3000));
        assert_eq!(outcome.diff.hunks.len(), 1);
        let request = Request {
            a: side(1, "a", &a),
            b: side(2, "b", &b),
            locale: Locale::Vi,
        };
        assert!(compare(&request, &AtomicBool::new(true)).is_none());
    }

    #[test]
    fn a_job_compares_on_a_worker_in_vietnamese() {
        let job = Job::start(Request {
            a: side(1, "cũ.txt", "một\nhai\n"),
            b: side(2, "mới.txt", "một\nba\n"),
            locale: Locale::Vi,
        });
        let outcome = loop {
            if let Some(result) = job.poll() {
                break result.unwrap();
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(
            outcome
                .text
                .starts_with("So sánh cũ.txt ↔ mới.txt · 1 chỗ khác · −1 +1 dòng")
        );
    }
}
