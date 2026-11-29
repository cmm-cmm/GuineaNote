//! Word wrap: a logical line shown as visual rows no wider than the text
//! area. Rows never split a grapheme cluster, so a wide character or an
//! emoji is never cut in half at the edge.
//!
//! Lines up to [`EXACT_LIMIT`] scalars wrap after whitespace (word wrap);
//! longer lines (minified files) are cut every `width` cells through the
//! core's line index, which keeps multi-MiB lines bounded. Tab stops keep
//! counting from the start of the logical line, as without wrapping.
use guinea_core::{Document, LineWindow, TextBuffer, coordinates::grapheme_cells};
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

/// Longest line (in scalars) wrapped at word boundaries. Matches the syntax
/// highlighter's visible budget; beyond it rows are cut every `width` cells.
pub(crate) const EXACT_LIMIT: usize = 16_384;

/// One visual row of a logical line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// Absolute scalar range shown on the row.
    pub start: usize,
    pub end: usize,
    /// Logical cell (counted from the line start) where the row begins.
    pub cell: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum LineRows {
    /// Rows of a line wrapped at word boundaries.
    Exact(Vec<Row>),
    /// A long line cut every `width` cells. `pending`: its display index is
    /// not built yet, so it shows as one row (the line start, read through
    /// the bounded direct path) until the layout worker indexes it.
    Cells { rows: usize, pending: bool },
}

impl LineRows {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Exact(rows) => rows.len(),
            Self::Cells { rows, .. } => *rows,
        }
    }

    /// The row showing scalar `cursor` (logical cell `cell`, unknown while
    /// a long line is indexed). A caret at a wrap point opens the next row.
    pub(crate) fn row_of(&self, cursor: usize, cell: Option<usize>, width: usize) -> usize {
        match self {
            Self::Exact(rows) => rows
                .partition_point(|r| r.start <= cursor)
                .saturating_sub(1),
            Self::Cells { rows, .. } => cell
                .map_or(0, |c| c / width.max(1))
                .min(rows.saturating_sub(1)),
        }
    }

    /// Logical cell where row `row` starts.
    pub(crate) fn cell(&self, row: usize, width: usize) -> usize {
        match self {
            Self::Exact(rows) => rows.get(row).map_or(0, |r| r.cell),
            Self::Cells { .. } => row * width.max(1),
        }
    }

    /// The text of row `row`; `None` while a long line is being indexed.
    pub(crate) fn window(
        &self,
        document: &Document,
        line: usize,
        row: usize,
        width: usize,
        tab: usize,
    ) -> Option<LineWindow> {
        match self {
            Self::Exact(rows) => {
                let row = rows.get(row)?;
                Some(LineWindow {
                    text: document.buffer().slice(row.start..row.end).ok()?,
                    char_start: row.start,
                    cell_start: row.cell,
                })
            }
            Self::Cells { pending: true, .. } => {
                let width = width.max(1);
                if row > 0 || document.layout_pending(line, tab, 0, width) {
                    return None;
                }
                document.line_window(line, 0, width, tab).ok()
            }
            Self::Cells { .. } => {
                let width = width.max(1);
                let left = row * width;
                if document.layout_pending(line, tab, 0, left.saturating_add(width)) {
                    return None;
                }
                document.line_window(line, left, width, tab).ok()
            }
        }
    }

    /// Whether `row` is the last row of the line.
    pub(crate) fn last(&self, row: usize) -> bool {
        row + 1 >= self.len()
    }
}

/// Word-wrap `text` (one whole logical line starting at scalar `start`)
/// into rows of at most `width` cells. A row breaks after the last
/// whitespace that fits; a word longer than the row breaks between
/// graphemes. A grapheme wider than the row gets a row of its own.
/// Whitespace never starts a row: it hangs, invisible, past the row end
/// (as in Notepad++), so every wrapped row begins with text.
pub(crate) fn exact_rows(text: &str, start: usize, width: usize, tab: usize) -> Vec<Row> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut row_start = start;
    let mut row_cell = 0;
    let mut index = start;
    let mut cell = 0;
    // The latest break opportunity on this row: just after whitespace.
    let mut brk: Option<(usize, usize)> = None;
    for g in text.graphemes(true) {
        let cells = grapheme_cells(g, cell, tab);
        let space = g.chars().all(char::is_whitespace);
        while !space && cell + cells - row_cell > width && index > row_start {
            let (at, at_cell) = match brk {
                Some(b) if b.0 > row_start && b.0 < index => b,
                _ => (index, cell),
            };
            rows.push(Row {
                start: row_start,
                end: at,
                cell: row_cell,
            });
            row_start = at;
            row_cell = at_cell;
            brk = None;
        }
        cell += cells;
        index += g.chars().count();
        if space {
            brk = Some((index, cell));
        }
    }
    rows.push(Row {
        start: row_start,
        end: index,
        cell: row_cell,
    });
    rows
}

/// Rows of `line` at text width `width`.
pub(crate) fn line_rows(document: &Document, line: usize, width: usize, tab: usize) -> LineRows {
    let width = width.max(1);
    let Ok(range) = document.line_bounds(line) else {
        return LineRows::Exact(vec![Row {
            start: 0,
            end: 0,
            cell: 0,
        }]);
    };
    if range.len() <= EXACT_LIMIT {
        let text = document.buffer().slice(range.clone()).unwrap_or_default();
        return LineRows::Exact(exact_rows(&text, range.start, width, tab));
    }
    if document.layout_pending(line, tab, 0, usize::MAX / 2) {
        // A multi-MiB line not indexed yet: its first row only, until the
        // layout worker (requested by the frame) has indexed it.
        return LineRows::Cells {
            rows: 1,
            pending: true,
        };
    }
    // The end of the line's display index gives its total width in cells.
    let cells = document
        .line_window(line, usize::MAX / 2, 1, tab)
        .map_or(range.len(), |w| w.cell_start);
    LineRows::Cells {
        rows: cells.div_ceil(width).max(1),
        pending: false,
    }
}

/// Scalar of the grapheme containing logical cell `target` in `window`,
/// or the window end when `target` lies beyond it. `round` moves to the
/// next grapheme when `target` is in the right half of a wide one (mouse
/// clicks); caret movement keeps the grapheme the goal column falls in.
/// `last_row`: on any other wrapped row the caret stops before the row's
/// final grapheme, because the row end is the next row's start.
pub(crate) fn char_at_cell(
    window: &LineWindow,
    target: usize,
    tab: usize,
    round: bool,
    last_row: bool,
) -> usize {
    let end = window.char_start + window.text.chars().count();
    let mut cell = window.cell_start;
    let mut index = window.char_start;
    // Start of the last grapheme seen: where a non-final row's caret stops.
    let mut previous = window.char_start;
    for g in window.text.graphemes(true) {
        let cells = grapheme_cells(g, cell, tab);
        let count = g.chars().count();
        if target < cell + cells {
            let at = if round && target - cell > cells / 2 {
                index + count
            } else {
                index
            };
            return if !last_row && at >= end { index } else { at };
        }
        cell += cells;
        previous = index;
        index += count;
    }
    if last_row { index } else { previous }
}

/// A visual position: logical line and row within it.
pub(crate) type Pos = (usize, usize);

/// Wrapped rows of the visible and nearby lines, rebuilt when the document,
/// its revision, the text width or the tab width change.
#[derive(Default)]
pub(crate) struct WrapCache {
    key: (u64, u64, usize, usize),
    lines: HashMap<usize, LineRows>,
}

/// Lines kept between rebuilds; far more than a screen needs.
const CACHE_LINES: usize = 4096;

impl WrapCache {
    pub(crate) fn rows(
        &mut self,
        document: &Document,
        line: usize,
        width: usize,
        tab: usize,
    ) -> &LineRows {
        let key = (document.id, document.revision(), width, tab);
        if self.key != key || self.lines.len() >= CACHE_LINES {
            self.lines.clear();
            self.key = key;
        }
        // An index that landed since (same revision) makes the rows exact.
        if self
            .lines
            .get(&line)
            .is_some_and(|rows| matches!(rows, LineRows::Cells { pending: true, .. }))
            && !document.layout_pending(line, tab, 0, usize::MAX / 2)
        {
            self.lines.remove(&line);
        }
        self.lines
            .entry(line)
            .or_insert_with(|| line_rows(document, line, width, tab))
    }

    /// Whether the rows of `line` wait for its long-line index.
    pub(crate) fn pending(
        &mut self,
        document: &Document,
        line: usize,
        width: usize,
        tab: usize,
    ) -> bool {
        matches!(
            self.rows(document, line, width, tab),
            LineRows::Cells { pending: true, .. }
        )
    }

    /// `pos` moved by `delta` rows, stopping at the first and last rows.
    pub(crate) fn step(
        &mut self,
        document: &Document,
        pos: Pos,
        delta: isize,
        width: usize,
        tab: usize,
    ) -> Pos {
        let lines = document.buffer().len_lines().max(1);
        let (mut line, mut row) = pos;
        line = line.min(lines - 1);
        row = row.min(
            self.rows(document, line, width, tab)
                .len()
                .saturating_sub(1),
        );
        for _ in 0..delta.unsigned_abs() {
            if delta > 0 {
                if row + 1 < self.rows(document, line, width, tab).len() {
                    row += 1;
                } else if line + 1 < lines {
                    line += 1;
                    row = 0;
                } else {
                    break;
                }
            } else if row > 0 {
                row -= 1;
            } else if line > 0 {
                line -= 1;
                row = self
                    .rows(document, line, width, tab)
                    .len()
                    .saturating_sub(1);
            } else {
                break;
            }
        }
        (line, row)
    }

    /// Whether `target` is within `height` rows from `top`.
    pub(crate) fn visible(
        &mut self,
        document: &Document,
        top: Pos,
        target: Pos,
        height: usize,
        width: usize,
        tab: usize,
    ) -> bool {
        if target < top {
            return false;
        }
        let mut pos = top;
        for _ in 0..height {
            if pos == target {
                return true;
            }
            let next = self.step(document, pos, 1, width, tab);
            if next == pos {
                break;
            }
            pos = next;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_rows(text: &str, width: usize) -> Vec<String> {
        exact_rows(text, 0, width, 4)
            .iter()
            .map(|r| text.chars().skip(r.start).take(r.end - r.start).collect())
            .collect()
    }

    #[test]
    fn wraps_after_whitespace_and_splits_only_overlong_words() {
        assert_eq!(text_rows("hello world foo", 11), ["hello world ", "foo"]);
        assert_eq!(text_rows("hello world foo", 5), ["hello ", "world ", "foo"]);
        // Spaces hang at the row end instead of starting the next row.
        assert_eq!(text_rows("ab      cd", 4), ["ab      ", "cd"]);
        assert_eq!(text_rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(text_rows("", 4), [""]);
        assert_eq!(text_rows("short", 80), ["short"]);
        // Rows cover the line exactly, in order, with no gaps or overlaps.
        let rows = exact_rows("one two three four five six", 7, 9, 4);
        assert_eq!(rows.first().unwrap().start, 7);
        for pair in rows.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        assert_eq!(rows.last().unwrap().end, 7 + 27);
    }

    #[test]
    fn rows_never_split_wide_graphemes_or_exceed_the_width() {
        let text = "界界界界界e\u{301}👩‍💻ab\t界x";
        for width in 1..12 {
            for tab in [1, 4, 8] {
                let rows = exact_rows(text, 0, width, tab);
                let mut cell = 0;
                let mut consumed = String::new();
                for row in &rows {
                    let slice: String = text
                        .chars()
                        .skip(row.start)
                        .take(row.end - row.start)
                        .collect();
                    assert_eq!(row.cell, cell, "row cell continues the line");
                    let mut used = 0;
                    let mut ink = 0;
                    for g in slice.graphemes(true) {
                        let cells = grapheme_cells(g, cell, tab);
                        used += cells;
                        cell += cells;
                        if !g.chars().all(char::is_whitespace) {
                            ink = used;
                        }
                    }
                    // Only hanging whitespace, or a single grapheme wider
                    // than the row, may pass the row end.
                    assert!(
                        ink <= width || slice.trim_end().graphemes(true).count() == 1,
                        "row {slice:?} uses {used} cells at width {width}"
                    );
                    consumed.push_str(&slice);
                }
                assert_eq!(consumed, text, "graphemes are neither lost nor split");
            }
        }
    }

    #[test]
    fn caret_rows_and_columns_round_trip() {
        let document = Document::from_text("alpha beta gamma delta\nx");
        let rows = line_rows(&document, 0, 8, 4);
        // "alpha " | "beta " | "gamma " | "delta"
        assert_eq!(rows.len(), 4);
        assert_eq!(rows.row_of(0, None, 8), 0);
        assert_eq!(
            rows.row_of(6, None, 8),
            1,
            "a wrap point opens the next row"
        );
        assert_eq!(rows.row_of(22, None, 8), 3);
        let window = rows.window(&document, 0, 1, 8, 4).unwrap();
        assert_eq!(window.text, "beta ");
        // Goal column 2 of row 1 is the 't' of "beta".
        assert_eq!(
            char_at_cell(&window, window.cell_start + 2, 4, false, false),
            8
        );
        // Past the row end, a non-final row keeps the caret on the row.
        assert_eq!(
            char_at_cell(&window, window.cell_start + 40, 4, false, false),
            10
        );
        let last = rows.window(&document, 0, 3, 8, 4).unwrap();
        assert_eq!(
            char_at_cell(&last, last.cell_start + 40, 4, false, true),
            22
        );
    }

    #[test]
    fn long_lines_wrap_by_cells_through_the_index() {
        let line = "abcdefgh".repeat(EXACT_LIMIT / 8 + 10);
        let document = Document::from_text(&format!("{line}\nend"));
        let rows = line_rows(&document, 0, 100, 4);
        assert!(matches!(rows, LineRows::Cells { pending: false, .. }));
        assert_eq!(rows.len(), line.len().div_ceil(100));
        let window = rows.window(&document, 0, 3, 100, 4).unwrap();
        assert_eq!(window.char_start, 300);
        assert_eq!(window.text, &line[300..400]);
    }

    #[test]
    fn steps_cross_lines_and_stop_at_the_ends() {
        let document = Document::from_text("aaaa bbbb\ncc\ndddd eeee ffff");
        let mut cache = WrapCache::default();
        assert_eq!(cache.step(&document, (0, 0), 1, 5, 4), (0, 1));
        assert_eq!(cache.step(&document, (0, 1), 1, 5, 4), (1, 0));
        assert_eq!(cache.step(&document, (1, 0), -1, 5, 4), (0, 1));
        assert_eq!(cache.step(&document, (0, 0), -3, 5, 4), (0, 0));
        assert_eq!(cache.step(&document, (0, 0), 100, 5, 4), (2, 2));
        assert!(cache.visible(&document, (0, 1), (2, 0), 3, 5, 4));
        assert!(!cache.visible(&document, (0, 1), (2, 1), 3, 5, 4));
    }
}
