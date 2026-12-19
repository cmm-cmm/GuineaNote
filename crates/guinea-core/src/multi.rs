//! Multiple carets and block (column) selection.
//!
//! The primary caret is the document's selection; further carets live in
//! `ViewState::extra`, sorted and non-overlapping. An edit at every caret is
//! one contiguous replacement of the span they cover, so it is one Undo step
//! with incremental layout, bookmarks and change history, and keystrokes in a
//! row group into one step as single-caret typing does.
use crate::document::MultiGroup;
use crate::{
    Document, EditError, Movement, Selection, TextBuffer,
    coordinates::{clusters, grapheme_cells},
};
use std::{
    hash::{Hash, Hasher},
    time::{Duration, Instant},
};

/// A cheap identity of a caret set (positions only).
fn fingerprint(carets: &[Selection]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for s in carets {
        (s.anchor, s.head).hash(&mut hasher);
    }
    hasher.finish()
}

/// At most this many carets: one keystroke stays within the frame budget.
pub const MAX_CARETS: usize = 10_000;

/// How keystrokes at several carets group into Undo steps.
const GROUP_WINDOW: Duration = Duration::from_secs(1);

/// What a keystroke does at every caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiEdit<'a> {
    /// Replace each selection (or insert at each caret).
    Insert(&'a str),
    /// One text per caret, in document order (a paste of as many lines as
    /// there are carets).
    InsertEach(&'a [String]),
    Backspace,
    Delete,
}

impl MultiEdit<'_> {
    fn group(self) -> u8 {
        match self {
            Self::Insert(_) => 1,
            Self::Backspace => 2,
            Self::Delete => 3,
            Self::InsertEach(_) => 4,
        }
    }
}

/// A block selection corner: a line and a display cell on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlockPoint {
    pub line: usize,
    pub cell: usize,
}

impl Document {
    /// Whether more than one caret is active.
    pub fn has_carets(&self) -> bool {
        !self.view.extra.is_empty()
    }

    /// Every caret and selection, in document order (the primary included).
    pub fn carets(&self) -> Vec<Selection> {
        let mut all = Vec::with_capacity(self.view.extra.len() + 1);
        all.push(self.view.selection);
        all.extend_from_slice(&self.view.extra);
        all.sort_by_key(|s| (s.range().start, s.range().end));
        all
    }

    /// The carets besides the primary one.
    pub fn extra_carets(&self) -> &[Selection] {
        &self.view.extra
    }

    /// Back to the primary caret only.
    pub fn clear_carets(&mut self) {
        self.view.extra.clear();
        *self.multi_group() = None;
    }

    /// Replaces the carets. Indices are clamped and moved to grapheme
    /// boundaries, overlapping selections merge, and the selection at
    /// `primary` (by its position before sorting) stays the primary one.
    pub fn set_carets(&mut self, selections: Vec<Selection>, primary: usize) {
        let len = self.buffer().len_chars();
        let snap = |idx: usize| {
            let idx = idx.min(len);
            if self.is_grapheme_boundary(idx) {
                idx
            } else {
                self.snap_forward(idx)
            }
        };
        let mut all: Vec<(Selection, bool)> = selections
            .into_iter()
            .take(MAX_CARETS)
            .enumerate()
            .map(|(index, s)| {
                (
                    Selection {
                        anchor: snap(s.anchor),
                        head: snap(s.head),
                    },
                    index == primary,
                )
            })
            .collect();
        if all.is_empty() {
            return;
        }
        all.sort_by_key(|(s, _)| (s.range().start, s.range().end));
        let mut merged: Vec<(Selection, bool)> = Vec::with_capacity(all.len());
        for (selection, is_primary) in all {
            if let Some((last, last_primary)) = merged.last_mut() {
                let (a, b) = (last.range(), selection.range());
                // Overlapping selections, or two carets on the same spot.
                if b.start < a.end || (b.start == a.start && b.is_empty()) || a == b {
                    let start = a.start.min(b.start);
                    let end = a.end.max(b.end);
                    let forward = last.head >= last.anchor;
                    *last = if forward {
                        Selection {
                            anchor: start,
                            head: end,
                        }
                    } else {
                        Selection {
                            anchor: end,
                            head: start,
                        }
                    };
                    *last_primary |= is_primary;
                    continue;
                }
            }
            merged.push((selection, is_primary));
        }
        let primary = merged
            .iter()
            .position(|(_, p)| *p)
            .unwrap_or(merged.len() - 1);
        let (main, _) = merged.remove(primary);
        let _ = self.select(main.anchor, main.head);
        self.view.extra = merged.into_iter().map(|(s, _)| s).collect();
    }

    /// Adds a caret at `idx` (or removes the caret already there, unless it
    /// is the only one).
    pub fn toggle_caret(&mut self, idx: usize) {
        let idx = self.snap_forward(idx.min(self.buffer().len_chars()));
        let mut all = self.carets();
        let primary = self.view.selection;
        if let Some(found) = all
            .iter()
            .position(|s| s.is_empty() && s.head == idx)
            .filter(|_| all.len() > 1)
        {
            all.remove(found);
            let keep = all.iter().position(|s| *s == primary).unwrap_or(0);
            self.set_carets(all, keep);
            return;
        }
        all.push(Selection {
            anchor: idx,
            head: idx,
        });
        let last = all.len() - 1;
        self.set_carets(all, last);
    }

    /// Adds a caret on the line above (or below) the first (or last) caret,
    /// at the same grapheme column. False at the first (last) line.
    pub fn add_caret_vertical(&mut self, down: bool) -> bool {
        let all = self.carets();
        let edge = if down {
            *all.last().expect("one caret")
        } else {
            all[0]
        };
        let line = self.buffer().char_to_line(edge.head).expect("valid caret");
        let target = if down {
            if line + 1 >= self.buffer().len_lines() {
                return false;
            }
            line + 1
        } else {
            let Some(line) = line.checked_sub(1) else {
                return false;
            };
            line
        };
        let start = self.buffer().line_to_char(line).expect("valid line");
        let column = self
            .buffer()
            .slice(start..edge.head)
            .map(|text| clusters(&text).count())
            .unwrap_or(0);
        let Ok(at) = self.grapheme_column_to_char(target, column) else {
            return false;
        };
        let mut next = all;
        next.push(Selection {
            anchor: at,
            head: at,
        });
        let last = next.len() - 1;
        self.set_carets(next, last);
        true
    }

    /// Moves every caret (extending each selection with `extend`).
    pub fn move_carets(&mut self, movement: Movement, extend: bool) {
        let primary = self.view.selection;
        let all = self.carets();
        let index = all.iter().position(|s| *s == primary).unwrap_or(0);
        let mut moved = Vec::with_capacity(all.len());
        for selection in all {
            self.view.selection = selection;
            self.view.extra.clear();
            self.move_cursor(movement, extend);
            moved.push(self.view.selection);
        }
        self.set_carets(moved, index);
    }

    /// The selected texts joined by the document's newline (Copy).
    pub fn carets_text(&self) -> String {
        let newline = self.line_ending().newline();
        self.carets()
            .iter()
            .filter_map(|s| self.buffer().slice(s.range()).ok())
            .collect::<Vec<_>>()
            .join(newline)
    }

    /// Applies one keystroke at every caret as a single replacement of the
    /// span they cover. Returns whether the text changed. Keystrokes of the
    /// same kind within a second of each other form one Undo step.
    pub fn edit_carets(&mut self, edit: MultiEdit<'_>) -> Result<bool, EditError> {
        if self.readonly {
            return Err(EditError::ReadOnly);
        }
        let primary = self.view.selection;
        let all = self.carets();
        let primary_index = all.iter().position(|s| *s == primary).unwrap_or(0);
        let len = self.buffer().len_chars();
        // The range each caret replaces and its new text.
        let mut ranges = Vec::with_capacity(all.len());
        for (index, selection) in all.iter().enumerate() {
            let range = if !selection.is_empty() {
                selection.range()
            } else {
                match edit {
                    MultiEdit::Backspace if selection.head > 0 => {
                        self.previous(selection.head)..selection.head
                    }
                    MultiEdit::Delete if selection.head < len => {
                        selection.head..self.next(selection.head)
                    }
                    _ => selection.head..selection.head,
                }
            };
            let text: &str = match edit {
                MultiEdit::Insert(text) => text,
                MultiEdit::InsertEach(texts) => texts.get(index).map_or("", String::as_str),
                MultiEdit::Backspace | MultiEdit::Delete => "",
            };
            ranges.push((range, text));
        }
        // Backspace at neighbouring carets can reach the same character.
        for index in 1..ranges.len() {
            let end = ranges[index - 1].0.end;
            if ranges[index].0.start < end {
                ranges[index].0.start = end.min(ranges[index].0.end);
            }
        }
        let span = ranges[0].0.start..ranges[ranges.len() - 1].0.end;
        let original = self.buffer().slice(span.clone())?;
        let mut output = String::with_capacity(
            original.len() + ranges.iter().map(|(_, t)| t.len()).sum::<usize>(),
        );
        let mut chars = original.char_indices().peekable();
        let byte_at = |chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
                       position: &mut usize,
                       target: usize| {
            while *position < target {
                chars.next();
                *position += 1;
            }
            chars.peek().map_or(original.len(), |(at, _)| *at)
        };
        let mut position = span.start;
        let mut copied = 0;
        let mut carets = Vec::with_capacity(ranges.len());
        let mut shift: isize = 0;
        for (range, text) in &ranges {
            let start = byte_at(&mut chars, &mut position, range.start);
            output.push_str(&original[copied..start]);
            output.push_str(text);
            copied = byte_at(&mut chars, &mut position, range.end);
            let inserted = text.chars().count();
            let at = (range.start as isize + shift) as usize + inserted;
            carets.push(Selection {
                anchor: at,
                head: at,
            });
            shift += inserted as isize - range.len() as isize;
        }
        output.push_str(&original[copied..]);
        if output == original {
            // Nothing to delete (Backspace at the start, say): carets stay.
            for (caret, (range, _)) in carets.iter_mut().zip(&ranges) {
                *caret = Selection {
                    anchor: range.start,
                    head: range.start,
                };
            }
            self.set_carets(carets, primary_index);
            return Ok(false);
        }
        let group = *self.multi_group();
        let (revision, signature) = (self.revision(), fingerprint(&all));
        self.replace_range(span, &output)?;
        let now = Instant::now();
        if group.is_some_and(|g| {
            g.kind == edit.group()
                && now.duration_since(g.at) < GROUP_WINDOW
                && g.revision == revision
                && g.carets == signature
        }) {
            self.merge_last_steps();
        }
        self.set_carets(carets, primary_index);
        *self.multi_group() = Some(MultiGroup {
            kind: edit.group(),
            at: now,
            revision: self.revision(),
            carets: fingerprint(&self.carets()),
        });
        Ok(true)
    }

    /// Selects the next occurrence of the primary selection (or of the
    /// word at the caret first) as another selection. False when there is
    /// no further occurrence.
    pub fn add_next_occurrence(&mut self) -> bool {
        let primary = self.view.selection;
        if primary.is_empty() && !self.has_carets() {
            return self.select_word_at(primary.head).is_ok() && !self.selection().is_empty();
        }
        let Ok(needle) = self.buffer().slice(primary.range()) else {
            return false;
        };
        if needle.is_empty() {
            return false;
        }
        let all = self.carets();
        let text = self.text();
        let after = all.last().map_or(0, |s| s.range().end);
        let to_char = |byte: usize| text[..byte].chars().count();
        let start_byte = text
            .char_indices()
            .nth(after)
            .map_or(text.len(), |(at, _)| at);
        let found = text[start_byte..]
            .find(&needle)
            .map(|at| start_byte + at)
            .or_else(|| text.find(&needle));
        let Some(byte) = found else {
            return false;
        };
        let start = to_char(byte);
        let end = start + needle.chars().count();
        if all.iter().any(|s| s.range() == (start..end))
            || !self.is_grapheme_boundary(start)
            || !self.is_grapheme_boundary(end)
        {
            return false;
        }
        let mut next = all;
        next.push(Selection {
            anchor: start,
            head: end,
        });
        let last = next.len() - 1;
        self.set_carets(next, last);
        true
    }

    /// Selects every occurrence of the primary selection (or of the word at
    /// the caret). Returns how many are selected.
    pub fn select_all_occurrences(&mut self) -> usize {
        let mut primary = self.view.selection;
        if primary.is_empty() {
            if self.select_word_at(primary.head).is_err() || self.selection().is_empty() {
                return 0;
            }
            primary = self.view.selection;
        }
        let Ok(needle) = self.buffer().slice(primary.range()) else {
            return 0;
        };
        let text = self.text();
        let mut found = Vec::new();
        let mut chars = 0;
        let mut last_byte = 0;
        for (byte, _) in text.match_indices(needle.as_str()) {
            chars += text[last_byte..byte].chars().count();
            last_byte = byte;
            let end = chars + needle.chars().count();
            if self.is_grapheme_boundary(chars) && self.is_grapheme_boundary(end) {
                found.push(Selection {
                    anchor: chars,
                    head: end,
                });
            }
            if found.len() == MAX_CARETS {
                break;
            }
        }
        let index = found
            .iter()
            .position(|s| s.range() == primary.range())
            .unwrap_or(0);
        let count = found.len();
        if count > 0 {
            self.set_carets(found, index);
        }
        count
    }

    /// The cell span of each grapheme on `line` (without its line break):
    /// (char start, char end, first cell, cell after it).
    fn line_cells(&self, line: usize, tab_width: usize) -> Vec<(usize, usize, usize, usize)> {
        let Ok(bounds) = self.line_bounds(line) else {
            return Vec::new();
        };
        let Ok(text) = self.buffer().slice(bounds.clone()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let (mut at, mut cell) = (bounds.start, 0);
        for (_, g) in clusters(&text) {
            let count = g.chars().count();
            let cells = grapheme_cells(g, cell, tab_width);
            out.push((at, at + count, cell, cell + cells));
            at += count;
            cell += cells;
        }
        out
    }

    /// The display cell where `idx` sits on its line.
    pub fn cell_of(&self, idx: usize, tab_width: usize) -> BlockPoint {
        let line = self.buffer().char_to_line(idx).unwrap_or(0);
        let cell = self
            .line_cells(line, tab_width)
            .iter()
            .find(|(start, _, _, _)| *start >= idx)
            .map(|(_, _, cell, _)| *cell)
            .unwrap_or_else(|| {
                self.line_cells(line, tab_width)
                    .last()
                    .map_or(0, |(_, _, _, end)| *end)
            });
        BlockPoint { line, cell }
    }

    /// Block (column) selection between two corners in display cells: one
    /// selection per line, covering the graphemes whose cells overlap the
    /// rectangle (a wide character cut by an edge is taken whole). Lines
    /// shorter than the rectangle get a caret at their end. The head
    /// corner's line holds the primary caret. Refused past [`MAX_CARETS`]
    /// lines.
    pub fn select_block(&mut self, anchor: BlockPoint, head: BlockPoint, tab_width: usize) -> bool {
        let last = self.buffer().len_lines().saturating_sub(1);
        let (top, bottom) = (
            anchor.line.min(head.line).min(last),
            anchor.line.max(head.line).min(last),
        );
        if bottom - top + 1 > MAX_CARETS {
            return false;
        }
        let (left, right) = (anchor.cell.min(head.cell), anchor.cell.max(head.cell));
        let forward = head.cell >= anchor.cell;
        let mut selections = Vec::with_capacity(bottom - top + 1);
        let mut primary = 0;
        for line in top..=bottom {
            let cells = self.line_cells(line, tab_width);
            let line_end = self.line_bounds(line).map_or(0, |b| b.end);
            let start = cells
                .iter()
                .find(|(_, _, _, end)| *end > left)
                .map_or(line_end, |(start, _, _, _)| *start);
            let end = if right == left {
                start
            } else {
                cells
                    .iter()
                    .rev()
                    .find(|(_, _, cell, _)| *cell < right)
                    .map_or(start, |(_, end, _, _)| *end)
                    .max(start)
            };
            if line == head.line.min(last) {
                primary = selections.len();
            }
            selections.push(if forward {
                Selection {
                    anchor: start,
                    head: end,
                }
            } else {
                Selection {
                    anchor: end,
                    head: start,
                }
            });
        }
        self.set_carets(selections, primary);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carets(d: &Document) -> Vec<(usize, usize)> {
        d.carets().iter().map(|s| (s.anchor, s.head)).collect()
    }

    #[test]
    fn typing_at_several_carets_is_one_undo_step() {
        let mut d = Document::from_text("ab\ncd\nef\n");
        d.select(0, 0).unwrap();
        assert!(d.add_caret_vertical(true));
        assert!(d.add_caret_vertical(true));
        assert_eq!(carets(&d), vec![(0, 0), (3, 3), (6, 6)]);
        for ch in ["x", "y"] {
            d.edit_carets(MultiEdit::Insert(ch)).unwrap();
        }
        assert_eq!(d.text(), "xyab\nxycd\nxyef\n");
        assert_eq!(carets(&d), vec![(2, 2), (7, 7), (12, 12)]);
        d.edit_carets(MultiEdit::Backspace).unwrap();
        assert_eq!(d.text(), "xab\nxcd\nxef\n");
        d.undo().unwrap();
        assert_eq!(d.text(), "xyab\nxycd\nxyef\n", "Backspace is its own step");
        d.undo().unwrap();
        assert_eq!(d.text(), "ab\ncd\nef\n", "both letters are one step");
        assert!(!d.has_carets(), "Undo returns to one caret");
        d.redo().unwrap();
        assert_eq!(d.text(), "xyab\nxycd\nxyef\n");
    }

    #[test]
    fn deletes_respect_graphemes_and_neighbouring_carets() {
        let mut d = Document::from_text("e\u{301}x👩‍💻\nab");
        // Carets after the NFD é and after the emoji.
        d.set_carets(
            vec![
                Selection { anchor: 2, head: 2 },
                Selection { anchor: 6, head: 6 },
            ],
            0,
        );
        d.edit_carets(MultiEdit::Backspace).unwrap();
        assert_eq!(d.text(), "x\nab");
        // Two carets next to each other never delete one character twice.
        let mut d = Document::from_text("abc");
        d.set_carets(
            vec![
                Selection { anchor: 1, head: 1 },
                Selection { anchor: 2, head: 2 },
            ],
            0,
        );
        d.edit_carets(MultiEdit::Backspace).unwrap();
        assert_eq!(d.text(), "c");
        // Delete at the end does nothing and keeps the carets.
        let mut d = Document::from_text("ab");
        d.set_carets(
            vec![
                Selection { anchor: 2, head: 2 },
                Selection { anchor: 0, head: 0 },
            ],
            0,
        );
        d.edit_carets(MultiEdit::Delete).unwrap();
        assert_eq!(d.text(), "b");
    }

    #[test]
    fn block_selection_uses_display_cells_and_takes_wide_characters_whole() {
        // Column 2..4 in cells: "cd" on the first line, the wide 中 (cells
        // 2–3) whole on the second, a caret at the end of the short third.
        let mut d = Document::from_text("abcdef\nab中ef\na\n");
        assert!(d.select_block(
            BlockPoint { line: 0, cell: 2 },
            BlockPoint { line: 2, cell: 4 },
            4
        ));
        assert_eq!(carets(&d), vec![(2, 4), (9, 10), (14, 14)]);
        assert_eq!(d.carets_text(), "cd\n中\n");
        d.edit_carets(MultiEdit::Insert("|")).unwrap();
        assert_eq!(d.text(), "ab|ef\nab|ef\na|\n");
        // Zero width: a caret on every line at that cell, tabs expanded.
        let mut d = Document::from_text("\tx\n12345x\n");
        assert!(d.select_block(
            BlockPoint { line: 0, cell: 4 },
            BlockPoint { line: 1, cell: 4 },
            4
        ));
        d.edit_carets(MultiEdit::Insert(">")).unwrap();
        assert_eq!(d.text(), "\t>x\n1234>5x\n");
    }

    #[test]
    fn occurrences_moves_paste_and_merging() {
        let mut d = Document::from_text("cat dog cat bird cat");
        d.select(0, 0).unwrap();
        assert!(d.add_next_occurrence(), "first selects the word");
        assert_eq!(carets(&d), vec![(0, 3)]);
        assert!(d.add_next_occurrence());
        assert_eq!(carets(&d), vec![(0, 3), (8, 11)]);
        assert_eq!(d.select_all_occurrences(), 3);
        d.edit_carets(MultiEdit::InsertEach(&["a".into(), "b".into(), "c".into()]))
            .unwrap();
        assert_eq!(d.text(), "a dog b bird c");
        // Moving carets that meet merges them.
        d.set_carets(
            vec![
                Selection { anchor: 1, head: 1 },
                Selection { anchor: 2, head: 2 },
            ],
            0,
        );
        d.move_carets(Movement::Home, false);
        assert_eq!(carets(&d), vec![(0, 0)]);
        assert!(!d.has_carets());
        // Toggling a caret off keeps the others.
        d.toggle_caret(5);
        d.toggle_caret(9);
        assert_eq!(carets(&d).len(), 3);
        d.toggle_caret(5);
        assert_eq!(carets(&d), vec![(0, 0), (9, 9)]);
    }

    #[test]
    fn random_multi_edits_keep_text_and_carets_valid() {
        use crate::TextBuffer;
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let alphabet = ["a", "é", "e\u{301}", "👩‍💻", "\n", "\r\n", "中", "\t"];
        for _ in 0..200 {
            let mut d = Document::from_text("start\nmiddle e\u{301}\n中文 end\n");
            for _ in 0..30 {
                let len = d.buffer().len_chars();
                let carets = (0..1 + next(4))
                    .map(|_| {
                        let a = next(len + 1);
                        let b = if next(2) == 0 { a } else { next(len + 1) };
                        Selection { anchor: a, head: b }
                    })
                    .collect::<Vec<_>>();
                d.set_carets(carets, 0);
                let edit = match next(4) {
                    0 => MultiEdit::Backspace,
                    1 => MultiEdit::Delete,
                    _ => MultiEdit::Insert(alphabet[next(alphabet.len())]),
                };
                let before = d.text();
                d.edit_carets(edit).unwrap();
                for s in d.carets() {
                    assert!(s.head <= d.buffer().len_chars());
                    assert!(d.is_grapheme_boundary(s.head) && d.is_grapheme_boundary(s.anchor));
                }
                if d.text() != before {
                    d.undo().unwrap();
                    assert_eq!(d.text(), before);
                    d.redo().unwrap();
                }
            }
        }
    }
}
