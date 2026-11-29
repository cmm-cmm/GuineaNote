//! Page map: a miniature of the whole document beside the text, like the
//! Notepad++ Document Map. Each map cell stacks two sampled lines as half
//! blocks (▀ ▄ █), which every common terminal font draws, including
//! conhost's Consolas and the Linux console; each map column stands for
//! [`CELLS_PER_COLUMN`] text cells. The visible part of the document is
//! highlighted, and a click or drag on the map scrolls there.
//!
//! Work is bounded by the map size, not the document: one line is sampled
//! per half row, only its first `width × CELLS_PER_COLUMN` cells are read,
//! and the result is cached until the document or the map size changes.
use guinea_core::{Document, TextBuffer, coordinates::grapheme_cells};
use unicode_segmentation::UnicodeSegmentation;

/// Text cells one map column summarizes.
pub(crate) const CELLS_PER_COLUMN: usize = 6;
/// Map width beside the text, and the narrowest editor that shows it.
pub(crate) const WIDTH: u16 = 14;
pub(crate) const MIN_EDITOR_WIDTH: u16 = 50;

pub(crate) struct PageMap {
    key: (u64, u64, u16, u16, usize),
    /// Display text of every map row.
    pub rows: Vec<String>,
    /// Document lines represented by each half row (one sampled).
    pub lines_per_slot: usize,
}

/// Which of the map's `width` columns line `line` has ink (non-whitespace) in.
fn ink(document: &Document, line: usize, width: usize, tab: usize) -> Vec<bool> {
    let mut columns = vec![false; width];
    let cells = width * CELLS_PER_COLUMN;
    let Ok(window) = document.line_window(line, 0, cells, tab) else {
        return columns;
    };
    let mut cell = window.cell_start;
    for g in window.text.graphemes(true) {
        let count = grapheme_cells(g, cell, tab);
        if !g.chars().all(char::is_whitespace) {
            for c in cell..(cell + count).min(cells) {
                columns[c / CELLS_PER_COLUMN] = true;
            }
        }
        cell += count;
        if cell >= cells {
            break;
        }
    }
    columns
}

impl PageMap {
    /// The map for `document` at `width` × `height` cells, reusing `cached`
    /// when nothing it depends on changed.
    pub(crate) fn get(
        cached: Option<Self>,
        document: &Document,
        width: u16,
        height: u16,
        tab: usize,
    ) -> Self {
        let key = (document.id, document.revision(), width, height, tab);
        if let Some(map) = cached.filter(|m| m.key == key) {
            return map;
        }
        let lines = document.buffer().len_lines().max(1);
        let slots = height as usize * 2;
        let lines_per_slot = lines.div_ceil(slots.max(1)).max(1);
        let sample = |slot: usize| {
            let line = slot * lines_per_slot;
            (line < lines).then(|| ink(document, line, width as usize, tab))
        };
        let rows = (0..height as usize)
            .map(|row| {
                let (upper, lower) = (sample(row * 2), sample(row * 2 + 1));
                (0..width as usize)
                    .map(|c| {
                        let top = upper.as_ref().is_some_and(|i| i[c]);
                        let bottom = lower.as_ref().is_some_and(|i| i[c]);
                        match (top, bottom) {
                            (true, true) => '█',
                            (true, false) => '▀',
                            (false, true) => '▄',
                            (false, false) => ' ',
                        }
                    })
                    .collect()
            })
            .collect();
        Self {
            key,
            rows,
            lines_per_slot,
        }
    }

    /// Map row showing document line `line`.
    pub(crate) fn row_of(&self, line: usize) -> usize {
        line / self.lines_per_slot / 2
    }

    /// The document line a click on map row `row` points at (its middle).
    pub(crate) fn line_at(&self, row: usize) -> usize {
        row * 2 * self.lines_per_slot + self.lines_per_slot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_blocks_summarize_two_lines_per_row() {
        let document = Document::from_text("abcdef\n      ghijkl\n\nxy");
        let map = PageMap::get(None, &document, 4, 3, 4);
        assert_eq!(map.lines_per_slot, 1);
        // Row 0: line 0 ink in column 0 (upper), line 1 ink in column 1 (lower).
        assert_eq!(map.rows[0], "▀▄  ");
        // Row 1: empty line 2 above "xy".
        assert_eq!(map.rows[1], "▄   ");
        assert_eq!(map.rows[2], "    ", "past the document end");
        assert_eq!(map.row_of(3), 1);
    }

    #[test]
    fn long_documents_are_sampled_and_cached_by_revision() {
        let text = (0..10_000)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut document = Document::from_text(&text);
        let map = PageMap::get(None, &document, 14, 20, 4);
        assert_eq!(map.rows.len(), 20);
        assert_eq!(map.lines_per_slot, 250);
        assert_eq!(map.row_of(9_999), 19);
        assert_eq!(map.line_at(0), 250);
        assert!(map.rows.iter().all(|r| r.chars().count() == 14));
        let same = PageMap::get(Some(map), &document, 14, 20, 4);
        assert_eq!(same.rows.len(), 20);
        document.select(0, 0).unwrap();
        document.insert("x").unwrap();
        let rebuilt = PageMap::get(Some(same), &document, 14, 20, 4);
        assert_eq!(rebuilt.key.1, document.revision());
    }
}
