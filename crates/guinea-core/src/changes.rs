//! Change history (Notepad++ "Change History"): which lines differ from the
//! text as it was opened and as it was last saved.
//!
//! A [`Tracker`] keeps the baseline text (an O(1) rope clone that shares
//! chunks with the document) and a sorted list of hunks: line ranges of the
//! current text and the baseline lines they replace. Lines outside every hunk
//! are unchanged and map one to one. Each edit (including Undo and Redo)
//! merges the hunks it touches into one, then trims lines that are equal at
//! both ends of that hunk, so typing a character back or undoing to the
//! baseline removes the mark again.
//!
//! Comparison work per edit is bounded ([`COMPARE_LIMIT`]); a hunk that could
//! not be fully compared is kept, so a line is never reported unchanged when
//! it changed. Memory is bounded too: past [`MAX_HUNKS`] hunks, or when a
//! large baseline was replaced as a whole, the tracker drops its baseline and
//! reports every line as changed until the next save or open.

use crate::buffer::RopeyBuffer;
use ropey::RopeSlice;
use std::ops::Range;

/// Bytes compared from each end of a hunk per edit.
const COMPARE_LIMIT: usize = 16 * 1024 * 1024;
/// Hunks kept before falling back to "every line changed".
const MAX_HUNKS: usize = 20_000;
/// A baseline at least this large is dropped once it was replaced as a whole.
const LARGE_BASELINE: usize = 16 * 1024 * 1024;
/// A trimmed hunk this small is split further by a line diff, so unchanged
/// lines between two changes (Replace All, worker tools) stay unmarked.
const DIFF_LINES: usize = 20_000;
const DIFF_BYTES: usize = 4 * 1024 * 1024;
/// Edit distance (in lines) the diff explores before keeping the block whole.
const DIFF_DISTANCE: usize = 512;

/// How a line differs, for the change-history margin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineChange {
    /// Changed since the file was opened and already saved.
    Saved,
    /// Differs from the file on disk: what the next save writes.
    Unsaved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Hunk {
    current: Range<usize>,
    base: Range<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct Tracker {
    /// `None` once the tracker fell back to "every line changed".
    base: Option<RopeyBuffer>,
    hunks: Vec<Hunk>,
}

impl Tracker {
    pub(crate) fn new(buffer: &RopeyBuffer) -> Self {
        Self {
            base: Some(buffer.clone()),
            hunks: Vec::new(),
        }
    }

    /// Every line counts as changed (bounded fallback).
    pub(crate) fn whole(&self) -> bool {
        self.base.is_none()
    }

    pub(crate) fn is_clean(&self) -> bool {
        self.base.is_some() && self.hunks.is_empty()
    }

    fn fall_back(&mut self) {
        self.base = None;
        self.hunks = Vec::new();
    }

    /// `old[start..start + old_len]` (scalars) became
    /// `new[start..start + new_len]`.
    pub(crate) fn edit(
        &mut self,
        old: &RopeyBuffer,
        new: &RopeyBuffer,
        start: usize,
        old_len: usize,
        new_len: usize,
    ) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let (old_rope, new_rope) = (old.rope(), new.rope());
        if start + old_len > old_rope.len_chars() || start + new_len > new_rope.len_chars() {
            self.fall_back();
            return;
        }
        let first = old_rope.char_to_line(start);
        let old_end = old_rope.char_to_line(start + old_len) + 1;
        let new_end = new_rope.char_to_line(start + new_len) + 1;
        let delta = new_end as isize - old_end as isize;

        // Hunks that overlap or touch the edited lines are merged with them.
        let from = self.hunks.partition_point(|h| h.current.end < first);
        let to = from
            + self.hunks[from..]
                .iter()
                .take_while(|h| h.current.start <= old_end)
                .count();
        // Lines before `from` map to the baseline with this offset.
        let shift: isize = self.hunks[..from]
            .iter()
            .map(|h| h.current.len() as isize - h.base.len() as isize)
            .sum();
        let merged = &self.hunks[from..to];
        let (current_start, base_start) = match merged.first() {
            Some(h) if h.current.start <= first => (h.current.start, h.base.start),
            _ => (first, (first as isize - shift) as usize),
        };
        let shift_after = shift
            + merged
                .iter()
                .map(|h| h.current.len() as isize - h.base.len() as isize)
                .sum::<isize>();
        let (current_end, base_end) = match merged.last() {
            Some(h) if h.current.end >= old_end => (h.current.end, h.base.end),
            _ => (old_end, (old_end as isize - shift_after) as usize),
        };
        let hunk = Hunk {
            current: current_start..(current_end as isize + delta) as usize,
            base: base_start..base_end,
        };
        self.hunks.splice(from..to, [hunk]);
        for later in &mut self.hunks[from + 1..] {
            later.current.start = (later.current.start as isize + delta) as usize;
            later.current.end = (later.current.end as isize + delta) as usize;
        }
        let refined = refine(&self.hunks[from], new, &base);
        // A large baseline replaced (nearly) as a whole is not worth keeping.
        if let [hunk] = refined.as_slice()
            && hunk.base.len() + 1 >= base.rope().len_lines()
            && base.rope().len_bytes() >= LARGE_BASELINE
        {
            self.fall_back();
            return;
        }
        self.hunks.splice(from..from + 1, refined);
        if self.hunks.len() > MAX_HUNKS {
            self.fall_back();
        }
    }

    /// Whether `line` of the current text differs from the baseline.
    pub(crate) fn changed(&self, line: usize) -> bool {
        if self.whole() {
            return true;
        }
        let index = self.hunks.partition_point(|h| h.current.end <= line);
        self.hunks
            .get(index)
            .is_some_and(|h| h.current.start <= line && line < h.current.end)
    }

    /// First lines of the changed blocks (deletions have no line to mark).
    pub(crate) fn starts(&self) -> impl Iterator<Item = usize> + '_ {
        self.hunks
            .iter()
            .filter(|h| !h.current.is_empty())
            .map(|h| h.current.start)
    }
}

/// Drop the lines that are equal at both ends of `hunk`, then split what is
/// left at unchanged lines when it is small enough to diff. Empty: equal.
fn refine(hunk: &Hunk, current: &RopeyBuffer, base: &RopeyBuffer) -> Vec<Hunk> {
    let Some(trimmed) = trim(hunk, current, base) else {
        return Vec::new();
    };
    // One line against one line: trimming already found them different, so
    // a line diff cannot split the hunk. Typing lands here on every key;
    // returning early avoids copying and hashing the line on each edit.
    if trimmed.current.len() == 1 && trimmed.base.len() == 1 {
        return vec![trimmed];
    }
    let (cur, old) = (current.rope(), base.rope());
    let lines = trimmed.current.len() + trimmed.base.len();
    let bytes = cur.line_to_byte(trimmed.current.end) - cur.line_to_byte(trimmed.current.start)
        + old.line_to_byte(trimmed.base.end)
        - old.line_to_byte(trimmed.base.start);
    if trimmed.current.is_empty()
        || trimmed.base.is_empty()
        || lines > DIFF_LINES
        || bytes > DIFF_BYTES
    {
        return vec![trimmed];
    }
    let a: Vec<String> = trimmed
        .current
        .clone()
        .map(|l| cur.line(l).to_string())
        .collect();
    let b: Vec<String> = trimmed
        .base
        .clone()
        .map(|l| old.line(l).to_string())
        .collect();
    match diff(&a, &b, DIFF_DISTANCE) {
        Some(regions) => regions
            .into_iter()
            .map(|(x, y)| Hunk {
                current: trimmed.current.start + x.start..trimmed.current.start + x.end,
                base: trimmed.base.start + y.start..trimmed.base.start + y.end,
            })
            .collect(),
        None => vec![trimmed],
    }
}

/// Myers line diff of `a` (current) against `b` (baseline): the changed
/// regions in order, or `None` past `max_d` edits.
fn diff(a: &[String], b: &[String], max_d: usize) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    use std::hash::{Hash, Hasher};
    let hash = |line: &String| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        line.hash(&mut h);
        h.finish()
    };
    let (ha, hb): (Vec<u64>, Vec<u64>) =
        (a.iter().map(hash).collect(), b.iter().map(hash).collect());
    let (n, m) = (a.len() as isize, b.len() as isize);
    let equal =
        |x: isize, y: isize| ha[x as usize] == hb[y as usize] && a[x as usize] == b[y as usize];
    let limit = max_d.min(a.len() + b.len()) as isize;
    let offset = limit + 1;
    let mut v = vec![0isize; 2 * limit as usize + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=limit {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let at = (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[at - 1] < v[at + 1]) {
                v[at + 1]
            } else {
                v[at - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && equal(x, y) {
                x += 1;
                y += 1;
            }
            v[at] = x;
            if x >= n && y >= m {
                return Some(regions(&trace, d, n, m, offset));
            }
            k += 2;
        }
    }
    None
}

fn regions(
    trace: &[Vec<isize>],
    distance: isize,
    n: isize,
    m: isize,
    offset: isize,
) -> Vec<(Range<usize>, Range<usize>)> {
    let (mut x, mut y) = (n, m);
    let mut matches = Vec::new();
    for d in (1..=distance).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let at = (k + offset) as usize;
        let previous = if k == -d || (k != d && v[at - 1] < v[at + 1]) {
            k + 1
        } else {
            k - 1
        };
        let px = v[(previous + offset) as usize];
        let py = px - previous;
        while x > px && y > py {
            x -= 1;
            y -= 1;
            matches.push((x as usize, y as usize));
        }
        x = px;
        y = py;
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        matches.push((x as usize, y as usize));
    }
    matches.reverse();
    let (mut pa, mut pb) = (0usize, 0usize);
    let mut out = Vec::new();
    for (mx, my) in matches {
        if mx > pa || my > pb {
            out.push((pa..mx, pb..my));
        }
        pa = mx + 1;
        pb = my + 1;
    }
    if pa < n as usize || pb < m as usize {
        out.push((pa..n as usize, pb..m as usize));
    }
    out
}

/// Drop the lines equal at both ends of `hunk`; `None` when all are equal.
fn trim(hunk: &Hunk, current: &RopeyBuffer, base: &RopeyBuffer) -> Option<Hunk> {
    let (cur, old) = (current.rope(), base.rope());
    let cur_bytes = cur.line_to_byte(hunk.current.start)..cur.line_to_byte(hunk.current.end);
    let old_bytes = old.line_to_byte(hunk.base.start)..old.line_to_byte(hunk.base.end);
    let (a, b) = (
        cur.byte_slice(cur_bytes.clone()),
        old.byte_slice(old_bytes.clone()),
    );
    let shortest = a.len_bytes().min(b.len_bytes());
    let prefix = common_prefix(a, b, shortest.min(COMPARE_LIMIT));
    if prefix == a.len_bytes() && prefix == b.len_bytes() && hunk.current.len() == hunk.base.len() {
        return None;
    }
    // Lines wholly inside the common prefix are unchanged: the first changed
    // line is the one holding the first differing byte.
    let line = cur.byte_to_line(cur_bytes.start + prefix);
    let mut current = line..hunk.current.end;
    let mut previous = hunk.base.start + (line - hunk.current.start)..hunk.base.end;
    let room = shortest - prefix;
    let suffix = common_suffix(a, b, room.min(COMPARE_LIMIT));
    if suffix > 0 {
        let (q_cur, q_old) = (cur_bytes.end - suffix, old_bytes.end - suffix);
        let at_line_start =
            |rope: &ropey::Rope, byte: usize| rope.line_to_byte(rope.byte_to_line(byte)) == byte;
        // The common suffix may begin mid-line; trim from the first line
        // start whose preceding newline is itself inside the common part.
        let next_line = cur.byte_to_line(q_cur) + 1;
        let j_cur = if at_line_start(cur, q_cur) && at_line_start(old, q_old) {
            Some(q_cur)
        } else {
            // In the last line there is no later line start to trim from.
            (next_line < cur.len_lines()).then(|| cur.line_to_byte(next_line))
        };
        // `j_cur == end` at the end of the text trims an empty last line,
        // which both texts then have (the newline before it is common).
        if let Some(j_cur) = j_cur.filter(|&j| j <= cur_bytes.end) {
            let j_old = q_old + (j_cur - q_cur);
            current.end = cur.byte_to_line(j_cur).max(current.start);
            previous.end = old.byte_to_line(j_old).max(previous.start);
        }
    }
    if current.is_empty() && previous.is_empty() {
        return None;
    }
    Some(Hunk {
        current,
        base: previous,
    })
}

fn mismatch(a: &[u8], b: &[u8]) -> usize {
    // The baseline is a rope clone: unchanged chunks are the same memory.
    if std::ptr::eq(a, b) || a == b {
        return a.len();
    }
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn common_prefix(a: RopeSlice<'_>, b: RopeSlice<'_>, limit: usize) -> usize {
    let (mut left, mut right) = (a.chunks(), b.chunks());
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut equal = 0;
    while equal < limit {
        if x.is_empty() {
            match left.next() {
                Some(chunk) => x = chunk.as_bytes(),
                None => break,
            }
        }
        if y.is_empty() {
            match right.next() {
                Some(chunk) => y = chunk.as_bytes(),
                None => break,
            }
        }
        let n = x.len().min(y.len()).min(limit - equal);
        let same = mismatch(&x[..n], &y[..n]);
        equal += same;
        if same < n {
            break;
        }
        x = &x[n..];
        y = &y[n..];
    }
    equal.min(limit)
}

fn common_suffix(a: RopeSlice<'_>, b: RopeSlice<'_>, limit: usize) -> usize {
    let mut left = a.chunks_at_byte(a.len_bytes()).0.reversed();
    let mut right = b.chunks_at_byte(b.len_bytes()).0.reversed();
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut equal = 0;
    while equal < limit {
        if x.is_empty() {
            match left.next() {
                Some(chunk) => x = chunk.as_bytes(),
                None => break,
            }
        }
        if y.is_empty() {
            match right.next() {
                Some(chunk) => y = chunk.as_bytes(),
                None => break,
            }
        }
        let n = x.len().min(y.len()).min(limit - equal);
        let (xs, ys) = (&x[x.len() - n..], &y[y.len() - n..]);
        let same = if std::ptr::eq(xs, ys) || xs == ys {
            n
        } else {
            xs.iter()
                .rev()
                .zip(ys.iter().rev())
                .take_while(|(p, q)| p == q)
                .count()
        };
        equal += same;
        if same < n {
            break;
        }
        x = &x[..x.len() - n];
        y = &y[..y.len() - n];
    }
    equal.min(limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextBuffer;

    /// Apply `edit` (scalar range, text) and return the changed lines.
    fn run(base: &str, edits: &[(Range<usize>, &str)]) -> (String, Vec<usize>) {
        let mut buffer = RopeyBuffer::from(base);
        let mut tracker = Tracker::new(&buffer);
        for (range, text) in edits {
            let old = buffer.clone();
            buffer.remove(range.clone()).unwrap();
            buffer.insert(range.start, text).unwrap();
            tracker.edit(
                &old,
                &buffer,
                range.start,
                range.len(),
                text.chars().count(),
            );
        }
        let lines = (0..buffer.len_lines())
            .filter(|&l| tracker.changed(l))
            .collect();
        (buffer.text(), lines)
    }

    /// Reference: lines that differ, by a plain LCS line diff.
    fn reference(base: &str, current: &str) -> Vec<usize> {
        let a: Vec<&str> = base.split('\n').collect();
        let b: Vec<&str> = current.split('\n').collect();
        let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                lcs[i][j] = if a[i] == b[j] {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let (mut i, mut j, mut changed) = (0, 0, Vec::new());
        while j < b.len() {
            if i < a.len() && a[i] == b[j] {
                i += 1;
                j += 1;
            } else if i < a.len() && lcs[i + 1][j] >= lcs[i][j + 1] {
                i += 1;
            } else {
                changed.push(j);
                j += 1;
            }
        }
        changed
    }

    #[test]
    fn typing_marks_one_line_and_typing_back_clears_it() {
        let base = "one\ntwo\nthree\n";
        let (_, lines) = run(base, &[(4..4, "x")]);
        assert_eq!(lines, [1]);
        let (text, lines) = run(base, &[(4..4, "x"), (4..5, "")]);
        assert_eq!(text, base);
        assert!(lines.is_empty());
    }

    #[test]
    fn inserted_and_deleted_lines_move_the_other_marks() {
        let base = "a\nb\nc\nd\ne";
        // Change "d", then insert two lines above "b": "d" moves to line 5.
        let (text, lines) = run(base, &[(6..7, "D"), (2..2, "x\ny\n")]);
        assert_eq!(text, "a\nx\ny\nb\nc\nD\ne");
        assert_eq!(lines, [1, 2, 5]);
        // Delete the inserted lines again: only "D" stays marked.
        let (_, lines) = run(base, &[(6..7, "D"), (2..2, "x\ny\n"), (2..6, "")]);
        assert_eq!(lines, [3]);
        // Deleting a line marks nothing (there is no line left to mark).
        let (_, lines) = run(base, &[(2..4, "")]);
        assert!(lines.is_empty());
    }

    #[test]
    fn last_line_without_newline_and_unicode_are_tracked() {
        let base = "Tiếng Việt\nđường";
        let (_, lines) = run(base, &[(11..11, "x")]);
        assert_eq!(lines, [1]);
        let (_, lines) = run(base, &[(16..16, "\n")]);
        assert_eq!(lines, [1, 2]);
        let (_, lines) = run("a\r\nb\r\n", &[(0..1, "A")]);
        assert_eq!(lines, [0]);
    }

    #[test]
    fn whole_text_replacement_is_trimmed_to_the_changed_lines() {
        let base: String = (0..2000).map(|i| format!("line {i}\n")).collect();
        let mut changed = base.clone();
        changed.replace_range(7000..7004, "LINE");
        let (_, lines) = run(&base, &[(0..base.chars().count(), &changed)]);
        assert_eq!(lines, reference(&base, &changed));
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn separate_changes_in_one_replacement_leave_the_lines_between_unmarked() {
        let base: String = (0..300).map(|i| format!("row {i}\n")).collect();
        let changed = base
            .replace("row 10\n", "row ten\n")
            .replace("row 200\n", "row 200\nnew\n")
            .replace("row 250\n", "");
        let (_, lines) = run(&base, &[(0..base.chars().count(), &changed)]);
        assert_eq!(lines, reference(&base, &changed));
        assert_eq!(lines, [10, 201]);
    }

    #[test]
    fn large_whole_replacement_falls_back_to_every_line() {
        let base = "x\n".repeat(LARGE_BASELINE / 2 + 1);
        let mut buffer = RopeyBuffer::from(base.as_str());
        let mut tracker = Tracker::new(&buffer);
        let old = buffer.clone();
        let len = buffer.len_chars();
        buffer.remove(0..len).unwrap();
        buffer.insert(0, &"y\n".repeat(10)).unwrap();
        tracker.edit(&old, &buffer, 0, len, 20);
        assert!(tracker.whole());
        assert!(tracker.changed(0) && tracker.changed(10));
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]
        /// Marks never miss a changed line, and after edits that leave the
        /// text equal to the baseline nothing is marked.
        #[test]
        fn marks_cover_every_changed_line(
            base in "[ab\n]{0,40}",
            edits in proptest::collection::vec((0usize..64, 0usize..6, "[ab\nc]{0,6}"), 1..8),
        ) {
            let mut text = base.clone();
            let mut applied = Vec::new();
            let mut removed = Vec::new();
            for (at, len, insert) in &edits {
                let chars: Vec<char> = text.chars().collect();
                let start = at % (chars.len() + 1);
                let end = (start + len).min(chars.len());
                removed.push(chars[start..end].iter().collect::<String>());
                text = chars[..start]
                    .iter()
                    .chain(insert.chars().collect::<Vec<_>>().iter())
                    .chain(chars[end..].iter())
                    .collect();
                applied.push((start..end, insert.as_str()));
            }
            let (current, lines) = run(&base, &applied);
            proptest::prop_assert_eq!(&current, &text);
            // Every line that is not in the LCS of some alignment must be
            // marked; check against the reference diff's changed lines that
            // differ from the baseline line at every alignment: at least,
            // a text equal to the baseline is unmarked and a different text
            // is marked somewhere.
            let expected = reference(&base, &current);
            for line in &lines {
                proptest::prop_assert!(*line < current.split('\n').count());
            }
            // Diffs are not unique, but a minimal one marks as many lines.
            if lines.len() != expected.len() {
                proptest::prop_assert!(lines.len() > expected.len());
            }
            if !expected.is_empty() {
                proptest::prop_assert!(!lines.is_empty());
            }
            let _ = removed;
            // In a document, Undo back to the opened text leaves no mark.
            let mut document = crate::Document::from_text(&base);
            for (range, insert) in &applied {
                document.select(range.start, range.end).unwrap();
                document.insert(insert).unwrap();
            }
            proptest::prop_assert_eq!(document.text(), current.clone());
            while document.undo().unwrap() {}
            proptest::prop_assert_eq!(document.text(), base.clone());
            let left: Vec<usize> = (0..document.buffer().len_lines())
                .filter(|&l| document.line_change(l).is_some())
                .collect();
            proptest::prop_assert!(left.is_empty(), "marks after undo: {:?}", left);
            // Unmarked lines must appear unchanged in the baseline in order.
            let unmarked: Vec<&str> = current
                .split('\n')
                .enumerate()
                .filter(|(i, _)| !lines.contains(i))
                .map(|(_, l)| l)
                .collect();
            let mut base_lines = base.split('\n');
            for line in unmarked {
                proptest::prop_assert!(base_lines.any(|b| b == line));
            }
        }
    }
}
