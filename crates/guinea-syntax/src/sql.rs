//! SQL and Dockerfile lexers.
//!
//! SQL: case-insensitive keywords, data types, functions, `NULL`/`TRUE`/
//! `FALSE`, strings with `''` escapes and `N'…'` / `E'…'` prefixes, quoted
//! identifiers (`"…"`, `` `…` ``, `[…]`) and qualified column names,
//! parameters (`:name`, `@var`, `$1`, `?`), operators, `--` / `#` line
//! comments and `/* … */` block comments across lines.
//!
//! Dockerfile: instructions, `AS` stages, `--flag=value` options,
//! `KEY=value` pairs (ENV, ARG, LABEL), `${VAR}` / `$VAR` references, exec
//! form arrays, parser directives and backslash continuations across lines.
use crate::{
    LineState, TokenKind,
    data::{Out, close_quote, is_ws, references, skip_ws, starts_with, string_body, word},
};

const KEYWORDS: &[&str] = &[
    "add",
    "after",
    "all",
    "alter",
    "analyze",
    "and",
    "any",
    "as",
    "asc",
    "auto_increment",
    "before",
    "begin",
    "between",
    "by",
    "cascade",
    "case",
    "check",
    "collate",
    "column",
    "comment",
    "commit",
    "conflict",
    "constraint",
    "create",
    "cross",
    "current",
    "database",
    "declare",
    "default",
    "delete",
    "desc",
    "distinct",
    "do",
    "drop",
    "each",
    "else",
    "end",
    "engine",
    "escape",
    "except",
    "execute",
    "exists",
    "explain",
    "fetch",
    "first",
    "following",
    "for",
    "foreign",
    "from",
    "full",
    "function",
    "go",
    "grant",
    "group",
    "having",
    "identity",
    "if",
    "ilike",
    "in",
    "index",
    "inner",
    "insert",
    "intersect",
    "into",
    "is",
    "join",
    "key",
    "language",
    "lateral",
    "left",
    "like",
    "limit",
    "materialized",
    "merge",
    "natural",
    "next",
    "not",
    "nothing",
    "offset",
    "on",
    "only",
    "or",
    "order",
    "outer",
    "over",
    "partition",
    "preceding",
    "primary",
    "procedure",
    "range",
    "recursive",
    "references",
    "rename",
    "replace",
    "restrict",
    "return",
    "returning",
    "returns",
    "revoke",
    "right",
    "rollback",
    "row",
    "rows",
    "schema",
    "select",
    "sequence",
    "set",
    "show",
    "similar",
    "some",
    "table",
    "temp",
    "temporary",
    "then",
    "to",
    "top",
    "transaction",
    "trigger",
    "truncate",
    "unbounded",
    "union",
    "unique",
    "update",
    "use",
    "using",
    "vacuum",
    "values",
    "view",
    "when",
    "where",
    "window",
    "with",
];

const TYPES: &[&str] = &[
    "bigint",
    "bigserial",
    "binary",
    "bit",
    "blob",
    "bool",
    "boolean",
    "bytea",
    "char",
    "character",
    "date",
    "datetime",
    "datetime2",
    "decimal",
    "double",
    "float",
    "int",
    "int2",
    "int4",
    "int8",
    "integer",
    "interval",
    "json",
    "jsonb",
    "money",
    "nchar",
    "numeric",
    "nvarchar",
    "real",
    "serial",
    "smallint",
    "text",
    "time",
    "timestamp",
    "timestamptz",
    "tinyint",
    "uuid",
    "varbinary",
    "varchar",
    "xml",
];

const CONSTANTS: &[&str] = &["null", "true", "false", "unknown"];

/// Keywords that are also common function names when a `(` follows.
const CALLABLE: &[&str] = &["if", "replace", "left", "right", "insert"];

fn ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

pub(crate) fn sql(chars: &[char], state: LineState, out: &mut Out) -> LineState {
    let mut i = 0;
    if state == LineState::BlockComment {
        match (0..chars.len()).find(|&j| starts_with(chars, j, "*/")) {
            Some(end) => {
                out.push(0..end + 2, TokenKind::Comment);
                i = end + 2;
            }
            None => {
                out.push(0..chars.len(), TokenKind::Comment);
                return state;
            }
        }
    }
    let mut after_dot = false;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if is_ws(c) {
            i += 1;
            continue;
        }
        let dot = after_dot;
        after_dot = false;
        if (c == '-' && next == Some('-'))
            || (c == '#'
                && next.is_none_or(|n| is_ws(n) || n == '#')
                && (i == 0 || is_ws(chars[i - 1])))
        {
            out.push(i..chars.len(), TokenKind::Comment);
            return LineState::Normal;
        }
        if c == '/' && next == Some('*') {
            match (i + 2..chars.len()).find(|&j| starts_with(chars, j, "*/")) {
                Some(end) => {
                    out.push(i..end + 2, TokenKind::Comment);
                    i = end + 2;
                    continue;
                }
                None => {
                    out.push(i..chars.len(), TokenKind::Comment);
                    return LineState::BlockComment;
                }
            }
        }
        if c == '\'' {
            i = sql_string(chars, i, i, false, out);
            continue;
        }
        if matches!(c, '"' | '`' | '[') {
            let close = if c == '[' { ']' } else { c };
            let end = close_quote(chars, i + 1, close, false).unwrap_or(chars.len());
            out.push(i..end, TokenKind::Property);
            i = end;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && next.is_some_and(|n| n.is_ascii_digit())) {
            let mut end = i;
            while end < chars.len()
                && (chars[end].is_ascii_alphanumeric() || chars[end] == '.' || chars[end] == '_')
            {
                end += 1;
            }
            out.push(i..end, TokenKind::Number);
            i = end;
            continue;
        }
        if ident_start(c) {
            let mut end = i;
            while end < chars.len() && ident_char(chars[end]) {
                end += 1;
            }
            let text = word(chars, i..end).to_ascii_lowercase();
            // N'…', E'…', X'…', B'…' string prefixes.
            if chars.get(end) == Some(&'\'') && matches!(text.as_str(), "n" | "e" | "x" | "b") {
                i = sql_string(chars, i, end, text == "e", out);
                continue;
            }
            let call = chars.get(end) == Some(&'(');
            let kind = if dot {
                Some(TokenKind::Property)
            } else if TYPES.contains(&text.as_str()) {
                Some(TokenKind::Type)
            } else if CONSTANTS.contains(&text.as_str()) {
                Some(TokenKind::Constant)
            } else if KEYWORDS.contains(&text.as_str()) {
                Some(if call && CALLABLE.contains(&text.as_str()) {
                    TokenKind::Function
                } else {
                    TokenKind::Keyword
                })
            } else if call {
                Some(TokenKind::Function)
            } else {
                None
            };
            if let Some(kind) = kind {
                out.push(i..end, kind);
            }
            i = end;
            continue;
        }
        // Parameters and variables: :name, @var, @@global, $1, ?
        if (c == ':' && next.is_some_and(ident_start) && (i == 0 || chars[i - 1] != ':'))
            || c == '@'
            || (c == '$' && next.is_some_and(|n| n.is_ascii_digit()))
        {
            let mut end = i + 1;
            while end < chars.len() && (ident_char(chars[end]) || chars[end] == '@') {
                end += 1;
            }
            out.push(i..end, TokenKind::Attribute);
            i = end;
            continue;
        }
        if c == '?' {
            out.push(i..i + 1, TokenKind::Attribute);
            i += 1;
            continue;
        }
        if c == '$' {
            // Dollar quoting delimiters: $$ or $tag$.
            let end = (i + 1..chars.len())
                .take_while(|&j| chars[j] == '$' || ident_char(chars[j]))
                .find(|&j| chars[j] == '$')
                .map_or(i + 1, |j| j + 1);
            out.push(i..end, TokenKind::Punctuation);
            i = end;
            continue;
        }
        if c == '.' {
            out.push(i..i + 1, TokenKind::Punctuation);
            after_dot = true;
            i += 1;
            continue;
        }
        if matches!(c, ',' | ';' | '(' | ')') {
            out.push(i..i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }
        if "=<>!|+-*/%^&~:".contains(c) {
            let mut end = i + 1;
            while end < chars.len() && "=<>!|:".contains(chars[end]) && end < i + 3 {
                end += 1;
            }
            out.push(i..end, TokenKind::Operator);
            i = end;
            continue;
        }
        i += 1;
    }
    LineState::Normal
}

/// A `'…'` string from `start` (its prefix) whose quote is at `quote`; `''`
/// escapes a quote, and E-strings also take backslash escapes.
fn sql_string(chars: &[char], start: usize, quote: usize, backslash: bool, out: &mut Out) -> usize {
    let mut j = quote + 1;
    let end = loop {
        match chars.get(j) {
            None => break chars.len(),
            Some('\\') if backslash => j += 2,
            Some('\'') if chars.get(j + 1) == Some(&'\'') => j += 2,
            Some('\'') => break j + 1,
            Some(_) => j += 1,
        }
    };
    let end = end.min(chars.len());
    string_body(chars, start..end, backslash, out);
    end
}

// ---------------------------------------------------------------- Dockerfile

const INSTRUCTIONS: &[&str] = &[
    "add",
    "arg",
    "cmd",
    "copy",
    "entrypoint",
    "env",
    "expose",
    "from",
    "healthcheck",
    "label",
    "maintainer",
    "onbuild",
    "run",
    "shell",
    "stopsignal",
    "user",
    "volume",
    "workdir",
];

/// A Dockerfile line ending in an odd number of backslashes continues.
fn continues(chars: &[char]) -> LineState {
    let end = (0..chars.len())
        .rev()
        .find(|&j| !is_ws(chars[j]))
        .map_or(0, |j| j + 1);
    let slashes = chars[..end]
        .iter()
        .rev()
        .take_while(|&&c| c == '\\')
        .count();
    if slashes % 2 == 1 {
        LineState::Continuation
    } else {
        LineState::Normal
    }
}

pub(crate) fn dockerfile(chars: &[char], state: LineState, out: &mut Out) -> LineState {
    let mut i = skip_ws(chars, 0);
    let Some(&first) = chars.get(i) else {
        return state;
    };
    if first == '#' {
        // Parser directives (`# syntax=…`) and comments; a comment line
        // inside a continued instruction keeps it going.
        let body = skip_ws(chars, i + 1);
        let directive = ["syntax=", "escape=", "check="]
            .iter()
            .any(|d| starts_with(&lower(chars), body, d));
        let kind = if directive && state == LineState::Normal {
            TokenKind::Attribute
        } else {
            TokenKind::Comment
        };
        out.push(i..chars.len(), kind);
        return state;
    }
    if state == LineState::Continuation {
        shell(chars, i, out);
        return continues(chars);
    }
    let mut end = i;
    while end < chars.len() && chars[end].is_ascii_alphabetic() {
        end += 1;
    }
    let instruction = word(chars, i..end).to_ascii_lowercase();
    if !INSTRUCTIONS.contains(&instruction.as_str()) {
        shell(chars, i, out);
        return continues(chars);
    }
    out.push(i..end, TokenKind::Keyword);
    i = flags(chars, skip_ws(chars, end), out);
    match instruction.as_str() {
        "from" => {
            // `FROM image [AS stage]`.
            let mut stage = false;
            for (start, end) in tokens(chars, i) {
                if word(chars, start..end).eq_ignore_ascii_case("as") {
                    out.push(start..end, TokenKind::Keyword);
                    stage = true;
                } else if stage {
                    out.push(start..end, TokenKind::Key);
                } else {
                    references_or(chars, start..end, TokenKind::String, out);
                }
            }
        }
        "env" | "arg" | "label" => pairs(chars, i, out),
        _ if chars.get(i) == Some(&'[') => exec_form(chars, i, out),
        "expose" => {
            for (start, end) in tokens(chars, i) {
                let kind = if chars[start].is_ascii_digit() {
                    TokenKind::Number
                } else {
                    TokenKind::String
                };
                references_or(chars, start..end, kind, out);
            }
        }
        _ => shell(chars, i, out),
    }
    continues(chars)
}

fn lower(chars: &[char]) -> Vec<char> {
    chars.iter().map(char::to_ascii_lowercase).collect()
}

/// Whitespace-separated token ranges from `i`.
fn tokens(chars: &[char], mut i: usize) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    while i < chars.len() {
        i = skip_ws(chars, i);
        let start = i;
        while i < chars.len() && !is_ws(chars[i]) {
            i += 1;
        }
        if i > start {
            found.push((start, i));
        }
    }
    found
}

/// `--flag=value` / `--flag` options; returns the index after them.
fn flags(chars: &[char], mut i: usize, out: &mut Out) -> usize {
    while starts_with(chars, i, "--") {
        let mut end = i + 2;
        while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '-') {
            end += 1;
        }
        out.push(i..end, TokenKind::Attribute);
        if chars.get(end) == Some(&'=') {
            out.push(end..end + 1, TokenKind::Punctuation);
            let start = end + 1;
            end = start;
            while end < chars.len() && !is_ws(chars[end]) {
                end += 1;
            }
            references_or(chars, start..end, TokenKind::String, out);
        }
        i = skip_ws(chars, end);
    }
    i
}

/// `KEY=value` pairs (or the legacy `ENV KEY value`).
fn pairs(chars: &[char], mut i: usize, out: &mut Out) {
    while i < chars.len() {
        let start = i;
        while i < chars.len() && !is_ws(chars[i]) && chars[i] != '=' {
            i += 1;
        }
        if word(chars, start..i) == "\\" {
            out.push(start..i, TokenKind::Punctuation);
            i = skip_ws(chars, i);
            continue;
        }
        out.push(start..i, TokenKind::Key);
        if chars.get(i) != Some(&'=') {
            // Legacy form: the rest of the line is the value.
            let value = skip_ws(chars, i);
            if value < chars.len() {
                value_token(chars, value, chars.len(), out);
            }
            return;
        }
        out.push(i..i + 1, TokenKind::Punctuation);
        i += 1;
        let value_start = i;
        i = match chars.get(i) {
            Some(&q @ ('"' | '\'')) => {
                close_quote(chars, i + 1, q, q == '"').unwrap_or(chars.len())
            }
            _ => {
                let mut end = i;
                while end < chars.len() && !is_ws(chars[end]) {
                    end += 1;
                }
                end
            }
        };
        value_token(chars, value_start, i, out);
        i = skip_ws(chars, i);
    }
}

fn value_token(chars: &[char], start: usize, end: usize, out: &mut Out) {
    let text = word(chars, start..end);
    if text == "\\" {
        out.push(start..end, TokenKind::Punctuation);
    } else if crate::data::is_number(&text) {
        out.push(start..end, TokenKind::Number);
    } else {
        references(chars, start..end, out);
    }
}

fn references_or(chars: &[char], range: std::ops::Range<usize>, kind: TokenKind, out: &mut Out) {
    if chars[range.clone()].contains(&'$') {
        references(chars, range, out);
    } else {
        out.push(range, kind);
    }
}

/// `["executable", "arg"]`.
fn exec_form(chars: &[char], mut i: usize, out: &mut Out) {
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            let end = close_quote(chars, i + 1, '"', true).unwrap_or(chars.len());
            string_body(chars, i..end, true, out);
            i = end;
        } else if matches!(c, '[' | ']' | ',')
            || (c == '\\' && skip_ws(chars, i + 1) >= chars.len())
        {
            out.push(i..i + 1, TokenKind::Punctuation);
            i += 1;
        } else {
            i += 1;
        }
    }
}

/// Shell text after RUN/CMD/…: strings, references, operators, comments.
fn shell(chars: &[char], mut i: usize, out: &mut Out) {
    while i < chars.len() {
        let c = chars[i];
        if c == '#' && (i == 0 || is_ws(chars[i - 1])) {
            out.push(i..chars.len(), TokenKind::Comment);
            return;
        }
        match c {
            '"' => {
                let end = close_quote(chars, i + 1, '"', true).unwrap_or(chars.len());
                references(chars, i..end, out);
                i = end;
            }
            '\'' => {
                let end = close_quote(chars, i + 1, '\'', false).unwrap_or(chars.len());
                out.push(i..end, TokenKind::String);
                i = end;
            }
            '$' => {
                let before = i;
                let mut end = i + 1;
                if chars.get(end) == Some(&'{') {
                    end = (end..chars.len())
                        .find(|&j| chars[j] == '}')
                        .map_or(chars.len(), |j| j + 1);
                } else {
                    while end < chars.len()
                        && (chars[end] == '_' || chars[end].is_ascii_alphanumeric())
                    {
                        end += 1;
                    }
                }
                out.push(before..end.max(i + 1), TokenKind::Attribute);
                i = end.max(i + 1);
            }
            '&' | '|' | ';' | '>' | '<' => {
                let mut end = i + 1;
                while end < chars.len() && matches!(chars[end], '&' | '|' | '>') && end < i + 2 {
                    end += 1;
                }
                out.push(i..end, TokenKind::Operator);
                i = end;
            }
            '\\' if skip_ws(chars, i + 1) >= chars.len() => {
                out.push(i..i + 1, TokenKind::Punctuation);
                i += 1;
            }
            _ => i += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Language;
    use TokenKind::*;

    fn has(language: Language, line: &str, state: LineState, text: &str, kind: TokenKind) -> bool {
        let chars: Vec<char> = line.chars().collect();
        crate::data::lex(language, &chars, state)
            .0
            .iter()
            .any(|span| word(&chars, span.chars.clone()) == text && span.kind == kind)
    }

    fn end(language: Language, line: &str, state: LineState) -> LineState {
        let chars: Vec<char> = line.chars().collect();
        crate::data::lex(language, &chars, state).1
    }

    #[test]
    fn sql_keywords_types_functions_and_values() {
        let s = Language::Sql;
        let n = LineState::Normal;
        let line = "SELECT u.\"full name\", COUNT(o.id) AS n FROM users u WHERE u.name LIKE 'Nguy''ễn%' AND x IS NOT NULL -- tên";
        for (text, kind) in [
            ("SELECT", Keyword),
            ("\"full name\"", Property),
            ("COUNT", Function),
            ("id", Property),
            ("AS", Keyword),
            ("LIKE", Keyword),
            ("'Nguy''ễn%'", String),
            ("IS", Keyword),
            ("NULL", Constant),
            ("-- tên", Comment),
        ] {
            assert!(has(s, line, n, text, kind), "{text} {kind:?}");
        }
        let ddl = "CREATE TABLE `items` (id BIGINT, name VARCHAR(255) DEFAULT N'Việt', ok BOOLEAN DEFAULT TRUE);";
        for (text, kind) in [
            ("`items`", Property),
            ("BIGINT", Type),
            ("VARCHAR", Type),
            ("255", Number),
            ("N'Việt'", String),
            ("TRUE", Constant),
        ] {
            assert!(has(s, ddl, n, text, kind), "{text} {kind:?}");
        }
        let params = "WHERE id = :id OR id = @id OR id = $1 OR id = ? OR x::text <> 'a'";
        for (text, kind) in [
            (":id", Attribute),
            ("@id", Attribute),
            ("$1", Attribute),
            ("?", Attribute),
            ("::", Operator),
            ("<>", Operator),
        ] {
            assert!(has(s, params, n, text, kind), "{text} {kind:?}");
        }
        assert!(has(
            s,
            "SELECT IF(a, 1, 2), [dbo].[Items]",
            n,
            "IF",
            Function
        ));
        assert!(has(
            s,
            "SELECT IF(a, 1, 2), [dbo].[Items]",
            n,
            "[Items]",
            Property
        ));
        assert!(has(s, "SELECT E'a\\nb'", n, "\\n", Escape));
        assert!(has(s, "# mysql comment", n, "# mysql comment", Comment));
    }

    #[test]
    fn sql_block_comments_span_lines() {
        let s = Language::Sql;
        assert_eq!(
            end(s, "SELECT 1; /* open", LineState::Normal),
            LineState::BlockComment
        );
        assert!(has(
            s,
            "still SELECT */ SELECT 2",
            LineState::BlockComment,
            "still SELECT */",
            Comment
        ));
        assert!(has(
            s,
            "still SELECT */ SELECT 2",
            LineState::BlockComment,
            "SELECT",
            Keyword
        ));
        assert_eq!(
            end(s, "done */", LineState::BlockComment),
            LineState::Normal
        );
        assert_eq!(
            end(s, "'/* not a comment'", LineState::Normal),
            LineState::Normal
        );
        assert_eq!(
            end(s, "-- /* not either", LineState::Normal),
            LineState::Normal
        );
    }

    #[test]
    fn dockerfile_instructions_flags_and_references() {
        let d = Language::Dockerfile;
        let n = LineState::Normal;
        assert!(has(
            d,
            "# syntax=docker/dockerfile:1",
            n,
            "# syntax=docker/dockerfile:1",
            Attribute
        ));
        assert!(has(d, "# a comment", n, "# a comment", Comment));
        assert!(has(
            d,
            "FROM --platform=$BUILDPLATFORM rust:1.98 AS build",
            n,
            "FROM",
            Keyword
        ));
        assert!(has(
            d,
            "FROM --platform=$BUILDPLATFORM rust:1.98 AS build",
            n,
            "--platform",
            Attribute
        ));
        assert!(has(
            d,
            "FROM --platform=$BUILDPLATFORM rust:1.98 AS build",
            n,
            "$BUILDPLATFORM",
            Attribute
        ));
        assert!(has(
            d,
            "FROM --platform=$BUILDPLATFORM rust:1.98 AS build",
            n,
            "rust:1.98",
            String
        ));
        assert!(has(
            d,
            "FROM --platform=$BUILDPLATFORM rust:1.98 AS build",
            n,
            "AS",
            Keyword
        ));
        assert!(has(
            d,
            "FROM --platform=$BUILDPLATFORM rust:1.98 AS build",
            n,
            "build",
            Key
        ));
        let env = "ENV APP_HOME=/app PATH=\"/usr/bin:${PATH}\" N=3";
        for (text, kind) in [
            ("APP_HOME", Key),
            ("/app", String),
            ("PATH", Key),
            ("${PATH}", Attribute),
            ("N", Key),
            ("3", Number),
        ] {
            assert!(has(d, env, n, text, kind), "{text} {kind:?}");
        }
        assert!(has(d, "ENV LEGACY some value", n, "LEGACY", Key));
        assert!(has(d, "copy --from=build /src /dst", n, "copy", Keyword));
        assert!(has(d, "copy --from=build /src /dst", n, "build", String));
        assert!(has(
            d,
            "CMD [\"guinea\", \"--version\"]",
            n,
            "\"--version\"",
            String
        ));
        assert!(has(d, "EXPOSE 80/tcp 443", n, "443", Number));
        assert!(has(
            d,
            "RUN make && echo \"$HOME\" # done",
            n,
            "&&",
            Operator
        ));
        assert!(has(
            d,
            "RUN make && echo \"$HOME\" # done",
            n,
            "$HOME",
            Attribute
        ));
        assert!(has(
            d,
            "RUN make && echo \"$HOME\" # done",
            n,
            "# done",
            Comment
        ));
        // Continuations: the next line is shell text, comments keep it going.
        let state = end(d, "RUN apt-get update \\", n);
        assert_eq!(state, LineState::Continuation);
        assert!(!has(d, "    && install curl", state, "install", Keyword));
        assert!(has(d, "    && install curl", state, "&&", Operator));
        assert_eq!(end(d, "    # note", state), state);
        assert_eq!(end(d, "    && done", state), LineState::Normal);
        assert_eq!(end(d, "RUN a \\\\", n), LineState::Normal);
    }
}
