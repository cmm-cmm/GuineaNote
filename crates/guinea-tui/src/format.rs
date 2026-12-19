//! Format the document or the selection in place: JSON (also JSON with
//! comments and JSON5) pretty-printed or minified, SQL laid out clause by
//! clause.
//!
//! Formatting only changes whitespace between tokens. Every result is
//! checked by lexing it again: the tokens (strings, numbers, names,
//! comments, punctuation) must come out exactly as they went in, or the text
//! is left alone. So a duplicate key, a big number, an escape or a comment
//! survives byte for byte.

use guinea_syntax::Language;

/// Why the text was not formatted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Problem {
    /// The language has no formatter.
    Unsupported,
    /// Minify would join a `//` comment with the code after it.
    LineComments,
    /// Syntax error at a 1-based line and column.
    Invalid {
        line: usize,
        column: usize,
        what: &'static str,
    },
    /// The result would not keep every token (an internal safety net).
    Unsafe,
}

/// Which formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Pretty,
    Minify,
}

/// Formatters by language.
pub(crate) fn supports(language: Language, mode: Mode) -> bool {
    match mode {
        Mode::Pretty => json_like(language) || language == Language::Sql,
        Mode::Minify => json_like(language),
    }
}

fn json_like(language: Language) -> bool {
    matches!(
        language,
        Language::Json | Language::Json5 | Language::Notebook
    )
}

/// `text` formatted, with `\n` line breaks and no trailing line break.
/// `None` when it is already formatted that way.
pub(crate) fn format(
    language: Language,
    text: &str,
    indent: &str,
    mode: Mode,
) -> Result<Option<String>, Problem> {
    let formatted = if json_like(language) {
        json(text, indent, mode)?
    } else if language == Language::Sql && mode == Mode::Pretty {
        crate::review::format_sql(text)?
    } else {
        return Err(Problem::Unsupported);
    };
    if formatted == text.trim_matches(|c: char| c.is_whitespace()) {
        return Ok(None);
    }
    Ok(Some(formatted))
}

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Open,
    Close,
    Colon,
    Comma,
    /// String, number, `true` / `false` / `null`, or a JSON5 bare name.
    Scalar,
    LineComment,
    BlockComment,
}

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    /// A line break separates it from the previous token.
    line_start: bool,
    /// Byte offset in the text.
    at: usize,
}

/// A syntax error at byte `at`; line and column are worked out only here,
/// so lexing a long one-line file stays linear.
fn invalid(text: &str, at: usize, what: &'static str) -> Problem {
    let before = &text[..at];
    let line = before.matches('\n').count();
    let column = before
        .rfind('\n')
        .map_or(before, |n| &before[n + 1..])
        .chars()
        .count();
    Problem::Invalid {
        line: line + 1,
        column: column + 1,
        what,
    }
}

fn lex(text: &str) -> Result<Vec<Token<'_>>, Problem> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::with_capacity(text.len() / 4);
    let mut i = 0;
    let mut line_start = true;
    // A UTF-8 BOM is not part of the text here, but skip a stray one.
    if text.starts_with('\u{feff}') {
        i = 3;
    }
    while i < bytes.len() {
        let b = bytes[i];
        let start = i;
        let kind = match b {
            b'\n' => {
                i += 1;
                line_start = true;
                continue;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                continue;
            }
            b'{' | b'[' => {
                i += 1;
                Kind::Open
            }
            b'}' | b']' => {
                i += 1;
                Kind::Close
            }
            b':' => {
                i += 1;
                Kind::Colon
            }
            b',' => {
                i += 1;
                Kind::Comma
            }
            b'"' | b'\'' => {
                i += 1;
                loop {
                    match bytes.get(i) {
                        None | Some(b'\n') => {
                            return Err(invalid(text, start, "unterminated string"));
                        }
                        Some(b'\\') => i += 2,
                        Some(&q) if q == b => {
                            i += 1;
                            break;
                        }
                        Some(_) => i += 1,
                    }
                }
                Kind::Scalar
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                // Keep a `\r` of a CRLF line out of the comment.
                if i > start && bytes[i - 1] == b'\r' {
                    tokens.push(Token {
                        kind: Kind::LineComment,
                        text: &text[start..i - 1],
                        line_start,
                        at: start,
                    });
                    line_start = false;
                    continue;
                }
                Kind::LineComment
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let Some(end) = text[i + 2..].find("*/") else {
                    return Err(invalid(text, start, "unterminated comment"));
                };
                i += 2 + end + 2;
                Kind::BlockComment
            }
            _ if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'+' | b'.' | b'_' | b'$') => {
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric()
                        || matches!(bytes[i], b'-' | b'+' | b'.' | b'_' | b'$'))
                {
                    i += 1;
                }
                Kind::Scalar
            }
            _ => return Err(invalid(text, start, "unexpected character")),
        };
        tokens.push(Token {
            kind,
            text: &text[start..i],
            line_start,
            at: start,
        });
        line_start = false;
    }
    Ok(tokens)
}

/// Check the structure: values, keys, colons and commas where they belong.
/// Trailing commas (JSON5, JSON with comments) are accepted.
fn check(text: &str, tokens: &[Token<'_>]) -> Result<(), Problem> {
    #[derive(PartialEq)]
    enum Want {
        Value,
        /// A key or the close of an object.
        Key,
        Colon,
        /// A comma or the close of the container.
        After,
    }
    let mut stack: Vec<u8> = Vec::new();
    let mut want = Want::Value;
    let mut done = false;
    for t in tokens {
        if matches!(t.kind, Kind::LineComment | Kind::BlockComment) {
            continue;
        }
        let fail = |what| Err(invalid(text, t.at, what));
        if done {
            return fail("text after the end of the value");
        }
        match t.kind {
            Kind::Open => {
                if want != Want::Value {
                    return fail("unexpected bracket");
                }
                let brace = t.text == "{";
                stack.push(t.text.as_bytes()[0]);
                want = if brace { Want::Key } else { Want::Value };
                // An empty array: `]` may follow at once (handled below).
            }
            Kind::Close => {
                let Some(&open) = stack.last() else {
                    return fail("unmatched closing bracket");
                };
                let matches = (open == b'{' && t.text == "}") || (open == b'[' && t.text == "]");
                if !matches {
                    return fail("mismatched bracket");
                }
                // `]` after `[` or `,` (trailing comma), `}` after `{` or `,`.
                let allowed = want == Want::After
                    || (open == b'{' && want == Want::Key)
                    || (open == b'[' && want == Want::Value);
                if !allowed {
                    return fail("missing value");
                }
                stack.pop();
                want = Want::After;
                done = stack.is_empty();
            }
            Kind::Colon => {
                if want != Want::Colon {
                    return fail("unexpected colon");
                }
                want = Want::Value;
            }
            Kind::Comma => {
                if want != Want::After || stack.is_empty() {
                    return fail("unexpected comma");
                }
                want = if stack.last() == Some(&b'{') {
                    Want::Key
                } else {
                    Want::Value
                };
            }
            Kind::Scalar => match want {
                Want::Value => {
                    want = Want::After;
                    done = stack.is_empty();
                }
                Want::Key => want = Want::Colon,
                Want::Colon => return fail("missing colon"),
                Want::After => return fail("missing comma"),
            },
            Kind::LineComment | Kind::BlockComment => {}
        }
    }
    if let Some(last) = tokens.last()
        && !stack.is_empty()
    {
        return Err(invalid(text, last.at, "missing closing bracket"));
    }
    Ok(())
}

fn json(text: &str, indent: &str, mode: Mode) -> Result<String, Problem> {
    let tokens = lex(text)?;
    check(text, &tokens)?;
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    match mode {
        Mode::Minify => {
            for t in &tokens {
                match t.kind {
                    Kind::LineComment => return Err(Problem::LineComments),
                    Kind::Colon => out.push(':'),
                    _ => out.push_str(t.text),
                }
            }
        }
        Mode::Pretty => pretty(&tokens, indent, &mut out),
    }
    // The safety net: the same tokens, in the same order.
    let again = lex(&out).map_err(|_| Problem::Unsafe)?;
    if again.len() != tokens.len() || again.iter().zip(&tokens).any(|(a, b)| a.text != b.text) {
        return Err(Problem::Unsafe);
    }
    Ok(out)
}

fn pretty(tokens: &[Token<'_>], indent: &str, out: &mut String) {
    let mut depth = 0usize;
    // A line break (and indentation) is due before the next token.
    let mut wrap = false;
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str(indent);
        }
    };
    for (i, t) in tokens.iter().enumerate() {
        let comment = matches!(t.kind, Kind::LineComment | Kind::BlockComment);
        // A comment on the same source line as the token before it stays
        // at the end of that line.
        if comment && !t.line_start && !out.is_empty() {
            out.push(' ');
            out.push_str(t.text);
            if t.kind == Kind::LineComment {
                wrap = true;
            }
            continue;
        }
        if t.kind == Kind::Close {
            depth = depth.saturating_sub(1);
            // `{}` and `[]` stay on one line.
            wrap = tokens[..i].last().is_none_or(|p| p.kind != Kind::Open);
        }
        if (wrap || comment) && !out.is_empty() {
            newline(out, depth);
        }
        wrap = false;
        match t.kind {
            Kind::Open => {
                out.push_str(t.text);
                depth += 1;
                wrap = true;
            }
            Kind::Comma => {
                out.push(',');
                wrap = true;
            }
            Kind::Colon => out.push_str(": "),
            _ => out.push_str(t.text),
        }
        if comment {
            wrap = true;
        }
    }
}

/// Map a caret through a whitespace-only change: the caret sits after the
/// same number of non-whitespace characters as before.
pub(crate) fn map_caret(before: &str, caret: usize, after: &str) -> usize {
    let seen = before
        .chars()
        .take(caret)
        .filter(|c| !c.is_whitespace())
        .count();
    if seen == 0 {
        return 0;
    }
    let mut count = 0;
    for (index, c) in after.chars().enumerate() {
        if !c.is_whitespace() {
            count += 1;
            if count == seen {
                return index + 1;
            }
        }
    }
    after.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pretty_json(text: &str) -> String {
        json(text, "  ", Mode::Pretty).unwrap()
    }

    #[test]
    fn json_pretty_keeps_every_token_and_empty_containers_compact() {
        let text = r#"{"b":1,"a":[1,2,{"x":null}],"e":{},"l":[],"n":12345678901234567890.50,"s":"a\"b","b":2}"#;
        assert_eq!(
            pretty_json(text),
            "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2,\n    {\n      \"x\": null\n    }\n  ],\n  \"e\": {},\n  \"l\": [],\n  \"n\": 12345678901234567890.50,\n  \"s\": \"a\\\"b\",\n  \"b\": 2\n}"
        );
        assert_eq!(json(&pretty_json(text), "", Mode::Minify).unwrap(), text);
    }

    #[test]
    fn comments_stay_where_they_were() {
        let text = "{\n// lead\n\"a\": 1, // trailing\n/* block */ \"b\": [ ] }";
        assert_eq!(
            pretty_json(text),
            "{\n  // lead\n  \"a\": 1, // trailing\n  /* block */\n  \"b\": []\n}"
        );
        assert_eq!(json(text, "", Mode::Minify), Err(Problem::LineComments));
    }

    #[test]
    fn json5_and_trailing_commas() {
        assert_eq!(
            pretty_json("{a: 'x', b: [1,2,],}"),
            "{\n  a: 'x',\n  b: [\n    1,\n    2,\n  ],\n}"
        );
    }

    #[test]
    fn errors_name_the_line_and_column() {
        assert_eq!(
            json("{\n  \"a\": 1\n  \"b\": 2\n}", "  ", Mode::Pretty),
            Err(Problem::Invalid {
                line: 3,
                column: 3,
                what: "missing comma"
            })
        );
        assert!(matches!(
            json("[1, 2", "  ", Mode::Pretty),
            Err(Problem::Invalid {
                what: "missing closing bracket",
                ..
            })
        ));
        assert!(matches!(
            json("{\"a\": \"x}", "  ", Mode::Pretty),
            Err(Problem::Invalid {
                what: "unterminated string",
                ..
            })
        ));
        assert!(matches!(
            json("{} {}", "  ", Mode::Pretty),
            Err(Problem::Invalid { .. })
        ));
    }

    #[test]
    fn caret_follows_the_same_text() {
        let before = "{\"a\":1,\"b\":2}";
        let after = "{\n  \"a\": 1,\n  \"b\": 2\n}";
        // After `"b"`.
        let caret = before.find(":2").unwrap();
        assert_eq!(
            &after[..map_caret(before, caret, after)],
            "{\n  \"a\": 1,\n  \"b\""
        );
        assert_eq!(map_caret(before, 0, after), 0);
    }
}
