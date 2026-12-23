//! Markdown that is still arriving (a streaming AI answer), made steady: the
//! part of the text whose look is settled, with the inline marks it leaves
//! open closed. Rendering a longer text then adds rows at the end and leaves
//! the rows above as they are, instead of showing `**bold` first and bold
//! text a moment later, or a table's header line as a paragraph.

/// The most characters an unfinished word, link text or tag is held back:
/// past that it is shown as it is, so nothing stays hidden for long.
const HOLD: usize = 120;

/// The settled part of `text`, ready to render.
pub(super) fn settled(text: &str) -> String {
    // The start of the last block, and the code fence it is in.
    let mut fence: Option<(u8, usize)> = None;
    let mut block = 0;
    let mut start = 0;
    let mut last = 0;
    while let Some(at) = text[start..].find('\n') {
        let end = start + at + 1;
        let line = text[start..end].trim();
        match (fence, fence_mark(line)) {
            (Some((mark, count)), Some((m, n))) if m == mark && n >= count && line.len() == n => {
                fence = None;
                block = end;
            }
            (Some(_), _) => {}
            (None, Some(mark)) => fence = Some(mark),
            (None, None) if line.is_empty() => block = end,
            (None, None) => {}
        }
        start = end;
        last = end;
    }
    let tail = text[last..].trim_start();
    if let Some((mark, _)) = fence {
        // Code shows as it arrives; its closing fence only once complete.
        let closing = !tail.is_empty() && tail.bytes().all(|b| b == mark);
        return text[..if closing { last } else { text.len() }].to_string();
    }
    if fence_mark(tail).is_some() || matches!(tail, "`" | "``" | "~" | "~~") {
        return text[..last].to_string();
    }
    let mut cut = text.len();
    if tail.starts_with('|') {
        cut = last;
    } else {
        // Word by word: a word still growing would jump to the next row
        // when it no longer fits.
        let word = text[last..]
            .rfind(char::is_whitespace)
            .map_or(last, |at| last + at + 1);
        let held = &text[word..];
        if held.chars().count() <= HOLD / 3 && !held.chars().any(wide) {
            cut = word;
        }
        if text[last..cut].chars().all(marker) {
            cut = last;
        }
    }
    let shown = &text[..cut];
    // A table is one only from its `|---|` line on.
    let rows = shown[block.min(cut)..]
        .lines()
        .rev()
        .take_while(|line| line.trim_start().starts_with('|'))
        .count();
    if rows > 0 {
        return if rows == 1 {
            let trimmed = shown.trim_end();
            trimmed[..trimmed.rfind('\n').map_or(0, |at| at + 1)].to_string()
        } else {
            shown.to_string()
        };
    }
    // Inline marks never reach past their own list item, heading or block.
    let mut from = block.min(cut);
    let mut at = from;
    for line in shown[from..].split_inclusive('\n') {
        if item(line) {
            from = at;
        }
        at += line.len();
    }
    let (keep, closing) = inline(&shown[from..]);
    let kept = shown[..from + keep].trim_end();
    format!("{kept}{closing}")
}

/// A code fence at the start of `line`: its character and length.
fn fence_mark(line: &str) -> Option<(u8, usize)> {
    let mark = *line.as_bytes().first()?;
    if !matches!(mark, b'`' | b'~') {
        return None;
    }
    let count = line.bytes().take_while(|b| *b == mark).count();
    (count >= 3).then_some((mark, count))
}

/// East Asian text has no spaces between words.
fn wide(ch: char) -> bool {
    unicode_width::UnicodeWidthChar::width(ch) == Some(2)
}

/// Characters a line may start with before its text decides what it is.
fn marker(ch: char) -> bool {
    ch.is_whitespace() || ch.is_ascii_digit() || "#-*+>=_.)([]xX".contains(ch)
}

/// Whether `line` starts a list item, a heading or a quote.
fn item(line: &str) -> bool {
    let line = line.trim_start();
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    line.starts_with(['#', '>'])
        || ["- ", "* ", "+ "].iter().any(|mark| line.starts_with(mark))
        || (digits > 0 && line[digits..].starts_with(['.', ')']))
}

/// How much of a paragraph to show, and what closes the marks open there.
fn inline(text: &str) -> (usize, String) {
    let bytes = text.as_bytes();
    let run = |at: usize| bytes[at..].iter().take_while(|b| **b == bytes[at]).count();
    let short = |at: usize| text[at..].chars().count() <= HOLD;
    let mut open: Vec<(char, usize)> = Vec::new();
    let close = |open: &[(char, usize)]| {
        open.iter()
            .rev()
            .map(|(mark, count)| mark.to_string().repeat(*count))
            .collect::<String>()
    };
    let mut at = 0;
    while at < text.len() {
        match bytes[at] {
            b'\\' => {
                at += 1;
                at += text[at..].chars().next().map_or(0, char::len_utf8);
            }
            b'`' => {
                let count = run(at);
                let mut end = at + count;
                loop {
                    let Some(next) = text[end..].find('`').map(|n| end + n) else {
                        // Code still arriving: closed here, or left out
                        // while it is empty.
                        if text[at + count..].trim().is_empty() {
                            return (at, close(&open));
                        }
                        return (text.len(), "`".repeat(count) + &close(&open));
                    };
                    end = next + run(next);
                    if end - next == count {
                        break;
                    }
                }
                at = end;
            }
            b'[' => {
                let image = at > 0 && bytes[at - 1] == b'!';
                let from = at - usize::from(image);
                if !text[at..].contains(']') && short(at) {
                    return (from, close(&open));
                }
                at += 1;
            }
            b']' if bytes.get(at + 1) == Some(&b'(') => {
                match text[at..].find(')') {
                    Some(end) => at += end + 1,
                    None => {
                        // The address is still arriving: the link waits.
                        let from = text[..at].rfind('[').unwrap_or(at);
                        let image = from > 0 && bytes[from - 1] == b'!';
                        return (from - usize::from(image), close(&open));
                    }
                }
            }
            b'<' => {
                let tag = bytes
                    .get(at + 1)
                    .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!'));
                if tag && !text[at..].contains('>') && short(at) {
                    return (at, close(&open));
                }
                at += 1;
            }
            mark @ (b'*' | b'_' | b'~') => {
                let count = run(at);
                let before = text[..at].chars().next_back();
                let after = text[at + count..].chars().next();
                let space = |ch: Option<char>| ch.is_none_or(char::is_whitespace);
                let word = |ch: Option<char>| ch.is_some_and(char::is_alphanumeric);
                let opens = !space(after) && !(mark == b'_' && word(before));
                let closes = !space(before) && !(mark == b'_' && word(after));
                let mark = mark as char;
                let mut left = count;
                while closes
                    && left > 0
                    && let Some((_, n)) = open.last_mut().filter(|(m, _)| *m == mark)
                {
                    let used = left.min(*n);
                    left -= used;
                    *n -= used;
                    if *n == 0 {
                        open.pop();
                    }
                }
                if left > 0 && after.is_none() {
                    // Nothing follows it yet: it waits for its word.
                    return (at, close(&open));
                }
                if left > 0 && opens && !(mark == '~' && left == 1) {
                    open.push((mark, left));
                }
                at += count;
            }
            _ => at += text[at..].chars().next().map_or(1, char::len_utf8),
        }
    }
    (text.len(), close(&open))
}

#[cfg(test)]
mod tests {
    use super::settled;

    #[test]
    fn unfinished_marks_wait_or_are_closed() {
        for (text, shown) in [
            ("", ""),
            ("Xin", ""),
            ("Xin chào ", "Xin chào"),
            ("Xin chào bạ", "Xin chào"),
            ("Một **đậm vừa ", "Một **đậm vừa**"),
            ("Một **đậm** vừa ", "Một **đậm** vừa"),
            ("2 ** 3 bằng ", "2 ** 3 bằng"),
            ("**Cách *hai ba ", "**Cách *hai ba***"),
            ("Chạy `cargo test ", "Chạy `cargo test`"),
            ("Chạy ` ", "Chạy"),
            ("5 * 3 bằng ", "5 * 3 bằng"),
            ("tên snake_case_x là ", "tên snake_case_x là"),
            ("Xem [trang chủ ", "Xem"),
            ("Xem [trang chủ](https://a b ", "Xem"),
            (
                "Xem [trang](https://a_b) nhé ",
                "Xem [trang](https://a_b) nhé",
            ),
            ("Ảnh ![mô tả ", "Ảnh"),
            ("dòng <br ", "dòng"),
            ("nếu a < b thì ", "nếu a < b thì"),
            ("Đoạn.\n\n#", "Đoạn."),
            ("Đoạn.\n\n## ", "Đoạn."),
            ("Đoạn.\n\n## Tiêu đề ", "Đoạn.\n\n## Tiêu đề"),
            ("- một\n- ", "- một"),
            ("- **một\n- hai ba ", "- **một\n- hai ba"),
            ("1. một\n2", "1. một"),
            ("漢字かな", "漢字かな"),
        ] {
            assert_eq!(settled(text).trim_end(), shown, "{text:?}");
        }
    }

    #[test]
    fn tables_and_fences_show_from_the_line_that_makes_them() {
        for (text, shown) in [
            ("a\n\n| x | y |", "a"),
            ("a\n\n| x | y |\n", "a"),
            ("a\n\n| x | y |\n|---", "a"),
            ("a\n\n| x | y |\n|---|---|\n", "a\n\n| x | y |\n|---|---|"),
            (
                "a\n\n| x | y |\n|---|---|\n| 1 ",
                "a\n\n| x | y |\n|---|---|",
            ),
            ("a\n\n``", "a"),
            ("a\n\n```ru", "a"),
            ("a\n\n```rust\nlet **x", "a\n\n```rust\nlet **x"),
            ("a\n\n```rust\nx\n``", "a\n\n```rust\nx"),
            ("```\n| x |\n```\n\n**b c ", "```\n| x |\n```\n\n**b c**"),
        ] {
            assert_eq!(settled(text).trim_end(), shown, "{text:?}");
        }
    }

    #[test]
    fn every_prefix_is_cut_on_a_character_and_the_whole_text_loses_only_its_last_word() {
        let text = "# Tiêu đề 👩‍💻\n\n- **đậm** `mã` [liên kết](https://a.b)\n\n\
            | a | b |\n|---|---|\n| 1 | 漢 |\n\n```py\nprint('x')\n```\n\n> trích *dẫn* \\* ~~bỏ~~ xong ";
        for (at, _) in text.char_indices() {
            settled(&text[..at]);
        }
        assert_eq!(settled(text), text.trim_end());
    }
}
