//! Editing commands built on `Document` primitives: word motion, block
//! indentation, line duplication/movement and whole-line clipboard ranges.
//! Every command is one Undo step, keeps grapheme boundaries and only touches
//! the bytes it is asked to change (newline sequences are preserved).
use crate::{Document, EditError, LineEnding, TextBuffer, coordinates::grapheme_cells, graphemes};
use std::{borrow::Cow, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

/// Word motion inspects at most this many scalars around the caret, so a
/// multi-MiB line never turns Ctrl+Left/Right into a full-line scan.
const WORD_WINDOW: usize = 4096;

fn blank(segment: &str) -> bool {
    segment.chars().all(char::is_whitespace)
}

impl Document {
    fn line_of(&self, idx: usize) -> usize {
        self.buffer().char_to_line(idx).expect("valid index")
    }

    fn boundary_at_or_before(&self, idx: usize) -> usize {
        if self.is_grapheme_boundary(idx) {
            idx
        } else {
            graphemes::previous(self.buffer(), idx).unwrap_or(idx)
        }
    }

    fn boundary_at_or_after(&self, idx: usize) -> usize {
        if self.is_grapheme_boundary(idx) {
            idx
        } else {
            graphemes::next(self.buffer(), idx).unwrap_or(idx)
        }
    }

    /// End of the next word to the right (skipping whitespace first), or the
    /// start of the next line when the caret is at a line end.
    pub(crate) fn word_right(&self, idx: usize) -> usize {
        let line = self.line_of(idx);
        let bounds = self.line_bounds(line).expect("valid line");
        if idx >= bounds.end {
            return if line + 1 < self.buffer().len_lines() {
                self.buffer().line_to_char(line + 1).expect("valid line")
            } else {
                idx
            };
        }
        let end = bounds.end.min(idx.saturating_add(WORD_WINDOW));
        let text = self.buffer().slice(idx..end).expect("valid range");
        // Skip whitespace, then take one word (or punctuation) segment.
        let mut chars = 0;
        for segment in text.split_word_bounds() {
            chars += segment.chars().count();
            if !blank(segment) {
                break;
            }
        }
        self.boundary_at_or_after((idx + chars).min(bounds.end))
    }

    /// Start of the previous word to the left (skipping whitespace first), or
    /// the end of the previous line when the caret is at a line start.
    pub(crate) fn word_left(&self, idx: usize) -> usize {
        let line = self.line_of(idx);
        let bounds = self.line_bounds(line).expect("valid line");
        if idx <= bounds.start {
            return if line > 0 {
                self.line_bounds(line - 1).expect("valid line").end
            } else {
                idx
            };
        }
        let start = bounds.start.max(idx.saturating_sub(WORD_WINDOW));
        let text = self.buffer().slice(start..idx).expect("valid range");
        let mut chars = 0;
        for segment in text.split_word_bounds().rev() {
            chars += segment.chars().count();
            if !blank(segment) {
                break;
            }
        }
        self.boundary_at_or_before(idx - chars.min(idx - bounds.start))
    }

    /// Where Home goes from `idx` on `line`: the first character after the
    /// indentation (spaces and tabs), or the line start when the caret is
    /// already there or the indentation is longer than the word window.
    pub(crate) fn smart_home(&self, line: usize, idx: usize) -> usize {
        let bounds = self.line_bounds(line).expect("valid line");
        let end = bounds.end.min(bounds.start.saturating_add(WORD_WINDOW));
        let text = self.buffer().slice(bounds.start..end).expect("valid range");
        let indent = text
            .chars()
            .take_while(|&ch| ch == ' ' || ch == '\t')
            .count();
        let first = bounds.start + indent;
        if indent == 0 || idx == first || (indent == end - bounds.start && end < bounds.end) {
            bounds.start
        } else {
            first
        }
    }

    /// Selects the word, run of spaces or punctuation (UAX #29 segment) at
    /// `idx`, as a double-click does; at a line end, the segment before it.
    pub fn select_word_at(&mut self, idx: usize) -> Result<(), EditError> {
        let idx = idx.min(self.buffer().len_chars());
        let bounds = self.line_bounds(self.line_of(idx))?;
        if bounds.is_empty() {
            return self.select(bounds.start, bounds.start);
        }
        let idx = idx.clamp(bounds.start, bounds.end);
        let start = bounds.start.max(idx.saturating_sub(WORD_WINDOW));
        let end = bounds.end.min(idx.saturating_add(WORD_WINDOW));
        let text = self.buffer().slice(start..end)?;
        let offset = (idx - start).min((end - start).saturating_sub(1));
        let mut at = 0;
        for segment in text.split_word_bounds() {
            let next = at + segment.chars().count();
            if offset < next {
                let from = self.boundary_at_or_before(start + at);
                let to = self.boundary_at_or_after(start + next);
                return self.select(from, to);
            }
            at = next;
        }
        self.select(idx, idx)
    }

    /// Selects the whole line at `idx` with its line break, as a triple-click
    /// does, so copying or deleting it takes the line.
    pub fn select_line_at(&mut self, idx: usize) -> Result<(), EditError> {
        let line = self.line_of(idx.min(self.buffer().len_chars()));
        let start = self.buffer().line_to_char(line)?;
        let end = if line + 1 < self.buffer().len_lines() {
            self.buffer().line_to_char(line + 1)?
        } else {
            self.buffer().len_chars()
        };
        self.select(start, end)
    }

    /// Delete from the previous word start to the caret (or the selection).
    pub fn delete_word_left(&mut self) -> Result<(), EditError> {
        let range = if self.selection().is_empty() {
            self.word_left(self.cursor())..self.cursor()
        } else {
            self.selection().range()
        };
        self.replace_range(range, "")
    }

    /// Delete from the caret to the next word end (or the selection).
    pub fn delete_word_right(&mut self) -> Result<(), EditError> {
        let range = if self.selection().is_empty() {
            self.cursor()..self.word_right(self.cursor())
        } else {
            self.selection().range()
        };
        self.replace_range(range, "")
    }

    /// The line including its newline sequence, used by cut/copy when nothing
    /// is selected. The last line has no newline to include.
    pub fn line_range_with_newline(&self, line: usize) -> Range<usize> {
        let start = self.buffer().line_to_char(line).expect("valid line");
        let end = if line + 1 < self.buffer().len_lines() {
            self.buffer().line_to_char(line + 1).expect("valid line")
        } else {
            self.buffer().len_chars()
        };
        start..end
    }

    /// Text copied for the caret line when nothing is selected. A last line
    /// without a newline gains the document's newline so pasting stays a line.
    pub fn current_line_text(&self) -> String {
        let line = self.line_of(self.cursor());
        let range = self.line_range_with_newline(line);
        let mut text = self.buffer().slice(range).expect("valid line");
        if !text.ends_with('\n') && !text.ends_with('\r') {
            text.push_str(self.line_ending().newline());
        }
        text
    }

    /// Remove the caret line including its newline (Notepad++/VS Code cut
    /// without a selection). The last line also removes the preceding newline.
    pub fn cut_line(&mut self) -> Result<String, EditError> {
        let text = self.current_line_text();
        let line = self.line_of(self.cursor());
        let mut range = self.line_range_with_newline(line);
        if line + 1 >= self.buffer().len_lines() && line > 0 {
            range.start = self.line_bounds(line - 1)?.end;
        }
        self.replace_range(range, "")?;
        Ok(text)
    }

    /// Indentation unit used by Tab: `tab` spaces when space-indented lines
    /// outnumber tab-indented lines in the first 2,000 lines, otherwise `\t`.
    pub fn indent_unit(&self, tab: usize) -> String {
        let (mut tabs, mut spaces) = (0usize, 0usize);
        for line in 0..self.buffer().len_lines().min(2000) {
            let Ok(start) = self.buffer().line_to_char(line) else {
                break;
            };
            let end = (start + 1).min(self.buffer().len_chars());
            match self.buffer().slice(start..end).ok().as_deref() {
                Some("\t") => tabs += 1,
                Some(" ") => spaces += 1,
                _ => {}
            }
        }
        if spaces > tabs {
            " ".repeat(tab.clamp(1, 16))
        } else {
            "\t".into()
        }
    }

    /// Whether any of the first 2,000 lines starts with a tab.
    pub fn indents_with_tabs(&self) -> bool {
        (0..self.buffer().len_lines().min(2000)).any(|line| {
            self.buffer().line_to_char(line).is_ok_and(|start| {
                let end = (start + 1).min(self.buffer().len_chars());
                self.buffer().slice(start..end).ok().as_deref() == Some("\t")
            })
        })
    }

    /// Leading whitespace of the caret line, limited to text before the caret.
    pub fn caret_indentation(&self) -> String {
        let line = self.line_of(self.cursor());
        let start = self.buffer().line_to_char(line).expect("valid line");
        let end = self.cursor().min(start + 1024);
        self.buffer()
            .slice(start..end)
            .expect("valid range")
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    }

    /// Lines touched by the selection; a selection ending at column 0 of a
    /// later line does not include that line.
    pub fn selected_lines(&self) -> Range<usize> {
        let range = self.selection().range();
        let first = self.line_of(range.start);
        let mut last = self.line_of(range.end);
        if last > first && self.buffer().line_to_char(last).ok() == Some(range.end) {
            last -= 1;
        }
        first..last + 1
    }

    /// Whether Tab should indent lines instead of replacing the selection.
    pub fn selection_spans_lines(&self) -> bool {
        let range = self.selection().range();
        !range.is_empty() && self.line_of(range.start) != self.line_of(range.end)
    }

    /// Indent (or with `outdent`, remove one level from) every selected line
    /// as one Undo step. Empty lines are not indented. The selection is
    /// extended to whole lines so repeated Tab/Shift+Tab keeps working.
    pub fn indent_lines(&mut self, unit: &str, tab: usize, outdent: bool) -> Result<(), EditError> {
        let lines = self.selected_lines();
        let reversed = self.selection().head < self.selection().anchor;
        let (span, text) = self.line_block(lines.clone())?;
        let single = lines.len() == 1;
        let unit_chars = unit.chars().count() as isize;
        let mut output = String::with_capacity(text.len() + unit.len() * lines.len());
        let mut delta = 0isize;
        let mut first_delta = None;
        for (line, separator) in split_lines(&text) {
            let change = if outdent {
                let head: String = line.chars().take(tab.max(1)).collect();
                let remove = if head.starts_with('\t') {
                    1
                } else {
                    head.chars().take_while(|c| *c == ' ').count()
                };
                // Spaces and tabs are one byte each.
                output.push_str(&line[remove..]);
                -(remove as isize)
            } else if !line.is_empty() || single {
                output.push_str(unit);
                output.push_str(line);
                unit_chars
            } else {
                0
            };
            output.push_str(separator);
            first_delta.get_or_insert(change);
            delta += change;
        }
        let was_empty = self.selection().is_empty();
        let caret = self.cursor();
        if output != text {
            self.replace_block(span.clone(), &output)?;
        }
        if was_empty {
            let moved = caret
                .saturating_add_signed(first_delta.unwrap_or(0))
                .max(span.start)
                .min(self.buffer().len_chars());
            let moved = self.boundary_at_or_after(moved);
            return self.select(moved, moved);
        }
        let end = span.end.saturating_add_signed(delta);
        if reversed {
            self.select(end, span.start)
        } else {
            self.select(span.start, end)
        }
    }

    /// The text of `lines` (without the last line's newline) and its scalar
    /// span, read with a few rope queries instead of one per line.
    fn line_block(&self, lines: Range<usize>) -> Result<(Range<usize>, String), EditError> {
        let start = self.buffer().line_to_char(lines.start)?;
        let end = self.line_bounds(lines.end - 1)?.end;
        Ok((start..end, self.buffer().slice(start..end)?))
    }

    /// Duplicate the selection after itself, or the caret line below it.
    /// The caret moves onto the copy so repeated presses keep duplicating.
    pub fn duplicate(&mut self) -> Result<(), EditError> {
        let selection = self.selection().range();
        if !selection.is_empty() {
            let text = self.selected_text();
            let count = text.chars().count();
            self.select(selection.end, selection.end)?;
            self.insert(&text)?;
            return self.select(selection.end, selection.end + count);
        }
        let line = self.line_of(self.cursor());
        let bounds = self.line_bounds(line)?;
        let column = self.cursor() - bounds.start;
        let text = self.buffer().slice(bounds.clone())?;
        let separator = self.line_ending().newline();
        self.select(bounds.end, bounds.end)?;
        self.insert(&format!("{separator}{text}"))?;
        let target = bounds.end + separator.chars().count() + column;
        let target = self.boundary_at_or_after(target);
        self.select(target, target)
    }

    /// Move the selected lines (or the caret line) one line up or down as one
    /// Undo step, preserving every newline sequence and the selection.
    pub fn move_lines(&mut self, down: bool) -> Result<(), EditError> {
        let lines = self.selected_lines();
        let total = self.buffer().len_lines();
        if (!down && lines.start == 0) || (down && lines.end >= total) {
            return Ok(());
        }
        let block_start = self.buffer().line_to_char(lines.start)?;
        let block_end = self.line_bounds(lines.end - 1)?.end;
        let block = self.buffer().slice(block_start..block_end)?;
        let selection = self.selection();
        let (range, replacement, shift) = if down {
            let other = self.line_bounds(lines.end)?;
            let separator = self.buffer().slice(block_end..other.start)?;
            let neighbour = self.buffer().slice(other.clone())?;
            let shift = neighbour.chars().count() + separator.chars().count();
            (
                block_start..other.end,
                format!("{neighbour}{separator}{block}"),
                shift as isize,
            )
        } else {
            let other = self.line_bounds(lines.start - 1)?;
            let separator = self.buffer().slice(other.end..block_start)?;
            let neighbour = self.buffer().slice(other.clone())?;
            let shift = neighbour.chars().count() + separator.chars().count();
            (
                other.start..block_end,
                format!("{block}{separator}{neighbour}"),
                -(shift as isize),
            )
        };
        self.replace_range(range, &replacement)?;
        self.select(
            selection.anchor.saturating_add_signed(shift),
            selection.head.saturating_add_signed(shift),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::{Document, Movement, TextBuffer};

    fn at(text: &str, cursor: usize) -> Document {
        let mut d = Document::from_text(text);
        d.select(cursor, cursor).unwrap();
        d
    }

    #[test]
    fn home_goes_to_the_indent_first_then_the_line_start() {
        let mut d = Document::from_text("    let x = 1;\n\tif y {\nnone\n   \n");
        let home = |d: &mut Document, extend| {
            d.move_cursor(Movement::SmartHome, extend);
            d.cursor()
        };
        d.select(10, 10).unwrap();
        assert_eq!(home(&mut d, false), 4, "to the code");
        assert_eq!(home(&mut d, false), 0, "then the line start");
        assert_eq!(home(&mut d, false), 4, "and back");
        d.select(20, 20).unwrap();
        assert_eq!(home(&mut d, true), 16, "tab indent");
        assert_eq!(d.selection().anchor, 20, "Shift+Home extends");
        d.select(26, 26).unwrap();
        assert_eq!(home(&mut d, false), 23, "no indent: line start");
        d.select(30, 30).unwrap();
        assert_eq!(home(&mut d, false), 31, "blank line: after its spaces");
        assert_eq!(home(&mut d, false), 28, "then its start");
        // Indentation longer than the scan window falls back to the start.
        let long = format!("{}x", " ".repeat(super::WORD_WINDOW + 5));
        let mut d = Document::from_text(&long);
        d.move_cursor(Movement::Finish, false);
        assert_eq!(home(&mut d, false), 0);
    }

    #[test]
    fn double_and_triple_click_select_a_word_and_a_line() {
        let mut d = Document::from_text("xin chào thế_giới, e\u{301}x!\r\nsecond   gap\nlast");
        let word = |d: &mut Document, at| {
            d.select_word_at(at).unwrap();
            d.selected_text()
        };
        assert_eq!(word(&mut d, 0), "xin");
        assert_eq!(word(&mut d, 5), "chào");
        assert_eq!(word(&mut d, 12), "thế_giới");
        assert_eq!(word(&mut d, 17), ",");
        assert_eq!(
            word(&mut d, 20),
            "e\u{301}x",
            "combining mark stays in the word"
        );
        assert_eq!(word(&mut d, 24), "!", "line end takes the segment before");
        assert_eq!(word(&mut d, 33), "   ", "a run of spaces");
        d.select_line_at(5).unwrap();
        assert_eq!(d.selected_text(), "xin chào thế_giới, e\u{301}x!\r\n");
        d.select_line_at(30).unwrap();
        assert_eq!(d.selected_text(), "second   gap\n");
        d.select_line_at(d.buffer().len_chars()).unwrap();
        assert_eq!(d.selected_text(), "last");
        let mut empty = Document::from_text("a\n\nb");
        empty.select_word_at(2).unwrap();
        assert!(empty.selection().is_empty());
    }

    #[test]
    fn word_motion_skips_spaces_keeps_clusters_and_crosses_lines() {
        let text = "Việt  e\u{301}nam, 👩‍💻x\r\nnext";
        let mut d = at(text, 0);
        let mut stops = vec![];
        for _ in 0..8 {
            d.move_cursor(Movement::WordRight, false);
            stops.push(d.cursor());
        }
        let chars: Vec<char> = text.chars().collect();
        for &stop in &stops {
            assert!(d.is_grapheme_boundary(stop), "{stop}");
        }
        // "Việt" ends at 4; "e\u{301}nam" ends after the accent cluster.
        assert_eq!(stops[0], 4);
        assert_eq!(
            chars[..stops[1]].iter().collect::<String>(),
            "Việt  e\u{301}nam"
        );
        assert!(stops.contains(&d.line_bounds(0).unwrap().end));
        assert!(stops.contains(&d.buffer().line_to_char(1).unwrap()));
        let end = d.cursor();
        d.move_cursor(Movement::WordLeft, false);
        assert!(d.cursor() < end && d.is_grapheme_boundary(d.cursor()));
        let mut d = at(text, d.buffer().line_to_char(1).unwrap());
        d.move_cursor(Movement::WordLeft, false);
        assert_eq!(d.cursor(), d.line_bounds(0).unwrap().end, "crosses CRLF");
    }

    #[test]
    fn word_deletes_are_single_undo_steps() {
        let mut d = at("alpha beta  gamma", 17);
        d.delete_word_left().unwrap();
        assert_eq!(d.text(), "alpha beta  ");
        d.delete_word_left().unwrap();
        assert_eq!(d.text(), "alpha ");
        d.select(0, 0).unwrap();
        d.delete_word_right().unwrap();
        assert_eq!(d.text(), " ");
        d.undo().unwrap();
        d.undo().unwrap();
        d.undo().unwrap();
        assert_eq!(d.text(), "alpha beta  gamma");
    }

    #[test]
    fn typing_coalesces_until_caret_moves_or_another_edit() {
        let mut d = Document::default();
        for c in "Xin chào\nthế giới".chars() {
            d.type_text(&c.to_string()).unwrap();
        }
        assert_eq!(d.history_status().undo, 1, "a typed burst is one step");
        d.type_backspace().unwrap();
        d.type_backspace().unwrap();
        assert_eq!(d.history_status().undo, 2, "backspaces form their own step");
        d.move_cursor(Movement::Start, false);
        d.type_text("A").unwrap();
        d.type_text("B").unwrap();
        assert_eq!(d.text(), "ABXin chào\nthế gi");
        assert_eq!(d.history_status().undo, 3);
        d.undo().unwrap();
        assert_eq!(d.text(), "Xin chào\nthế gi");
        d.undo().unwrap();
        assert_eq!(d.text(), "Xin chào\nthế giới");
        d.undo().unwrap();
        assert_eq!(d.text(), "");
        assert!(!d.is_dirty());
        d.redo().unwrap();
        assert_eq!(d.text(), "Xin chào\nthế giới");
        // Delete-forward merges too; a save boundary starts a new step.
        let mut d = at("abcdef", 0);
        d.type_delete().unwrap();
        d.type_delete().unwrap();
        d.mark_saved();
        d.type_delete().unwrap();
        assert_eq!(d.text(), "def");
        d.undo().unwrap();
        assert_eq!(d.text(), "cdef");
        assert!(!d.is_dirty(), "undo back to the saved step is clean");
        d.undo().unwrap();
        assert_eq!(d.text(), "abcdef");
    }

    #[test]
    fn whole_line_cut_and_copy_keep_newline_sequences() {
        let mut d = at("one\r\ntwo\nthree", 6);
        assert_eq!(d.current_line_text(), "two\n");
        assert_eq!(d.cut_line().unwrap(), "two\n");
        assert_eq!(d.text(), "one\r\nthree");
        let last = d.buffer().len_chars();
        d.select(last, last).unwrap();
        assert_eq!(d.cut_line().unwrap(), "three\n");
        assert_eq!(d.text(), "one");
        d.undo().unwrap();
        d.undo().unwrap();
        assert_eq!(d.text(), "one\r\ntwo\nthree");
    }

    #[test]
    fn block_indent_detects_unit_and_outdent_reverses_it() {
        let mut d = Document::from_text("fn a() {\n    b();\n\n    c();\n}\n");
        assert_eq!(d.indent_unit(4), "    ");
        d.select(0, d.buffer().len_chars() - 1).unwrap();
        assert!(d.selection_spans_lines());
        d.indent_lines("    ", 4, false).unwrap();
        assert_eq!(
            d.text(),
            "    fn a() {\n        b();\n\n        c();\n    }\n"
        );
        assert_eq!(d.history_status().undo, 1);
        d.indent_lines("    ", 4, true).unwrap();
        assert_eq!(d.text(), "fn a() {\n    b();\n\n    c();\n}\n");
        let mut tabs = at("\tx\n\ty\nz", 3);
        assert_eq!(tabs.indent_unit(4), "\t");
        tabs.indent_lines("\t", 4, true).unwrap();
        assert_eq!(tabs.text(), "\tx\ny\nz");
        assert_eq!(tabs.cursor(), 3, "caret stays in the outdented line");
    }

    #[test]
    fn duplicate_and_move_lines_preserve_newlines_and_selection() {
        let mut d = at("a\r\nbé\nc", 4);
        d.duplicate().unwrap();
        // Mixed CRLF/LF files insert LF (the document newline policy).
        assert_eq!(d.text(), "a\r\nbé\nbé\nc");
        d.undo().unwrap();
        d.select(3, 5).unwrap();
        d.duplicate().unwrap();
        assert_eq!(d.text(), "a\r\nbébé\nc");
        d.undo().unwrap();
        let mut d = at("one\r\ntwo\nthree", 6);
        d.move_lines(false).unwrap();
        assert_eq!(d.text(), "two\r\none\nthree");
        assert_eq!(d.cursor(), 1);
        d.move_lines(false).unwrap();
        assert_eq!(d.text(), "two\r\none\nthree", "first line stays");
        d.move_lines(true).unwrap();
        assert_eq!(d.text(), "one\r\ntwo\nthree");
        assert_eq!(d.cursor(), 6);
        d.move_lines(true).unwrap();
        assert_eq!(d.text(), "one\r\nthree\ntwo");
        d.move_lines(true).unwrap();
        assert_eq!(d.text(), "one\r\nthree\ntwo", "last line stays");
        for _ in 0..3 {
            d.undo().unwrap();
        }
        assert_eq!(d.text(), "one\r\ntwo\nthree");
    }
}

/// Line and text transformations (Notepad++ Edit menu). Each is one Undo step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineOperation {
    SortAscending,
    SortDescending,
    RemoveDuplicates,
    RemoveEmpty,
    TrimTrailing,
    /// Last line first (Notepad++ Reverse Line Order).
    Reverse,
    /// Every tab becomes spaces up to the next tab stop of this width;
    /// stops are counted in terminal cells, so wide characters count twice.
    TabsToSpaces(usize),
    /// The leading run of spaces and tabs becomes tabs (plus spaces for a
    /// remainder narrower than one tab stop of this width).
    LeadingSpacesToTabs(usize),
}

/// `line` with tabs expanded to spaces at stops `tab` cells apart.
fn expand_tabs(line: &str, tab: usize) -> Cow<'_, str> {
    if !line.contains('\t') {
        return Cow::Borrowed(line);
    }
    let tab = tab.max(1);
    let mut out = String::with_capacity(line.len() + 8);
    let mut cell = 0;
    for g in line.graphemes(true) {
        if g == "\t" {
            let spaces = tab - cell % tab;
            out.extend(std::iter::repeat_n(' ', spaces));
            cell += spaces;
        } else {
            out.push_str(g);
            cell += grapheme_cells(g, cell, tab);
        }
    }
    Cow::Owned(out)
}

/// `line` with its leading spaces and tabs rewritten as tabs, keeping the
/// same indentation width.
fn tabify_leading(line: &str, tab: usize) -> Cow<'_, str> {
    let tab = tab.max(1);
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut width = 0;
    for byte in line[..indent].bytes() {
        width = if byte == b'\t' {
            width + tab - width % tab
        } else {
            width + 1
        };
    }
    let mut leading = "\t".repeat(width / tab);
    leading.extend(std::iter::repeat_n(' ', width % tab));
    if leading == line[..indent] {
        return Cow::Borrowed(line);
    }
    Cow::Owned(leading + &line[indent..])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseConversion {
    Upper,
    Lower,
    Title,
}

impl Document {
    /// Scalar range of the lines a line operation applies to: the selected
    /// lines, or the whole document without a multi-line selection. The range
    /// excludes the last line's newline so the document end is preserved.
    fn operation_lines(&self) -> Result<Range<usize>, EditError> {
        let lines = if self.selection_spans_lines() {
            self.selected_lines()
        } else {
            // The whole document, except the empty line after a final
            // newline: sorting must not move that newline to the top.
            let count = self.buffer().len_lines();
            let last_empty = count > 1
                && self
                    .line_bounds(count - 1)
                    .is_ok_and(|bounds| bounds.is_empty());
            0..count - usize::from(last_empty)
        };
        let start = self.buffer().line_to_char(lines.start)?;
        let end = self.line_bounds(lines.end - 1)?.end;
        Ok(start..end)
    }

    /// Apply a line operation; existing newline sequences are reused in order
    /// (a block of CRLF lines stays CRLF). Returns false when nothing changed.
    pub fn apply_line_operation(&mut self, operation: LineOperation) -> Result<bool, EditError> {
        let had_selection = self.selection_spans_lines();
        let caret = self.cursor();
        let range = self.operation_lines()?;
        let text = self.buffer().slice(range.clone())?;
        // Borrowed line slices: no per-line allocation for 100k+ lines.
        let mut lines: Vec<&str> = Vec::new();
        let mut separators = Vec::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find('\n') {
            let (line, separator) = if rest[..at].ends_with('\r') {
                (&rest[..at - 1], "\r\n")
            } else {
                (&rest[..at], "\n")
            };
            lines.push(line);
            separators.push(separator);
            rest = &rest[at + 1..];
        }
        lines.push(rest);
        let mut lines: Vec<Cow<str>> = lines.into_iter().map(Cow::Borrowed).collect();
        match operation {
            LineOperation::SortAscending => lines.sort_unstable(),
            LineOperation::SortDescending => lines.sort_unstable_by(|a, b| b.cmp(a)),
            LineOperation::RemoveDuplicates => {
                let mut seen = std::collections::HashSet::with_capacity(lines.len());
                lines.retain(|line| seen.insert(line.clone()));
            }
            LineOperation::RemoveEmpty => lines.retain(|line| !line.trim().is_empty()),
            LineOperation::TrimTrailing => {
                for line in &mut lines {
                    if let Cow::Borrowed(text) = line {
                        *line = Cow::Borrowed(text.trim_end_matches([' ', '\t']));
                    }
                }
            }
            LineOperation::Reverse => lines.reverse(),
            LineOperation::TabsToSpaces(tab) => {
                for line in &mut lines {
                    if let Cow::Borrowed(text) = line {
                        *line = expand_tabs(text, tab);
                    }
                }
            }
            LineOperation::LeadingSpacesToTabs(tab) => {
                for line in &mut lines {
                    if let Cow::Borrowed(text) = line {
                        *line = tabify_leading(text, tab);
                    }
                }
            }
        }
        let mut output = String::with_capacity(text.len());
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                output.push_str(separators.get(index - 1).copied().unwrap_or("\n"));
            }
            output.push_str(line);
        }
        if output == text {
            return Ok(false);
        }
        self.replace_range(range.clone(), &output)?;
        let end = range.start + output.chars().count();
        if had_selection {
            // A selected block stays selected, ready for the next tool.
            self.select(range.start, end)?;
        } else if self.select(caret.min(end), caret.min(end)).is_err() {
            // Whole-document runs leave no selection, so the next key typed
            // cannot replace the entire file; the caret keeps its offset.
            self.select(range.start, range.start)?;
        }
        Ok(true)
    }

    /// Join the selected lines (or the caret line and the next) into one:
    /// each joined line loses its leading spaces and tabs, the text before
    /// each join loses its trailing ones, and one space separates non-empty
    /// parts. Returns false when there is nothing to join.
    pub fn join_lines(&mut self) -> Result<bool, EditError> {
        let had_selection = self.selection_spans_lines();
        let lines = if had_selection {
            self.selected_lines()
        } else {
            let line = self.line_of(self.cursor());
            line..line + 2
        };
        if lines.end > self.buffer().len_lines() || lines.len() < 2 {
            return Ok(false);
        }
        let start = self.buffer().line_to_char(lines.start)?;
        let end = self.line_bounds(lines.end - 1)?.end;
        let mut output = String::new();
        let mut join_at = 0;
        for line in lines.clone() {
            let bounds = self.line_bounds(line)?;
            let text = self.buffer().slice(bounds)?;
            if line == lines.start {
                output = text;
                continue;
            }
            let text = text.trim_start_matches([' ', '\t']);
            output.truncate(output.trim_end_matches([' ', '\t']).len());
            join_at = output.chars().count();
            if !output.is_empty() && !text.is_empty() {
                output.push(' ');
            }
            output.push_str(text);
        }
        self.replace_range(start..end, &output)?;
        if had_selection {
            self.select(start, start + output.chars().count())?;
        } else {
            self.select(start + join_at, start + join_at)?;
        }
        Ok(true)
    }

    /// Rewrite every LF and CRLF line break as `target` (LF or CRLF) and use
    /// it for new lines. A lone CR is not a line break here and stays as it
    /// is. One Undo step restores both the text and the previous policy.
    /// Returns false when the text and policy already match.
    pub fn convert_line_endings(&mut self, target: LineEnding) -> Result<bool, EditError> {
        if self.readonly {
            return Err(EditError::ReadOnly);
        }
        let target = if target == LineEnding::CrLf {
            LineEnding::CrLf
        } else {
            LineEnding::Lf
        };
        let len = self.buffer().len_chars();
        let text = self.buffer().slice(0..len)?;
        let newline = target.newline();
        let mut output = String::with_capacity(text.len() + text.len() / 16);
        let mut rest = text.as_str();
        while let Some(at) = rest.find('\n') {
            let line = rest[..at].strip_suffix('\r').unwrap_or(&rest[..at]);
            output.push_str(line);
            output.push_str(newline);
            rest = &rest[at + 1..];
        }
        output.push_str(rest);
        let policy_changed = self.line_ending() != target;
        if output == text {
            self.set_line_ending(target, false);
            return Ok(policy_changed);
        }
        // The caret keeps its line and column.
        let caret = self.cursor();
        let line = self.line_of(caret);
        let column = caret - self.buffer().line_to_char(line)?;
        self.replace_range(0..len, &output)?;
        self.set_line_ending(target, true);
        let caret = self.buffer().line_to_char(line)? + column;
        self.select(caret, caret)?;
        Ok(true)
    }

    /// Convert the selection (or the caret line) to upper, lower or title case
    /// with Unicode case mapping; the result stays selected.
    pub fn convert_case(&mut self, conversion: CaseConversion) -> Result<bool, EditError> {
        let range = if self.selection().is_empty() {
            self.line_bounds(self.line_of(self.cursor()))?
        } else {
            self.selection().range()
        };
        let text = self.buffer().slice(range.clone())?;
        let output = match conversion {
            CaseConversion::Upper => text.to_uppercase(),
            CaseConversion::Lower => text.to_lowercase(),
            CaseConversion::Title => text
                .split_word_bounds()
                .map(|word| {
                    let mut chars = word.chars();
                    match chars.next() {
                        Some(first) if first.is_alphabetic() => first
                            .to_uppercase()
                            .chain(chars.flat_map(char::to_lowercase))
                            .collect(),
                        _ => word.to_string(),
                    }
                })
                .collect(),
        };
        if output == text {
            return Ok(false);
        }
        self.replace_range(range.clone(), &output)?;
        self.select(range.start, range.start + output.chars().count())?;
        Ok(true)
    }

    /// Toggle a line comment on the selected lines (or the caret line): when
    /// every non-empty line already starts with `prefix` after its indentation
    /// the prefix (and one following space) is removed, otherwise `prefix ` is
    /// added after the indentation of each non-empty line.
    pub fn toggle_line_comment(&mut self, prefix: &str) -> Result<bool, EditError> {
        let lines = self.selected_lines();
        let (span, text) = self.line_block(lines.clone())?;
        let split = split_lines(&text);
        // (indentation, body) of every non-blank line; blank lines are kept.

        let mut any = false;
        let mut commented = true;
        for (line, _) in &split {
            if !line.trim().is_empty() {
                any = true;
                commented &= body(line).1.starts_with(prefix);
            }
        }
        if !any {
            return Ok(false);
        }
        let mut output = String::with_capacity(text.len() + (prefix.len() + 1) * split.len());
        for (line, separator) in &split {
            if line.trim().is_empty() {
                output.push_str(line);
            } else {
                let (indent, rest) = body(line);
                output.push_str(indent);
                if commented {
                    let rest = &rest[prefix.len()..];
                    output.push_str(rest.strip_prefix(' ').unwrap_or(rest));
                } else {
                    output.push_str(prefix);
                    output.push(' ');
                    output.push_str(rest);
                }
            }
            output.push_str(separator);
        }
        let had_selection = !self.selection().is_empty();
        let caret_line = self.line_of(self.cursor());
        let caret_column = self.cursor() - self.buffer().line_to_char(caret_line)?;
        self.replace_block(span.clone(), &output)?;
        if had_selection {
            self.select(span.start, span.start + output.chars().count())?;
        } else {
            let line_start = self.buffer().line_to_char(caret_line)?;
            let end = self.line_bounds(caret_line)?.end;
            let caret = self.boundary_at_or_before((line_start + caret_column).min(end));
            self.select(caret, caret)?;
        }
        Ok(true)
    }
}

/// A line's leading spaces/tabs and the rest.
fn body(line: &str) -> (&str, &str) {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    (&line[..indent], &line[indent..])
}

/// Lines of a block as (content, newline) pairs; the last newline is "".
fn split_lines(text: &str) -> Vec<(&str, &str)> {
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('\n') {
        if rest[..at].ends_with('\r') {
            lines.push((&rest[..at - 1], "\r\n"));
        } else {
            lines.push((&rest[..at], "\n"));
        }
        rest = &rest[at + 1..];
    }
    lines.push((rest, ""));
    lines
}

#[cfg(test)]
mod line_operation_tests {
    use super::*;

    #[test]
    fn line_operations_keep_newlines_and_are_one_undo_step() {
        let mut d = Document::from_text("b\r\na\r\nb\r\n  \r\nc  \t\r\nend");
        assert!(
            d.apply_line_operation(LineOperation::RemoveDuplicates)
                .unwrap()
        );
        assert_eq!(d.text(), "b\r\na\r\n  \r\nc  \t\r\nend");
        assert!(d.apply_line_operation(LineOperation::RemoveEmpty).unwrap());
        assert_eq!(d.text(), "b\r\na\r\nc  \t\r\nend");
        assert!(d.apply_line_operation(LineOperation::TrimTrailing).unwrap());
        assert_eq!(d.text(), "b\r\na\r\nc\r\nend");
        assert!(
            d.apply_line_operation(LineOperation::SortAscending)
                .unwrap()
        );
        assert_eq!(d.text(), "a\r\nb\r\nc\r\nend");
        assert!(
            !d.apply_line_operation(LineOperation::SortAscending)
                .unwrap()
        );
        assert!(
            d.apply_line_operation(LineOperation::SortDescending)
                .unwrap()
        );
        assert_eq!(d.text(), "end\r\nc\r\nb\r\na");
        for _ in 0..5 {
            d.undo().unwrap();
        }
        assert_eq!(d.text(), "b\r\na\r\nb\r\n  \r\nc  \t\r\nend");
        // A multi-line selection limits the operation to its lines.
        let mut d = Document::from_text("z\ny\nx\nw\n");
        d.select(2, 6).unwrap();
        d.apply_line_operation(LineOperation::SortAscending)
            .unwrap();
        assert_eq!(d.text(), "z\nx\ny\nw\n");
    }

    #[test]
    fn case_conversion_is_unicode_aware_and_keeps_selection() {
        let mut d = Document::from_text("xin chào VIỆT nam");
        d.select(4, 17).unwrap();
        d.convert_case(CaseConversion::Upper).unwrap();
        assert_eq!(d.text(), "xin CHÀO VIỆT NAM");
        d.convert_case(CaseConversion::Title).unwrap();
        assert_eq!(d.text(), "xin Chào Việt Nam");
        assert_eq!(d.selected_text(), "Chào Việt Nam");
        d.select(0, 0).unwrap();
        d.convert_case(CaseConversion::Lower).unwrap();
        assert_eq!(d.text(), "xin chào việt nam");
    }

    #[test]
    fn toggle_line_comment_round_trips_and_skips_blank_lines() {
        let mut d = Document::from_text("fn a() {\n    b();\n\n    c();\n}");
        d.select(0, d.buffer().len_chars()).unwrap();
        d.toggle_line_comment("//").unwrap();
        assert_eq!(d.text(), "// fn a() {\n    // b();\n\n    // c();\n// }");
        assert_eq!(d.history_status().undo, 1);
        d.toggle_line_comment("//").unwrap();
        assert_eq!(d.text(), "fn a() {\n    b();\n\n    c();\n}");
        let mut d = Document::from_text("x = 1\ny = 2");
        d.select(2, 2).unwrap();
        d.toggle_line_comment("#").unwrap();
        assert_eq!(d.text(), "# x = 1\ny = 2");
        assert_eq!(d.cursor(), 2);
    }
}

/// Brackets matched by `matching_bracket`.
const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
/// Scalars scanned for a matching bracket; beyond it nothing is highlighted.
const BRACKET_WINDOW: usize = 64 * 1024;

impl Document {
    /// The bracket at the caret (or just before it) and its match, as scalar
    /// positions (bracket, partner). The scan is bounded and does not skip
    /// strings or comments, like a plain editor's brace highlight.
    pub fn matching_bracket(&self) -> Option<(usize, usize)> {
        let cursor = self.cursor();
        let len = self.buffer().len_chars();
        let char_at = |at: usize| -> Option<char> {
            (at < len)
                .then(|| self.buffer().slice(at..at + 1).ok()?.chars().next())
                .flatten()
        };
        for at in [Some(cursor), cursor.checked_sub(1)].into_iter().flatten() {
            let Some(c) = char_at(at) else {
                continue;
            };
            if let Some(&(open, close)) = BRACKETS.iter().find(|(o, _)| *o == c) {
                let end = (at + 1 + BRACKET_WINDOW).min(len);
                let text = self.buffer().slice(at + 1..end).ok()?;
                let mut depth = 0usize;
                for (offset, ch) in text.chars().enumerate() {
                    if ch == open {
                        depth += 1;
                    } else if ch == close {
                        if depth == 0 {
                            return Some((at, at + 1 + offset));
                        }
                        depth -= 1;
                    }
                }
                return None;
            }
            if let Some(&(open, close)) = BRACKETS.iter().find(|(_, c2)| *c2 == c) {
                let begin = at.saturating_sub(BRACKET_WINDOW);
                let text = self.buffer().slice(begin..at).ok()?;
                let mut depth = 0usize;
                let count = text.chars().count();
                for (index, ch) in text.chars().rev().enumerate() {
                    if ch == close {
                        depth += 1;
                    } else if ch == open {
                        if depth == 0 {
                            return Some((at, begin + count - 1 - index));
                        }
                        depth -= 1;
                    }
                }
                return None;
            }
        }
        None
    }

    /// Move the caret to the bracket matching the one at (or just before) the
    /// caret, landing before it, so a second call jumps back. With `extend`
    /// the selection covers both brackets and everything between them.
    /// Returns false when the caret is not next to a matched bracket.
    pub fn goto_matching_bracket(&mut self, extend: bool) -> bool {
        let Some((bracket, partner)) = self.matching_bracket() else {
            return false;
        };
        if extend {
            let (start, end) = (bracket.min(partner), bracket.max(partner) + 1);
            let (anchor, head) = if partner < bracket {
                (end, start)
            } else {
                (start, end)
            };
            return self.select(anchor, head).is_ok();
        }
        self.select(partner, partner).is_ok()
    }

    /// The selection when it is a single word (letters, digits, `_`; at most
    /// 64 scalars on one line), used for smart highlighting of occurrences.
    pub fn selected_word(&self) -> Option<String> {
        let range = self.selection().range();
        if range.is_empty() || range.len() > 64 {
            return None;
        }
        let text = self.selected_text();
        text.chars()
            .all(|c| c.is_alphanumeric() || c == '_')
            .then_some(text)
    }

    /// Selection target for smart highlighting of other visible occurrences:
    /// any non-blank single-line selection up to 128 scalars. Returns
    /// `(needle, whole_word)` where pure identifier selections match whole
    /// words and general phrases/hyphenated/dotted text match literally.
    pub fn smart_highlight_target(&self) -> Option<(String, bool)> {
        let range = self.selection().range();
        if range.is_empty() || range.len() > 128 {
            return None;
        }
        let text = self.selected_text();
        if text.contains(['\n', '\r']) || text.trim().is_empty() {
            return None;
        }
        let whole_word = text.chars().all(|c| c.is_alphanumeric() || c == '_');
        Some((text, whole_word))
    }

    /// What Mark All uses without a query (Notepad++ Search › Mark All): the
    /// selection if it is on one line and at most 1024 scalars, else the word
    /// (letters, digits, `_`) at or just before the caret.
    pub fn mark_target(&self) -> Option<String> {
        let range = self.selection().range();
        if !range.is_empty() {
            let text = self.selected_text();
            return (range.len() <= 1024 && !text.contains(['\n', '\r'])).then_some(text);
        }
        let caret = self.cursor();
        let bounds = self.line_bounds(self.line_of(caret)).ok()?;
        let start = bounds.start.max(caret.saturating_sub(WORD_WINDOW));
        let end = bounds.end.min(caret.saturating_add(WORD_WINDOW));
        let text = self.buffer().slice(start..end).ok()?;
        let offset = caret - start;
        let mut at = 0;
        for word in text.split_word_bounds() {
            let next = at + word.chars().count();
            // The word containing the caret, or ending right at it. Word
            // segments (UAX #29) keep combining marks, so NFD letters count.
            if at <= offset
                && offset <= next
                && word
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                return Some(word.to_string());
            }
            if next > offset {
                break;
            }
            at = next;
        }
        None
    }

    /// Bookmark every line holding (part of) a match of `needle`. Returns the
    /// number of matching lines and whether the [`MARK_LINE_LIMIT`] stopped
    /// the scan early. Reads the whole text: run it on a worker snapshot.
    pub fn bookmark_matches(
        &mut self,
        needle: &str,
        options: crate::SearchOptions,
    ) -> (usize, bool) {
        let text = self.buffer().text();
        let mut lines = 0;
        let mut last = None;
        let line_of_byte = |byte: usize| {
            let char = self
                .buffer()
                .byte_to_char(crate::coordinates::ByteOffset(byte))
                .map_or(0, |c| c.0);
            self.buffer().char_to_line(char).unwrap_or(0)
        };
        let mut found = Vec::new();
        let mut truncated = false;
        'scan: for range in crate::search::find_matches(&text, needle, options) {
            // A match ending with a newline does not reach the next line.
            let last_char = text[range.clone()]
                .char_indices()
                .next_back()
                .map_or(range.start, |(i, _)| range.start + i);
            let first = line_of_byte(range.start).max(last.map_or(0, |l: usize| l + 1));
            let end = line_of_byte(last_char);
            for line in first..=end {
                if lines == MARK_LINE_LIMIT {
                    truncated = true;
                    break 'scan;
                }
                found.push(line);
                lines += 1;
                last = Some(line);
            }
        }
        self.bookmarks.extend(found);
        (lines, truncated)
    }

    /// Add bookmarks computed on a worker snapshot of the same revision.
    pub fn add_bookmarks(&mut self, lines: impl IntoIterator<Item = usize>) {
        let count = self.buffer().len_lines();
        self.bookmarks
            .extend(lines.into_iter().filter(|&line| line < count));
    }
}

/// Upper bound on lines one Mark → bookmark pass adds, keeping the bookmark
/// set (and the copy/remove-bookmarked-lines payloads) bounded.
pub const MARK_LINE_LIMIT: usize = 100_000;

impl Document {
    pub fn bookmarks(&self) -> impl Iterator<Item = usize> + '_ {
        self.bookmarks.iter().copied()
    }
    pub fn is_bookmarked(&self, line: usize) -> bool {
        self.bookmarks.contains(&line)
    }
    /// Toggle the bookmark on `line`; returns whether it is now set.
    pub fn toggle_bookmark(&mut self, line: usize) -> bool {
        if line >= self.buffer().len_lines() {
            return false;
        }
        if !self.bookmarks.remove(&line) {
            self.bookmarks.insert(line);
            return true;
        }
        false
    }
    pub fn clear_bookmarks(&mut self) {
        self.bookmarks.clear();
    }
    /// The next (or previous) bookmarked line after the caret line, wrapping.
    pub fn bookmark_after(&self, forward: bool) -> Option<usize> {
        let line = self.line_of(self.cursor());
        if forward {
            self.bookmarks
                .range(line + 1..)
                .next()
                .or_else(|| self.bookmarks.iter().next())
                .copied()
        } else {
            self.bookmarks
                .range(..line)
                .next_back()
                .or_else(|| self.bookmarks.iter().next_back())
                .copied()
        }
    }
    /// Move the caret to the start of the next/previous bookmarked line.
    pub fn goto_bookmark(&mut self, forward: bool) -> bool {
        let Some(line) = self.bookmark_after(forward) else {
            return false;
        };
        let Ok(at) = self.buffer().line_to_char(line) else {
            return false;
        };
        self.select(at, at).is_ok()
    }
    /// Text of the bookmarked lines, each ending with its own newline (the
    /// document newline for a last line without one).
    pub fn bookmarked_text(&self) -> String {
        let mut text = String::new();
        for line in self.bookmarks.iter().copied() {
            let range = self.line_range_with_newline(line);
            if let Ok(slice) = self.buffer().slice(range) {
                text.push_str(&slice);
                if !slice.ends_with('\n') {
                    text.push_str(self.line_ending().newline());
                }
            }
        }
        text
    }
    /// Delete every bookmarked line (with its newline) as one Undo step.
    pub fn remove_bookmarked_lines(&mut self) -> Result<usize, EditError> {
        let lines: Vec<usize> = self.bookmarks.iter().copied().collect();
        if lines.is_empty() {
            return Ok(0);
        }
        let last = self.buffer().len_lines() - 1;
        let edits: Vec<crate::TextEdit> = lines
            .iter()
            .map(|&line| {
                let mut range = self.line_range_with_newline(line);
                // The last line has no newline: take the preceding one instead
                // unless that line is also being removed.
                if line == last && line > 0 && !lines.contains(&(line - 1)) {
                    range.start = self.line_bounds(line - 1).map_or(range.start, |r| r.end);
                }
                crate::TextEdit {
                    start: range.start,
                    end: range.end,
                    text: String::new(),
                }
            })
            .collect();
        self.bookmarks.clear();
        self.apply_edits(&edits)?;
        Ok(lines.len())
    }
}

#[cfg(test)]
mod bookmark_tests {
    use crate::{Document, TextBuffer};

    #[test]
    fn bookmarks_follow_edits_undo_and_redo() {
        let mut d = Document::from_text("a\r\nb\r\nc\r\nd");
        assert!(d.toggle_bookmark(1));
        assert!(d.toggle_bookmark(3));
        // A new line above moves both bookmarks down with their text.
        d.select(0, 0).unwrap();
        d.insert("top\r\n").unwrap();
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [2, 4]);
        d.undo().unwrap();
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [1, 3]);
        d.redo().unwrap();
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [2, 4]);
        // Deleting a bookmarked line removes its bookmark.
        let line = d.buffer().line_to_char(2).unwrap();
        let next = d.buffer().line_to_char(3).unwrap();
        d.replace_range(line..next, "").unwrap();
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [3]);
        // Typing inside a line keeps its bookmark.
        d.select(next - 3, next - 3).unwrap();
        d.type_text("xy").unwrap();
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn navigation_copy_and_removal_of_bookmarked_lines() {
        let mut d = Document::from_text("one\ntwo\nthree\nfour");
        d.toggle_bookmark(1);
        d.toggle_bookmark(3);
        assert!(d.goto_bookmark(true));
        assert_eq!(d.cursor(), 4);
        assert!(d.goto_bookmark(true));
        assert_eq!(d.cursor(), 14);
        assert!(d.goto_bookmark(true), "wraps to the first bookmark");
        assert_eq!(d.cursor(), 4);
        assert!(d.goto_bookmark(false));
        assert_eq!(d.cursor(), 14);
        assert_eq!(d.bookmarked_text(), "two\nfour\n");
        assert_eq!(d.remove_bookmarked_lines().unwrap(), 2);
        assert_eq!(d.text(), "one\nthree");
        assert_eq!(d.bookmarks().count(), 0);
        d.undo().unwrap();
        assert_eq!(d.text(), "one\ntwo\nthree\nfour");
        assert!(!d.toggle_bookmark(99));
    }

    #[test]
    fn caret_jumps_between_matching_brackets_and_can_select_the_pair() {
        let mut d = Document::from_text("f(a[1], {b});");
        d.select(1, 1).unwrap();
        assert!(d.goto_matching_bracket(false));
        assert_eq!(d.cursor(), 11);
        assert!(d.goto_matching_bracket(false));
        assert_eq!(d.cursor(), 1, "a second jump comes back");
        d.select(12, 12).unwrap();
        assert!(d.goto_matching_bracket(true), "caret just after ')'");
        assert_eq!(d.selected_text(), "(a[1], {b})");
        assert_eq!(d.cursor(), 1, "the head moves to the far bracket");
        d.select(8, 8).unwrap();
        assert!(d.goto_matching_bracket(true));
        assert_eq!(d.selected_text(), "{b}");
        d.select(0, 0).unwrap();
        assert!(!d.goto_matching_bracket(false));
        assert_eq!(d.cursor(), 0);
    }

    #[test]
    fn matching_bracket_is_found_in_both_directions_within_the_limit() {
        let mut d = Document::from_text("fn x(a: [u8; 2]) { y(\"{\") }");
        d.select(4, 4).unwrap();
        assert_eq!(d.matching_bracket(), Some((4, 15)));
        d.select(16, 16).unwrap();
        assert_eq!(
            d.matching_bracket(),
            Some((15, 4)),
            "bracket before the caret"
        );
        d.select(0, 0).unwrap();
        assert_eq!(d.matching_bracket(), None);
    }

    #[test]
    fn mark_target_uses_one_line_selection_or_the_caret_word() {
        let mut d = Document::from_text("let Vie\u{302}\u{301}t = total;\nnext");
        d.select(4, 4).unwrap();
        assert_eq!(d.mark_target().as_deref(), Some("Vie\u{302}\u{301}t"));
        d.select(10, 10).unwrap();
        assert_eq!(
            d.mark_target().as_deref(),
            Some("Vie\u{302}\u{301}t"),
            "caret right after the word"
        );
        d.select(11, 11).unwrap();
        assert_eq!(d.mark_target(), None, "between ' ' and '='");
        d.select(13, 18).unwrap();
        assert_eq!(d.mark_target().as_deref(), Some("total"));
        d.select(13, 20).unwrap();
        assert_eq!(d.mark_target(), None, "selection crosses a line");
        d.select(0, 3).unwrap();
        assert_eq!(d.mark_target().as_deref(), Some("let"));
    }

    #[test]
    fn bookmark_matches_marks_each_matching_line_once_and_keeps_others() {
        let mut d = Document::from_text("a cat\r\nno\r\nCAT cat\r\ncat");
        d.toggle_bookmark(1);
        let options = crate::SearchOptions {
            ignore_case: true,
            whole_word: true,
            regex: false,
        };
        assert_eq!(d.bookmark_matches("cat", options), (3, false));
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [0, 1, 2, 3]);
        let mut d = Document::from_text("x\nconcat\n");
        assert_eq!(
            d.bookmark_matches("cat", crate::SearchOptions::default()),
            (1, false)
        );
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [1]);
        // Matches never split a grapheme: "e" inside "e + acute" is not one.
        let mut d = Document::from_text("e\u{301}\ne");
        assert_eq!(
            d.bookmark_matches("e", crate::SearchOptions::default()),
            (1, false)
        );
        assert_eq!(d.bookmarks().collect::<Vec<_>>(), [1]);
        d.add_bookmarks([0, 7]);
        assert_eq!(
            d.bookmarks().collect::<Vec<_>>(),
            [0, 1],
            "out of range dropped"
        );
    }

    #[test]
    fn bookmark_matches_stops_at_the_line_limit() {
        let text = "x\n".repeat(super::MARK_LINE_LIMIT + 5);
        let mut d = Document::from_text(&text);
        assert_eq!(
            d.bookmark_matches("x", crate::SearchOptions::default()),
            (super::MARK_LINE_LIMIT, true)
        );
        assert_eq!(d.bookmarks().count(), super::MARK_LINE_LIMIT);
    }
}

#[cfg(test)]
mod line_tool_selection_tests {
    use crate::{Document, LineOperation};

    #[test]
    fn whole_document_line_tools_leave_no_selection_but_blocks_stay_selected() {
        let mut d = Document::from_text("c\r\nb\r\na");
        d.select(1, 1).unwrap();
        assert!(
            d.apply_line_operation(LineOperation::SortAscending)
                .unwrap()
        );
        assert_eq!(d.text(), "a\r\nb\r\nc");
        assert!(
            d.selection().is_empty(),
            "typing next must not replace the file"
        );
        assert_eq!(d.cursor(), 1);
        // A selected block of lines stays selected for the next tool.
        let mut d = Document::from_text("z\nc\nb\na");
        d.select(2, 7).unwrap();
        assert!(
            d.apply_line_operation(LineOperation::SortAscending)
                .unwrap()
        );
        assert_eq!(d.text(), "z\na\nb\nc");
        assert_eq!(d.selection().range(), 2..7);
    }
}

#[cfg(test)]
mod block_splice_tests {
    use crate::{Document, TextBuffer};

    #[test]
    fn block_tools_charge_and_splice_only_the_changed_lines() {
        // Research 09 P4: commenting 1,000 lines of a large file is charged by
        // the changed span, not by the whole document.
        let text = "fn ví_dụ() {} // e\u{301} 👩\u{200d}💻\r\n".repeat(60_000);
        let mut d = Document::from_text(&text);
        let start = d.buffer().line_to_char(20_000).unwrap();
        let end = d.buffer().line_to_char(21_000).unwrap() - 2; // before CRLF
        d.select(start, end).unwrap();
        let before = d.history_status().charged_bytes;
        d.toggle_line_comment("//").unwrap();
        let charged = d.history_status().charged_bytes - before;
        let block = d
            .buffer()
            .slice(start..d.buffer().line_to_char(21_000).unwrap())
            .unwrap();
        assert!(
            charged <= block.len() + 4096,
            "charged {charged} for a {} byte block",
            block.len()
        );
        assert!(charged < text.len() / 20);
        assert!(block.starts_with("// fn ví_dụ()"));
        d.undo().unwrap();
        assert_eq!(d.text(), text);
        d.redo().unwrap();
        // Indenting the same block shares the unchanged neighbours too.
        let before = d.history_status().charged_bytes;
        d.select(start, end).unwrap();
        d.indent_lines("\t", 4, false).unwrap();
        assert!(d.history_status().charged_bytes - before < text.len() / 20);
        while d.undo().unwrap() {}
        assert_eq!(d.text(), text);
    }
}

#[cfg(test)]
mod final_newline_tests {
    use crate::{Document, LineOperation};

    #[test]
    fn whole_document_line_tools_keep_the_final_newline_in_place() {
        for (text, sorted) in [
            ("b\r\na\r\n", "a\r\nb\r\n"),
            ("b\na", "a\nb"),
            ("b\n\na\n", "\na\nb\n"),
        ] {
            let mut d = Document::from_text(text);
            d.select(0, 0).unwrap();
            d.apply_line_operation(LineOperation::SortAscending)
                .unwrap();
            assert_eq!(d.text(), sorted, "{text:?}");
        }
        let mut d = Document::from_text("x\n\n\ny\n");
        assert!(d.apply_line_operation(LineOperation::RemoveEmpty).unwrap());
        assert_eq!(d.text(), "x\ny\n");
    }

    #[test]
    fn smart_highlight_target_handles_words_phrases_and_rejects_blank_or_multiline() {
        let mut d = Document::from_text("guinea-tui total_count\nsecond line");
        d.select(11, 22).unwrap();
        assert_eq!(
            d.smart_highlight_target(),
            Some(("total_count".into(), true))
        );
        d.select(0, 10).unwrap();
        assert_eq!(
            d.smart_highlight_target(),
            Some(("guinea-tui".into(), false))
        );
        d.select(10, 11).unwrap();
        assert_eq!(d.smart_highlight_target(), None);
        d.select(0, 26).unwrap();
        assert_eq!(d.smart_highlight_target(), None);
    }
}

#[cfg(test)]
mod line_tool_tests {
    use crate::{Document, TextBuffer};

    fn at(text: &str, cursor: usize) -> Document {
        let mut d = Document::from_text(text);
        d.select(cursor, cursor).unwrap();
        d
    }

    #[test]
    fn reverse_and_tab_tools_keep_newlines_and_cells() {
        use crate::LineOperation;
        let mut d = Document::from_text("one\r\ntwo\nthree\n");
        assert!(d.apply_line_operation(LineOperation::Reverse).unwrap());
        // Separators stay in place; the final newline stays last.
        assert_eq!(d.text(), "three\r\ntwo\none\n");
        d.undo().unwrap();
        assert_eq!(d.text(), "one\r\ntwo\nthree\n");

        // Tab stops count terminal cells: "Việt" is 4 cells, "日本" is 4.
        let mut d = Document::from_text("a\tb\r\nViệt\tx\n日本\ty\n\t\tz");
        assert!(
            d.apply_line_operation(LineOperation::TabsToSpaces(4))
                .unwrap()
        );
        assert_eq!(d.text(), "a   b\r\nViệt    x\n日本    y\n        z");
        assert!(
            !d.apply_line_operation(LineOperation::TabsToSpaces(4))
                .unwrap()
        );

        let mut d = Document::from_text("        a\r\n   \tb\n  c\nno indent\t\n");
        assert!(
            d.apply_line_operation(LineOperation::LeadingSpacesToTabs(4))
                .unwrap()
        );
        assert_eq!(d.text(), "\t\ta\r\n\tb\n  c\nno indent\t\n");
        d.undo().unwrap();
        assert_eq!(d.text(), "        a\r\n   \tb\n  c\nno indent\t\n");
    }

    #[test]
    fn join_lines_trims_at_the_joins_and_keeps_the_rest() {
        let mut d = at("Việt  \r\n   e\u{301}nam\r\n\r\n  👩‍💻 x\r\nlast", 0);
        assert!(d.join_lines().unwrap());
        assert_eq!(d.text(), "Việt e\u{301}nam\r\n\r\n  👩‍💻 x\r\nlast");
        assert_eq!(d.cursor(), 4, "caret at the join");
        d.undo().unwrap();
        assert_eq!(d.text(), "Việt  \r\n   e\u{301}nam\r\n\r\n  👩‍💻 x\r\nlast");
        // A selection joins all its lines and stays selected.
        let end = d.buffer().line_to_char(3).unwrap() + 2;
        d.select(0, end).unwrap();
        assert!(d.join_lines().unwrap());
        assert_eq!(d.text(), "Việt e\u{301}nam 👩‍💻 x\r\nlast");
        assert_eq!(d.selection().range(), 0..d.line_bounds(0).unwrap().end);
        // The last line has nothing to join.
        let mut d = at("only", 2);
        assert!(!d.join_lines().unwrap());
    }

    #[test]
    fn line_ending_conversion_is_one_step_with_its_policy() {
        use crate::LineEnding;
        let text = "a\r\nViệt\nb\rc\r\n👩‍💻";
        let mut d = Document::from_text(text);
        assert_eq!(d.line_ending(), LineEnding::Mixed);
        let line = d.buffer().line_to_char(1).unwrap();
        d.select(line + 2, line + 2).unwrap();
        assert!(d.convert_line_endings(LineEnding::Lf).unwrap());
        // A lone CR is not a line break and is kept.
        assert_eq!(d.text(), "a\nViệt\nb\rc\n👩‍💻");
        assert_eq!(d.line_ending(), LineEnding::Lf);
        assert_eq!(d.cursor(), d.buffer().line_to_char(1).unwrap() + 2);
        d.newline().unwrap();
        assert!(d.text().starts_with("a\nVi\n"));
        d.undo().unwrap();
        assert!(d.convert_line_endings(LineEnding::CrLf).unwrap());
        assert_eq!(d.text(), "a\r\nViệt\r\nb\rc\r\n👩‍💻");
        assert_eq!(d.line_ending(), LineEnding::CrLf);
        assert!(!d.convert_line_endings(LineEnding::CrLf).unwrap());
        d.undo().unwrap();
        assert_eq!(d.text(), "a\nViệt\nb\rc\n👩‍💻");
        assert_eq!(d.line_ending(), LineEnding::Lf);
        d.undo().unwrap();
        assert_eq!(d.text(), text);
        assert_eq!(
            d.line_ending(),
            LineEnding::Mixed,
            "Undo restores the policy"
        );
        d.redo().unwrap();
        assert_eq!(d.line_ending(), LineEnding::Lf, "Redo restores it again");
        // Text without line breaks only changes the policy.
        let mut d = Document::from_text("x");
        assert!(d.convert_line_endings(LineEnding::CrLf).unwrap());
        assert_eq!(d.text(), "x");
        assert!(!d.is_dirty());
        assert_eq!(d.line_ending(), LineEnding::CrLf);
    }
}

/// Bracket and quote pairs typed together (auto-close).
const PAIRS: [(char, char); 6] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('"', '"'),
    ('\'', '\''),
    ('`', '`'),
];

/// What [`Document::type_paired`] did with a typed character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paired {
    /// Not a pair character here: type it as usual.
    No,
    /// Inserted the pair and put the caret between.
    Opened,
    /// Wrapped the selection in the pair (the selection stays selected).
    Wrapped,
    /// Typed over the closer already after the caret.
    SkippedOver,
}

impl Document {
    fn char_at_index(&self, idx: usize) -> Option<char> {
        if idx >= self.buffer().len_chars() {
            return None;
        }
        self.buffer().slice(idx..idx + 1).ok()?.chars().next()
    }

    /// Auto-close for a typed character: an opening bracket (or, with
    /// `quotes`, a quote) gets its closer when the next character is a
    /// space, a closer or the line end; typing a closer that already follows
    /// the caret steps over it; with a selection, the pair wraps it. A quote
    /// after a letter or digit (an apostrophe in "don't") is typed as is.
    pub fn type_paired(&mut self, ch: char, quotes: bool) -> Result<Paired, EditError> {
        let Some(&(open, close)) = PAIRS
            .iter()
            .find(|(open, close)| *open == ch || *close == ch)
        else {
            return Ok(Paired::No);
        };
        let quote = open == close;
        if quote && !quotes {
            return Ok(Paired::No);
        }
        let selection = self.selection();
        let caret = selection.head;
        let next = self.char_at_index(caret);
        let previous = caret.checked_sub(1).and_then(|i| self.char_at_index(i));
        // Step over a closer that already follows the caret.
        if selection.is_empty() && ch == close && next == Some(close) {
            let after = self.next(caret);
            self.select(after, after)?;
            return Ok(Paired::SkippedOver);
        }
        if ch != open {
            return Ok(Paired::No);
        }
        if !selection.is_empty() {
            let range = selection.range();
            let inner = self.buffer().slice(range.clone())?;
            if inner.contains('\n') && quote {
                return Ok(Paired::No);
            }
            let text = format!("{open}{inner}{close}");
            self.replace_range(range.clone(), &text)?;
            let start = range.start + 1;
            let end = start + range.len();
            let (anchor, head) = if selection.head >= selection.anchor {
                (start, end)
            } else {
                (end, start)
            };
            self.select(anchor, head)?;
            return Ok(Paired::Wrapped);
        }
        let next_ok = next.is_none_or(|c| {
            c.is_whitespace() || matches!(c, ')' | ']' | '}' | ',' | ';' | ':' | '.')
        });
        let previous_word = previous.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if !next_ok || (quote && (previous_word || previous == Some(open))) {
            return Ok(Paired::No);
        }
        let text: String = [open, close].into_iter().collect();
        self.type_text(&text)?;
        let inside = self.cursor() - 1;
        self.select(inside, inside)?;
        Ok(Paired::Opened)
    }

    /// Backspace between an empty pair, `(|)` or `"|"`, deletes both.
    /// False (nothing done) anywhere else.
    pub fn backspace_pair(&mut self) -> Result<bool, EditError> {
        let selection = self.selection();
        if !selection.is_empty() || selection.head == 0 {
            return Ok(false);
        }
        let caret = selection.head;
        let (Some(before), Some(after)) =
            (self.char_at_index(caret - 1), self.char_at_index(caret))
        else {
            return Ok(false);
        };
        if !PAIRS.contains(&(before, after)) {
            return Ok(false);
        }
        self.replace_range(caret - 1..caret + 1, "")?;
        Ok(true)
    }
}

#[cfg(test)]
mod pair_tests {
    use super::*;

    fn typed(text: &str, keys: &str, quotes: bool) -> (String, usize) {
        let mut d = Document::from_text(text);
        d.select(d.buffer().len_chars(), d.buffer().len_chars())
            .unwrap();
        for ch in keys.chars() {
            if d.type_paired(ch, quotes).unwrap() == Paired::No {
                d.type_text(&ch.to_string()).unwrap();
            }
        }
        (d.text(), d.cursor())
    }

    #[test]
    fn brackets_close_and_closers_step_over() {
        assert_eq!(typed("", "f(", true), ("f()".into(), 2));
        assert_eq!(typed("", "f(x)", true), ("f(x)".into(), 4));
        assert_eq!(typed("", "{[(", true), ("{[()]}".into(), 3));
        assert_eq!(typed("", "{[()]}", true), ("{[()]}".into(), 6));
        // Before a word, no closer is added.
        let mut d = Document::from_text("word");
        d.select(0, 0).unwrap();
        assert_eq!(d.type_paired('(', true).unwrap(), Paired::No);
    }

    #[test]
    fn quotes_close_only_where_a_string_can_start() {
        assert_eq!(
            typed("let s = ", "\"hi\"", true),
            ("let s = \"hi\"".into(), 12)
        );
        // An apostrophe after a letter is just an apostrophe.
        assert_eq!(typed("don", "'t", true), ("don't".into(), 5));
        // Prose (quotes off): quotes are plain characters.
        assert_eq!(typed("", "\"", false), ("\"".into(), 1));
        // Brackets still pair in prose.
        assert_eq!(typed("", "(", false), ("()".into(), 1));
    }

    #[test]
    fn selections_are_wrapped_and_empty_pairs_delete_together() {
        let mut d = Document::from_text("name");
        d.select(0, 4).unwrap();
        assert_eq!(d.type_paired('"', true).unwrap(), Paired::Wrapped);
        assert_eq!(d.text(), "\"name\"");
        assert_eq!(d.selection().range(), 1..5);
        assert_eq!(d.type_paired('(', true).unwrap(), Paired::Wrapped);
        assert_eq!(d.text(), "\"(name)\"");
        // Backspace in an empty pair removes both halves.
        let mut d = Document::from_text("");
        assert_eq!(d.type_paired('[', true).unwrap(), Paired::Opened);
        assert!(d.backspace_pair().unwrap());
        assert_eq!(d.text(), "");
        let mut d = Document::from_text("(x)");
        d.select(1, 1).unwrap();
        assert!(!d.backspace_pair().unwrap());
        // Undo takes back the typing inside, then the pair.
        let mut d = Document::from_text("");
        d.type_paired('(', true).unwrap();
        d.type_text("x").unwrap();
        assert_eq!(d.text(), "(x)");
        d.undo().unwrap();
        assert_eq!(d.text(), "()");
        d.undo().unwrap();
        assert_eq!(d.text(), "");
    }
}
