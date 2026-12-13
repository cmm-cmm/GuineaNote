//! Explicit coordinate units. Conversions reject positions inside UTF-8/UTF-16
//! characters. Grapheme and cell functions operate on a supplied line/snapshot.
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

use crate::EditError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ByteOffset(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CharIndex(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphemeColumn(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellColumn(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Utf16Offset(pub usize);

pub fn char_to_byte(text: &str, idx: CharIndex) -> Result<ByteOffset, EditError> {
    text.char_indices()
        .map(|(byte, _)| byte)
        .chain(std::iter::once(text.len()))
        .nth(idx.0)
        .map(ByteOffset)
        .ok_or(EditError::OutOfBounds)
}

pub fn byte_to_char(text: &str, idx: ByteOffset) -> Result<CharIndex, EditError> {
    text.get(..idx.0)
        .map(|s| CharIndex(s.chars().count()))
        .ok_or(EditError::OutOfBounds)
}

pub fn char_to_utf16(text: &str, idx: CharIndex) -> Result<Utf16Offset, EditError> {
    let byte = char_to_byte(text, idx)?;
    Ok(Utf16Offset(text[..byte.0].encode_utf16().count()))
}

pub fn utf16_to_char(text: &str, idx: Utf16Offset) -> Result<CharIndex, EditError> {
    let mut units = 0;
    for (i, ch) in text.chars().enumerate() {
        if units == idx.0 {
            return Ok(CharIndex(i));
        }
        units += ch.len_utf16();
    }
    if units == idx.0 {
        Ok(CharIndex(text.chars().count()))
    } else {
        Err(EditError::OutOfBounds)
    }
}

pub fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut result = Vec::new();
    let mut idx = 0;
    for g in text.graphemes(true) {
        result.push(idx);
        idx += g.chars().count();
    }
    result.push(idx);
    result
}

pub fn grapheme_column(text: &str, idx: CharIndex) -> Result<GraphemeColumn, EditError> {
    let byte = checked_grapheme_byte(text, idx)?;
    Ok(GraphemeColumn(text[..byte].graphemes(true).count()))
}

fn checked_grapheme_byte(text: &str, idx: CharIndex) -> Result<usize, EditError> {
    let byte = char_to_byte(text, idx)?.0;
    if GraphemeCursor::new(byte, text.len(), true)
        .is_boundary(text, 0)
        .expect("complete text supplies context")
    {
        Ok(byte)
    } else {
        Err(EditError::GraphemeBoundary)
    }
}

/// Display cells of grapheme `g` at absolute cell `cell`: the width part of
/// [`display_grapheme`] without building its display string, for hot paths
/// that only measure (layout scans, caret columns, wrapping, mouse hits).
pub fn grapheme_cells(g: &str, cell: usize, tab_width: usize) -> usize {
    if g.len() == 1 && g != "\t" {
        return 1;
    }
    let Some(first) = g.chars().next() else {
        return 0;
    };
    if g.len() == first.len_utf8() && first != '\t' {
        return unicode_width::UnicodeWidthChar::width(first)
            .unwrap_or(1)
            .max(1);
    }
    if g == "\t" {
        tab_width.max(1) - cell % tab_width.max(1)
    } else if g.chars().any(char::is_control) {
        1
    } else {
        UnicodeWidthStr::width(g).max(1)
    }
}

/// A scalar that never joins a neighbour into one cluster and fills one
/// cell: printable ASCII, Latin letters and signs (Vietnamese included),
/// box drawing and block elements. A combining mark after it still joins it,
/// so callers look at the next scalar too.
pub fn standalone(ch: char) -> bool {
    matches!(
        ch,
        ' '..='~'
            | '\u{a0}'..='\u{ac}'
            | '\u{ae}'..='\u{24f}'
            | '\u{1e00}'..='\u{1eff}'
            | '\u{2500}'..='\u{259f}'
    )
}

/// `grapheme_indices(true)` of `text`, which must start at a cluster
/// boundary, stepping plain text a scalar at a time: ASCII other than `\r`
/// (which pairs with `\n`), or a [`standalone`] scalar, followed by another
/// such scalar or the end is a whole cluster, since only other scalars
/// extend or prepend to a cluster. The rest is segmented as usual, one
/// cluster at a time.
pub fn clusters(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let bytes = text.as_bytes();
    let plain = |ch: char| (ch.is_ascii() && ch != '\r') || standalone(ch);
    let mut at = 0;
    std::iter::from_fn(move || {
        let byte = *bytes.get(at)?;
        let len = if byte.is_ascii() && byte != b'\r' && bytes.get(at + 1).is_none_or(u8::is_ascii)
        {
            1
        } else {
            let rest = &text[at..];
            let mut chars = rest.chars();
            let ch = chars.next()?;
            if plain(ch)
                && chars
                    .next()
                    .is_none_or(|next| next.is_ascii() || standalone(next))
            {
                ch.len_utf8()
            } else {
                rest.graphemes(true).next()?.len()
            }
        };
        let start = at;
        at += len;
        Some((start, &text[start..at]))
    })
}

/// `text.unicode_words().count()`, counted in pieces. A word never spans an
/// ASCII space, tab or line break that is followed by ASCII (or the end), so
/// the text splits there; runs of ASCII pieces are counted together on the
/// crate's ASCII path, and only pieces with other scalars are segmented with
/// the full Unicode tables.
pub fn word_count(text: &str) -> usize {
    let bytes = text.as_bytes();
    let count = |piece: &str| piece.unicode_words().count();
    let (mut total, mut run, mut piece) = (0, 0, 0);
    let mut run_ascii = true;
    let mut piece_ascii = true;
    for (at, &byte) in bytes.iter().enumerate() {
        piece_ascii &= byte.is_ascii();
        let split = matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
            && bytes.get(at + 1).is_none_or(u8::is_ascii);
        if !split {
            continue;
        }
        if piece_ascii != run_ascii {
            total += count(&text[run..piece]);
            run = piece;
            run_ascii = piece_ascii;
        }
        piece = at + 1;
        piece_ascii = true;
    }
    if piece < bytes.len() && piece_ascii != run_ascii {
        total += count(&text[run..piece]);
        run = piece;
    }
    total + count(&text[run..])
}

/// Safe printable representation; control characters cannot inject terminal
/// escape sequences. Tab width depends on the current absolute cell column.
pub fn display_grapheme(g: &str, cell: usize, tab_width: usize) -> (String, usize) {
    if g == "\t" {
        let width = tab_width.max(1) - cell % tab_width.max(1);
        return (" ".repeat(width), width);
    }
    if g.chars().any(char::is_control) {
        return ("�".into(), 1);
    }
    let width = UnicodeWidthStr::width(g);
    if width == 0 {
        return (format!("◌{g}"), 1);
    }
    (g.into(), width)
}

pub fn cell_column(text: &str, idx: CharIndex, tab_width: usize) -> Result<CellColumn, EditError> {
    let end = checked_grapheme_byte(text, idx)?;
    let mut cell = 0;
    for g in text[..end].graphemes(true) {
        cell += grapheme_cells(g, cell, tab_width);
    }
    Ok(CellColumn(cell))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_are_distinct_and_checked() {
        let s = "ế👩‍💻\t界";
        assert_eq!(char_to_byte(s, CharIndex(1)).unwrap(), ByteOffset(3));
        assert!(byte_to_char(s, ByteOffset(1)).is_err());
        assert_eq!(char_to_utf16(s, CharIndex(2)).unwrap(), Utf16Offset(3));
        assert!(utf16_to_char(s, Utf16Offset(2)).is_err());
        assert_eq!(grapheme_boundaries(s), vec![0, 1, 4, 5, 6]);
        assert!(grapheme_column(s, CharIndex(2)).is_err());
        assert_eq!(cell_column(s, CharIndex(6), 4).unwrap(), CellColumn(6));
        assert_eq!(display_grapheme("\u{1b}", 0, 4), ("�".into(), 1));
    }

    #[test]
    fn grapheme_cells_measures_like_display_grapheme() {
        let text = "a\tb界e\u{301}👩‍💻\u{1b}\u{301}\u{7}ﾊ\u{200d}🇻🇳x";
        for tab in [1, 3, 4, 8] {
            for start in 0..9 {
                let mut cell = start;
                for g in text.graphemes(true) {
                    let expected = display_grapheme(g, cell, tab).1;
                    assert_eq!(grapheme_cells(g, cell, tab), expected, "{g:?} at {cell}");
                    cell += expected;
                }
            }
        }
    }
}
