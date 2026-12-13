use std::ops::Range;

use crate::coordinates::{ByteOffset, CharIndex};
use ropey::Rope;
use thiserror::Error;

pub struct TextChunk<'a> {
    pub text: &'a str,
    pub byte_start: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditError {
    #[error("text coordinate is out of bounds or not a character boundary")]
    OutOfBounds,
    #[error("document is read-only")]
    ReadOnly,
    #[error("edit would split a grapheme cluster")]
    GraphemeBoundary,
    #[error("document revision changed")]
    RevisionConflict,
    /// A replacement would grow the document beyond [`crate::MAX_REPLACED_BYTES`].
    #[error("replacement result exceeds 128 MiB")]
    TooLarge,
}

/// All indices are Unicode scalar indices, never byte offsets or screen cells.
/// Returned strings are owned. Rope edits/indexing are logarithmic plus copied
/// text; line/slice cost also includes the returned text length.
pub trait TextBuffer {
    fn len_bytes(&self) -> usize;
    fn len_chars(&self) -> usize;
    fn len_lines(&self) -> usize;
    fn line(&self, line_idx: usize) -> Option<String>;
    fn insert(&mut self, char_idx: usize, text: &str) -> Result<(), EditError>;
    fn delete(&mut self, range: Range<usize>) -> Result<String, EditError>;
    /// Discard a range without materializing its removed bytes.
    fn remove(&mut self, range: Range<usize>) -> Result<(), EditError> {
        self.delete(range).map(|_| ())
    }
    fn range_equals(&self, range: Range<usize>, expected: &str) -> Result<bool, EditError> {
        let mut offset = 0usize;
        let mut equal = true;
        self.visit_chunks(range, &mut |chunk| {
            let end = offset.saturating_add(chunk.len());
            equal = expected.as_bytes().get(offset..end) == Some(chunk.as_bytes());
            offset = end;
            equal
        })?;
        Ok(equal && offset == expected.len())
    }
    fn slice(&self, range: Range<usize>) -> Result<String, EditError>;
    fn char_to_line(&self, char_idx: usize) -> Result<usize, EditError>;
    fn line_to_char(&self, line_idx: usize) -> Result<usize, EditError>;
    fn char_to_byte(&self, idx: CharIndex) -> Result<ByteOffset, EditError>;
    fn byte_to_char(&self, idx: ByteOffset) -> Result<CharIndex, EditError>;
    fn chunk_at_byte(&self, idx: ByteOffset) -> Result<TextChunk<'_>, EditError>;
    fn visit_chunks(
        &self,
        range: Range<usize>,
        visitor: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), EditError>;
    fn text(&self) -> String {
        self.slice(0..self.len_chars()).expect("valid full range")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RopeyBuffer(Rope);

impl From<&str> for RopeyBuffer {
    fn from(text: &str) -> Self {
        Self(Rope::from_str(text))
    }
}

/// Line-ending counts gathered while building a buffer: `\r` and `\n` bytes
/// and `\r\n` pairs. They decide the document's newline policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NewlineCounts {
    pub cr: usize,
    pub lf: usize,
    pub pairs: usize,
}
impl NewlineCounts {
    pub(crate) fn of(text: &str) -> Self {
        let mut counts = Self::default();
        counts.extend(text, 0);
        counts
    }
    /// Counts `text`, given the byte that preceded it; returns the last byte.
    pub(crate) fn extend(&mut self, text: &str, previous: u8) -> u8 {
        let bytes = text.as_bytes();
        let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) else {
            return previous;
        };
        // One simple pass per byte value vectorises; pairs need a second
        // look only when the text has a carriage return at all.
        let cr = bytes.iter().filter(|&&byte| byte == b'\r').count();
        self.cr += cr;
        self.lf += bytes.iter().filter(|&&byte| byte == b'\n').count();
        self.pairs += usize::from(previous == b'\r' && first == b'\n');
        if cr > 0 {
            self.pairs += crlf_pairs(bytes);
        }
        last
    }
    fn add(self, other: Self) -> Self {
        Self {
            cr: self.cr + other.cr,
            lf: self.lf + other.lf,
            pairs: self.pairs + other.pairs,
        }
    }
}

/// `\r\n` pairs within `bytes`, counted in byte lanes 255 at a time so the
/// loop vectorises.
fn crlf_pairs(bytes: &[u8]) -> usize {
    let Some(len) = bytes.len().checked_sub(1) else {
        return 0;
    };
    let (left, right) = (&bytes[..len], &bytes[1..]);
    left.chunks(255)
        .zip(right.chunks(255))
        .map(|(cr, lf)| {
            let lf = &lf[..cr.len()];
            let mut lanes = 0u8;
            for index in 0..cr.len() {
                lanes += u8::from(cr[index] == b'\r') & u8::from(lf[index] == b'\n');
            }
            usize::from(lanes)
        })
        .sum()
}

/// Inputs shorter than this are built on the calling thread.
const PARALLEL_MIN_BYTES: usize = 4 * 1024 * 1024;
/// Smallest piece handed to one thread.
const PARALLEL_PIECE_BYTES: usize = 2 * 1024 * 1024;
const PARALLEL_MAX_THREADS: usize = 8;

/// Splits `text` into at most about `parts` pieces, each ending right after
/// a `\n`, so no boundary falls inside a `\r\n` pair or a character. A stretch
/// without newlines stays in one piece.
fn split_at_newlines(text: &str, parts: usize) -> Vec<&str> {
    let bytes = text.as_bytes();
    let target = text.len().div_ceil(parts.max(1)).max(1);
    let mut pieces = Vec::with_capacity(parts);
    let mut start = 0;
    while start < text.len() {
        let wanted = start.saturating_add(target);
        if wanted >= text.len() {
            pieces.push(&text[start..]);
            break;
        }
        match bytes[wanted..].iter().position(|&b| b == b'\n') {
            Some(offset) => {
                let end = wanted + offset + 1;
                pieces.push(&text[start..end]);
                start = end;
            }
            None => {
                pieces.push(&text[start..]);
                break;
            }
        }
    }
    pieces
}

impl RopeyBuffer {
    pub(crate) fn from_reader(reader: impl std::io::Read) -> std::io::Result<Self> {
        Rope::from_reader(reader).map(Self)
    }
    /// Builds the buffer and counts line endings. Large inputs are split at
    /// newlines, built on several threads and joined in order; the text is
    /// the same as a single `Rope::from_str`.
    pub(crate) fn from_str_counted(text: &str) -> (Self, NewlineCounts) {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Self::build_counted(
            text,
            PARALLEL_MIN_BYTES,
            PARALLEL_PIECE_BYTES,
            cores.min(PARALLEL_MAX_THREADS),
        )
    }
    fn build_counted(
        text: &str,
        min_bytes: usize,
        piece_bytes: usize,
        max_threads: usize,
    ) -> (Self, NewlineCounts) {
        let threads = max_threads.min(text.len() / piece_bytes.max(1));
        let pieces = if text.len() < min_bytes || threads < 2 {
            Vec::new()
        } else {
            split_at_newlines(text, threads)
        };
        if pieces.len() < 2 {
            return (Self(Rope::from_str(text)), NewlineCounts::of(text));
        }
        let built: Vec<(Rope, NewlineCounts)> = std::thread::scope(|scope| {
            let handles: Vec<_> = pieces
                .iter()
                .map(|piece| scope.spawn(move || (Rope::from_str(piece), NewlineCounts::of(piece))))
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("rope building thread"))
                .collect()
        });
        // Every piece but the last ends with `\n`, so no `\r\n` pair spans two
        // pieces and the per-piece pair counts add up exactly.
        let mut parts = built.into_iter();
        let (mut rope, mut counts) = parts.next().expect("at least two pieces");
        for (piece, piece_counts) in parts {
            rope.append(piece);
            counts = counts.add(piece_counts);
        }
        (Self(rope), counts)
    }
    pub(crate) fn content_snapshot(&self) -> ContentSnapshot {
        ContentSnapshot(self.clone())
    }
    /// The rope itself, for crate-internal comparisons (change history).
    pub(crate) fn rope(&self) -> &Rope {
        &self.0
    }

    fn check(&self, range: &Range<usize>) -> Result<(), EditError> {
        if range.start > range.end || range.end > self.len_chars() {
            Err(EditError::OutOfBounds)
        } else {
            Ok(())
        }
    }
}

impl TextBuffer for RopeyBuffer {
    fn len_bytes(&self) -> usize {
        self.0.len_bytes()
    }
    fn len_chars(&self) -> usize {
        self.0.len_chars()
    }
    fn len_lines(&self) -> usize {
        self.0.len_lines()
    }
    fn line(&self, idx: usize) -> Option<String> {
        self.0.get_line(idx).map(|s| s.to_string())
    }
    fn insert(&mut self, idx: usize, text: &str) -> Result<(), EditError> {
        self.check(&(idx..idx))?;
        self.0.insert(idx, text);
        Ok(())
    }
    fn delete(&mut self, range: Range<usize>) -> Result<String, EditError> {
        let old = self.slice(range.clone())?;
        self.0.remove(range);
        Ok(old)
    }
    fn remove(&mut self, range: Range<usize>) -> Result<(), EditError> {
        self.check(&range)?;
        self.0.remove(range);
        Ok(())
    }
    fn slice(&self, range: Range<usize>) -> Result<String, EditError> {
        self.check(&range)?;
        Ok(self.0.slice(range).to_string())
    }
    fn char_to_line(&self, idx: usize) -> Result<usize, EditError> {
        self.check(&(idx..idx))?;
        Ok(self.0.char_to_line(idx))
    }
    fn line_to_char(&self, idx: usize) -> Result<usize, EditError> {
        if idx >= self.len_lines() {
            return Err(EditError::OutOfBounds);
        }
        Ok(self.0.line_to_char(idx))
    }
    fn char_to_byte(&self, idx: CharIndex) -> Result<ByteOffset, EditError> {
        self.check(&(idx.0..idx.0))?;
        Ok(ByteOffset(self.0.char_to_byte(idx.0)))
    }
    fn byte_to_char(&self, idx: ByteOffset) -> Result<CharIndex, EditError> {
        let chunk = self.chunk_at_byte(idx)?;
        if !chunk.text.is_char_boundary(idx.0 - chunk.byte_start) {
            return Err(EditError::OutOfBounds);
        }
        Ok(CharIndex(self.0.byte_to_char(idx.0)))
    }
    fn chunk_at_byte(&self, idx: ByteOffset) -> Result<TextChunk<'_>, EditError> {
        let (text, byte_start, _, _) = self
            .0
            .get_chunk_at_byte(idx.0)
            .ok_or(EditError::OutOfBounds)?;
        Ok(TextChunk { text, byte_start })
    }
    fn visit_chunks(
        &self,
        range: Range<usize>,
        visitor: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), EditError> {
        self.check(&range)?;
        for chunk in self.0.slice(range).chunks() {
            if !visitor(chunk) {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sequential(text: &str) -> (RopeyBuffer, NewlineCounts) {
        (RopeyBuffer(Rope::from_str(text)), NewlineCounts::of(text))
    }

    #[test]
    fn newline_counts_match_a_byte_walk_across_chunks() {
        let walk = |text: &str| {
            let (mut counts, mut previous) = (NewlineCounts::default(), 0u8);
            for byte in text.bytes() {
                counts.cr += usize::from(byte == b'\r');
                counts.lf += usize::from(byte == b'\n');
                counts.pairs += usize::from(previous == b'\r' && byte == b'\n');
                previous = byte;
            }
            counts
        };
        let pieces = ["\r", "\n", "\r\n", "a", "đ", "\n\r", ""];
        let mut seed = 0x1234_5678_9abc_def1_u64;
        for _ in 0..5000 {
            let mut text = String::new();
            let mut cuts = vec![];
            for _ in 0..(seed % 20) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                text.push_str(pieces[(seed % pieces.len() as u64) as usize]);
                if seed.is_multiple_of(4) {
                    cuts.push(text.len());
                }
            }
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            assert_eq!(NewlineCounts::of(&text), walk(&text), "{text:?}");
            // Chunked, as a rope hands its text over.
            let (mut counts, mut previous, mut start) = (NewlineCounts::default(), 0u8, 0);
            for cut in cuts.into_iter().chain([text.len()]) {
                previous = counts.extend(&text[start..cut], previous);
                start = cut;
            }
            assert_eq!(counts, walk(&text), "{text:?}");
        }
        // Pairs that straddle the 255-byte lanes.
        for pad in 250..262 {
            let text = format!("{}\r\n{}\r\r\n\n", "a".repeat(pad), "b".repeat(pad));
            assert_eq!(NewlineCounts::of(&text), walk(&text), "{pad}");
        }
    }

    #[test]
    fn pieces_end_after_a_newline_and_join_back_exactly() {
        let text = "a\r\nb\rc\nđ 👩‍💻\r\n\r\nlast line without newline";
        for parts in 1..12 {
            let pieces = split_at_newlines(text, parts);
            assert_eq!(pieces.concat(), text, "{parts}");
            for piece in &pieces[..pieces.len() - 1] {
                assert!(piece.ends_with('\n'), "{parts}: {piece:?}");
            }
        }
        assert_eq!(
            split_at_newlines("no newline at all", 4),
            ["no newline at all"]
        );
        assert!(split_at_newlines("", 4).is_empty());
    }

    #[test]
    fn parallel_build_matches_a_single_rope_on_a_large_text() {
        let mut text = String::new();
        let lines = ["việt e\u{301} 👩‍💻\r\n", "plain\n", "lone cr\r", "\r\n", "x"];
        let mut i = 0;
        while text.len() < 9 * 1024 * 1024 {
            text.push_str(lines[i % lines.len()]);
            i += 1;
        }
        let (parallel, counts) = RopeyBuffer::build_counted(&text, 4 << 20, 1 << 20, 8);
        let (single, expected) = sequential(&text);
        assert_eq!(parallel.0.len_bytes(), single.0.len_bytes());
        assert_eq!(parallel.0.len_chars(), single.0.len_chars());
        assert_eq!(parallel.0.len_lines(), single.0.len_lines());
        assert_eq!(parallel, single);
        assert_eq!(counts, expected);
    }

    proptest::proptest! {
        #[test]
        fn parallel_build_matches_a_single_rope(
            parts in proptest::collection::vec(
                proptest::prop_oneof![
                    proptest::strategy::Just("\r\n".to_string()),
                    proptest::strategy::Just("\r".to_string()),
                    proptest::strategy::Just("\n".to_string()),
                    proptest::strategy::Just("e\u{301}".to_string()),
                    proptest::strategy::Just("👩‍💻".to_string()),
                    "[a-zđ ]{0,6}",
                ],
                0..80,
            ),
            piece in 1usize..24,
            threads in 2usize..9,
        ) {
            let text = parts.concat();
            let (parallel, counts) = RopeyBuffer::build_counted(&text, 0, piece, threads);
            let (single, expected) = sequential(&text);
            proptest::prop_assert_eq!(parallel.0.to_string(), text.clone());
            proptest::prop_assert_eq!(parallel.0.len_lines(), single.0.len_lines());
            proptest::prop_assert_eq!(parallel.0.len_chars(), single.0.len_chars());
            proptest::prop_assert_eq!(counts, expected);
        }
    }
    use proptest::prelude::*;

    #[test]
    fn checked_ranges_never_panic() {
        let mut b = RopeyBuffer::from("Việt 🐹\r\n");
        assert_eq!(b.len_lines(), 2);
        assert!(b.insert(100, "x").is_err());
        assert!(b.delete(8..100).is_err());
        assert!(b.slice(usize::MAX..usize::MAX).is_err());
        assert!(b.line(10).is_none());
        assert_eq!(b.line(0).unwrap(), "Việt 🐹\r\n");
    }

    proptest! {
        #[test]
        fn edit_matches_string(text in ".{0,100}", insert in ".{0,30}", pos in any::<usize>()) {
            let mut b = RopeyBuffer::from(text.as_str());
            let idx = pos % (text.chars().count() + 1);
            let byte = text.char_indices().nth(idx).map_or(text.len(), |(i,_)| i);
            let mut expected = text.clone();
            expected.insert_str(byte, &insert);
            b.insert(idx, &insert).unwrap();
            prop_assert_eq!(b.text(), expected);
            prop_assert_eq!(b.delete(idx..idx + insert.chars().count()).unwrap(), insert);
            prop_assert_eq!(b.text(), text);
        }
    }
}

/// Immutable, backend-opaque shared content. No caret, layout or Undo history.
#[derive(Debug, Clone)]
pub struct ContentSnapshot(RopeyBuffer);
impl ContentSnapshot {
    pub fn len_bytes(&self) -> usize {
        self.0.len_bytes()
    }
    pub fn len_chars(&self) -> usize {
        self.0.len_chars()
    }
    pub fn len_lines(&self) -> usize {
        self.0.len_lines()
    }
    pub fn text(&self) -> String {
        self.0.text()
    }
    pub fn visit_chunks(&self, visitor: &mut dyn FnMut(&str) -> bool) {
        self.0
            .visit_chunks(0..self.0.len_chars(), visitor)
            .expect("full snapshot range");
    }
}
