//! Parse-error view. It shows the parser message and the location found in it.
//! Below that it shows the highlighted source lines around the error, with the
//! failing line marked and a caret under the column.
use super::{Content, Writer, code_line};
use crate::{i18n::Locale, render::safe, theme::Theme};
use guinea_syntax::{BasicSyntax, Language, LineState};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

/// Source lines shown before and after the failing line.
const BEFORE: usize = 3;
const AFTER: usize = 2;
/// Longer prefixes start the context in an unknown lexer state.
const STATE_SCAN_BYTES: usize = 4 * 1024 * 1024;

/// One-based line and optional one-based column of a parse error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Location {
    pub line: usize,
    pub column: Option<usize>,
}

/// Digits that follow `pattern` in `text`, scanning every occurrence.
fn number_after(text: &str, pattern: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = text[from..].find(pattern) {
        let start = from + at + pattern.len();
        let digits: String = text[start..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if let Ok(value) = digits.parse() {
            return Some(value);
        }
        from = start;
    }
    None
}

/// Location named in a parser message: `line N, column M`, `line N column M`,
/// `at byte N`, `line N:` and JSON Lines `record N`.
pub(super) fn locate(text: &str, error: &str) -> Option<Location> {
    let head = error.lines().next().unwrap_or_default();
    let column = number_after(head, "column ").map(|c| c.max(1));
    if let Some(record) = number_after(head, "record ") {
        // JSON Lines records are numbered by their source line.
        return Some(Location {
            line: record.max(1),
            column,
        });
    }
    if let Some(byte) = number_after(head, "at byte ") {
        let mut byte = byte.min(text.len());
        while !text.is_char_boundary(byte) {
            byte -= 1;
        }
        let before = &text[..byte];
        let line = before.matches('\n').count() + 1;
        let start = before.rfind('\n').map_or(0, |at| at + 1);
        return Some(Location {
            line,
            column: Some(before[start..].chars().count() + 1),
        });
    }
    let line = number_after(head, "line ")?;
    Some(Location {
        line: line.max(1),
        column,
    })
}

/// Lines of a parser message that are not its own source excerpt
/// (`  |`, `3 | …`, ` --> <input>:2:3`).
fn message_lines(error: &str) -> impl Iterator<Item = &str> {
    error.lines().filter(|line| {
        let trimmed = line.trim_start();
        let numbered = trimmed
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with(" |");
        !(trimmed.is_empty()
            || trimmed.starts_with('|')
            || trimmed.starts_with("-->")
            || (numbered && trimmed.starts_with(|c: char| c.is_ascii_digit())))
    })
}

/// Display cells of `prefix` with tabs expanded to 4-cell stops.
fn cells(prefix: &str) -> usize {
    let mut cell = 0;
    for grapheme in unicode_segmentation::UnicodeSegmentation::graphemes(prefix, true) {
        cell += guinea_core::coordinates::display_grapheme(grapheme, cell, 4).1;
    }
    cell
}

pub(super) fn error_content(
    text: &str,
    language: Language,
    error: &str,
    width: usize,
    theme: Theme,
    locale: Locale,
) -> Content {
    let mut writer = Writer::new(width, locale);
    let danger = Style::default().fg(theme.danger);
    let mut lines = message_lines(error);
    if let Some(head) = lines.next() {
        writer.push(
            &format!("⚠ {}", safe(head)),
            danger.add_modifier(Modifier::BOLD),
        );
        writer.newline();
    }
    for detail in lines.take(6) {
        writer.push(&format!("  {}", safe(detail.trim())), danger);
        writer.newline();
    }
    let location = locate(text, error).filter(|at| at.line <= text.lines().count().max(1));
    if let Some(at) = location {
        writer.blank();
        let place = match (at.column, locale) {
            (Some(column), Locale::Vi) => format!("Dòng {}, cột {column}", at.line),
            (Some(column), _) => format!("Line {}, column {column}", at.line),
            (None, Locale::Vi) => format!("Dòng {}", at.line),
            (None, _) => format!("Line {}", at.line),
        };
        writer.push(&place, Style::default().fg(theme.warm));
        writer.newline();
        writer.blank();
        context(&mut writer, text, language, at, theme);
    }
    writer.blank();
    writer.push(
        &locale.tr("Source is unchanged; fix the marked line to refresh the review."),
        Style::default().fg(theme.muted),
    );
    writer.newline();
    Content {
        appendix: 0,
        lines: writer.finish(),
        outline: vec![],
        stats: None,
        grid: None,
        source_map: vec![],
    }
}

/// Highlighted source lines around `at`, the failing one marked.
fn context(writer: &mut Writer, text: &str, language: Language, at: Location, theme: Theme) {
    let first = at.line.saturating_sub(BEFORE).max(1);
    let last = at.line + AFTER;
    let digits = last.to_string().len();
    let gutter = Style::default().fg(theme.muted);
    let mark = Style::default()
        .fg(theme.danger)
        .add_modifier(Modifier::BOLD);
    let mut state = LineState::Normal;
    let mut scanned = 0;
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        if number < first {
            // Carry multi-line lexer state up to the excerpt (bounded).
            scanned += raw.len();
            state = if scanned <= STATE_SCAN_BYTES && LineState::tracked(language) {
                BasicSyntax.end_state(language, raw, state)
            } else {
                LineState::Normal
            };
            continue;
        }
        if number > last || writer.full() {
            break;
        }
        let failing = number == at.line;
        let marker = if failing { "▶" } else { " " };
        writer.push(
            &format!("{marker} {number:>digits$} │ "),
            if failing { mark } else { gutter },
        );
        state = code_line(writer, raw, language, theme, state);
        if failing && let Some(column) = at.column {
            let prefix: String = raw.chars().take(column - 1).collect();
            let pad = " ".repeat(digits + 2);
            let caret = format!("{pad} │ {}^", " ".repeat(cells(&prefix)));
            writer.row(Line::from(vec![Span::styled(caret, mark)]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(content: &Content) -> String {
        content
            .lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn locates_parser_messages() {
        let text = "a\nbb\nccc\n";
        let at = |line, column| Some(Location { line, column });
        assert_eq!(
            locate(text, "JSON: expected ident at line 2 column 1"),
            at(2, Some(1))
        );
        assert_eq!(
            locate(
                text,
                "TOML: TOML parse error at line 3, column 2\n  |\n3 | ccc"
            ),
            at(3, Some(2))
        );
        assert_eq!(
            locate(
                text,
                "JSON record 3: key must be a string at line 1 column 2"
            ),
            at(3, Some(2))
        );
        assert_eq!(locate(text, "XML at byte 4: ill-formed"), at(2, Some(3)));
        assert_eq!(locate(text, "INI line 2: unclosed section"), at(2, None));
        // Column 0 (end of input in serde_json) still points at a cell.
        assert_eq!(locate(text, "at line 1 column 0"), at(1, Some(1)));
        assert_eq!(
            locate(text, "XML: expected one complete root element"),
            None
        );
        // A byte past the end or inside a scalar stays on a boundary.
        assert_eq!(locate("é", "at byte 1: x"), at(1, Some(1)));
    }

    #[test]
    fn drops_the_parsers_own_excerpt() {
        let error = "YAML: error: line 2 column 3: bad\n --> <input>:2:3\n  |\n1 | a: 1\n2 |  b: 2\n  |   ^ bad\ninvalid string";
        let kept: Vec<&str> = message_lines(error).collect();
        assert_eq!(
            kept,
            ["YAML: error: line 2 column 3: bad", "invalid string"]
        );
    }

    #[test]
    fn shows_highlighted_context_with_a_caret_in_both_languages() {
        let text = "[a]\nx = 1\ny = \nz = \"Việt\"\n";
        let error = "TOML: TOML parse error at line 3, column 5\n  |\n3 | y = \n  |     ^\ninvalid string\nexpected `\"`, `'`\n";
        for (locale, place) in [
            (Locale::En, "Line 3, column 5"),
            (Locale::Vi, "Dòng 3, cột 5"),
        ] {
            for width in [80, 30] {
                let content = error_content(
                    text,
                    Language::Toml,
                    error,
                    width,
                    Theme::new(false),
                    locale,
                );
                let rendered = plain(&content);
                assert!(rendered.contains(place), "{rendered}");
                assert!(rendered.contains("▶ 3 │ y ="), "{rendered}");
                assert!(rendered.contains("   │     ^"), "{rendered}");
                assert!(rendered.contains("  4 │ z = \"Việt\""), "{rendered}");
                assert!(rendered.contains("invalid string"));
                assert!(
                    !rendered.contains("3 | y"),
                    "parser excerpt kept: {rendered}"
                );
                // The key on a context line keeps its key colour.
                let theme = Theme::new(false);
                assert!(content.lines.iter().any(|line| {
                    line.spans
                        .iter()
                        .any(|span| span.content == "x" && span.style.fg == Some(theme.key))
                }));
            }
        }
    }

    #[test]
    fn caret_counts_wide_characters_and_tabs() {
        let text = "{\n\t\"tên\": tru\n}";
        let content = error_content(
            text,
            Language::Json,
            "JSON: expected ident at line 2 column 9",
            80,
            Theme::new(false),
            Locale::En,
        );
        // A tab (4 cells), `"tên": ` (7 cells) puts column 9 at cell 11.
        let rendered = plain(&content);
        assert!(
            rendered.contains(&format!("   │ {}^", " ".repeat(11))),
            "{rendered}"
        );
    }

    #[test]
    fn messages_without_a_location_still_render() {
        let content = error_content(
            "<a>",
            Language::Xml,
            "XML: expected one complete root element",
            9,
            Theme::new(true),
            Locale::Vi,
        );
        let rendered = plain(&content);
        assert!(rendered.contains("XML"));
        assert!(!rendered.contains('▶'));
    }
}
