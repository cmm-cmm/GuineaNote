//! Dedicated lexers for raw data formats: TOML, YAML, the INI family (INI,
//! config files, Java properties, dotenv) and markup (XML, HTML). SQL and
//! Dockerfile live in `sql.rs` and are dispatched from here.
//!
//! Their aim is to tell keys and values apart reliably. Keys, including dotted
//! and quoted ones, become [`TokenKind::Key`]. Values are typed: strings, numbers
//! and dates, constants (booleans and null), and references or anchors.
//! Structure such as table headers, sections, markers and tag names gets its own kind.
//! Constructs that span lines carry a [`LineState`]. These are TOML multi-line
//! strings, YAML block scalars, property continuations and multi-line XML tags,
//! attribute values, comments and CDATA.
use std::ops::Range;

use crate::{HighlightSpan, Language, LineState, TokenKind};

/// Whether `language` is lexed by this module.
pub(crate) fn handles(language: Language) -> bool {
    matches!(
        language,
        Language::Toml
            | Language::Yaml
            | Language::Ini
            | Language::Config
            | Language::Properties
            | Language::Env
            | Language::Xml
            | Language::Html
            | Language::Sql
            | Language::Dockerfile
    )
}

/// Whether this module carries state across lines for `language`.
pub(crate) fn tracked(language: Language) -> bool {
    matches!(
        language,
        Language::Toml
            | Language::Yaml
            | Language::Properties
            | Language::Xml
            | Language::Html
            | Language::Sql
            | Language::Dockerfile
    )
}

/// Span collector; without a vector it only tracks state (end-state scans).
pub(crate) struct Out {
    spans: Option<Vec<HighlightSpan>>,
}

impl Out {
    pub(crate) fn push(&mut self, chars: Range<usize>, kind: TokenKind) {
        let Some(spans) = self.spans.as_mut() else {
            return;
        };
        if chars.start >= chars.end {
            return;
        }
        if let Some(last) = spans.last_mut()
            && last.kind == kind
            && last.chars.end == chars.start
        {
            last.chars.end = chars.end;
            return;
        }
        spans.push(HighlightSpan { chars, kind });
    }
}

/// Spans for `chars` starting in `state`, and the state at the line end.
pub(crate) fn lex(
    language: Language,
    chars: &[char],
    state: LineState,
) -> (Vec<HighlightSpan>, LineState) {
    let mut out = Out {
        spans: Some(Vec::new()),
    };
    let end = run(language, chars, state, &mut out);
    (out.spans.unwrap_or_default(), end)
}

/// State at the end of `chars` starting in `state`, without collecting spans.
pub(crate) fn end_state(language: Language, chars: &[char], state: LineState) -> LineState {
    run(language, chars, state, &mut Out { spans: None })
}

fn run(language: Language, chars: &[char], state: LineState, out: &mut Out) -> LineState {
    match language {
        Language::Toml => toml(chars, state, out),
        Language::Yaml => yaml(chars, state, out),
        Language::Xml | Language::Html => markup(chars, state, out),
        Language::Sql => crate::sql::sql(chars, state, out),
        Language::Dockerfile => crate::sql::dockerfile(chars, state, out),
        _ => config(language, chars, state, out),
    }
}

/// Blanks, including a stray CR/LF so CRLF lines lex like LF lines.
pub(crate) fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

pub(crate) fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while chars.get(i).copied().is_some_and(is_ws) {
        i += 1;
    }
    i
}

fn trim_end(chars: &[char], start: usize, mut end: usize) -> usize {
    while end > start && is_ws(chars[end - 1]) {
        end -= 1;
    }
    end
}

pub(crate) fn starts_with(chars: &[char], at: usize, needle: &str) -> bool {
    (at..)
        .zip(needle.chars())
        .all(|(i, n)| chars.get(i) == Some(&n))
}

fn find(chars: &[char], from: usize, needle: &str) -> Option<usize> {
    (from..chars.len()).find(|&i| starts_with(chars, i, needle))
}

/// Index just past the closing `quote`, honouring backslash escapes when
/// `escapes` is set. `None` when the string does not close on this line.
pub(crate) fn close_quote(
    chars: &[char],
    from: usize,
    quote: char,
    escapes: bool,
) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if escapes && chars[i] == '\\' {
            i += 2;
        } else if chars[i] == quote {
            return Some(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// A string body with backslash escapes marked separately.
pub(crate) fn string_body(chars: &[char], range: Range<usize>, escapes: bool, out: &mut Out) {
    if !escapes {
        out.push(range, TokenKind::String);
        return;
    }
    let mut start = range.start;
    let mut i = range.start;
    while i < range.end {
        if chars[i] == '\\' && i + 1 < range.end {
            out.push(start..i, TokenKind::String);
            let mut end = i + 2;
            // \uXXXX, \UXXXXXXXX and \xXX keep their hex digits together.
            let digits = match chars[i + 1] {
                'u' => 4,
                'U' => 8,
                'x' => 2,
                _ => 0,
            };
            let mut taken = 0;
            while taken < digits && end < range.end && chars[end].is_ascii_hexdigit() {
                end += 1;
                taken += 1;
            }
            out.push(i..end, TokenKind::Escape);
            start = end;
            i = end;
        } else {
            i += 1;
        }
    }
    out.push(start..range.end, TokenKind::String);
}

pub(crate) fn word(chars: &[char], range: Range<usize>) -> String {
    chars[range].iter().collect()
}

/// A decimal/hex/octal/binary number, optionally signed, with `_` separators.
pub(crate) fn is_number(text: &str) -> bool {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    if body.is_empty() {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    if matches!(lower.as_str(), "inf" | "nan" | ".inf" | ".nan") {
        return true;
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            return !digits.is_empty()
                && digits.chars().all(|c| c == '_' || c.is_digit(radix))
                && digits.chars().any(|c| c.is_digit(radix));
        }
    }
    let mut digits = false;
    let mut dot = false;
    let mut exponent = false;
    let mut previous = ' ';
    for c in lower.chars() {
        match c {
            '0'..='9' => digits = true,
            '_' if previous.is_ascii_digit() => {}
            '.' if !dot && !exponent => dot = true,
            'e' if digits && !exponent => exponent = true,
            '+' | '-' if previous == 'e' => {}
            _ => return false,
        }
        previous = c;
    }
    digits && previous != 'e' && previous != '_'
}

/// A date, time or date-time such as `1979-05-27`, `07:32:00` or
/// `1979-05-27T07:32:00.5-07:00`.
fn is_date_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    let date = bytes.len() >= 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    let time = |rest: &[u8]| {
        rest.len() >= 5
            && rest[..2].iter().all(u8::is_ascii_digit)
            && rest[2] == b':'
            && rest[3..5].iter().all(u8::is_ascii_digit)
            && rest[5..]
                .iter()
                .all(|b| b.is_ascii_digit() || matches!(b, b':' | b'.' | b'+' | b'-' | b'Z' | b'z'))
    };
    if date {
        let rest = &bytes[10..];
        rest.is_empty() || (matches!(rest[0], b'T' | b't' | b' ') && time(&rest[1..]))
    } else {
        time(bytes)
    }
}

/// Booleans and null in the spellings data formats accept.
fn is_constant(text: &str) -> bool {
    matches!(
        text.to_ascii_lowercase().as_str(),
        "true" | "false" | "yes" | "no" | "on" | "off" | "null" | "none" | "nil" | "~"
    )
}

/// Classify an unquoted scalar value.
fn scalar_kind(text: &str) -> TokenKind {
    if is_constant(text) {
        TokenKind::Constant
    } else if is_number(text) || is_date_time(text) {
        TokenKind::Number
    } else {
        TokenKind::String
    }
}

// ---------------------------------------------------------------- INI family

fn config(language: Language, chars: &[char], state: LineState, out: &mut Out) -> LineState {
    let properties = language == Language::Properties;
    if state == LineState::Continuation {
        // A continued property value: the whole line is value text.
        let start = skip_ws(chars, 0);
        let end = chars.len();
        value_text(language, chars, start..end, out);
        return continuation(properties, chars);
    }
    let mut i = skip_ws(chars, 0);
    let Some(&first) = chars.get(i) else {
        return LineState::Normal;
    };
    let comment = match language {
        Language::Properties => matches!(first, '#' | '!'),
        Language::Env => first == '#',
        _ => matches!(first, '#' | ';'),
    };
    if comment {
        out.push(i..chars.len(), TokenKind::Comment);
        return LineState::Normal;
    }
    if language == Language::Config {
        // Apache-style `<Section …>` lines and nginx-style braces.
        if first == '<' {
            let _ = markup_text(chars, i, out);
            return LineState::Normal;
        }
        while i < chars.len() && matches!(chars[i], '{' | '}' | ';') {
            out.push(i..i + 1, TokenKind::Punctuation);
            i = skip_ws(chars, i + 1);
        }
        if i >= chars.len() {
            return LineState::Normal;
        }
    }
    if first == '['
        && !properties
        && language != Language::Env
        && let Some(close) = (i + 1..chars.len()).rfind(|&j| chars[j] == ']')
    {
        out.push(i..i + 1, TokenKind::Punctuation);
        let name = skip_ws(chars, i + 1)..trim_end(chars, i + 1, close);
        out.push(name, TokenKind::Heading);
        out.push(close..close + 1, TokenKind::Punctuation);
        let rest = skip_ws(chars, close + 1);
        if rest < chars.len() {
            out.push(rest..chars.len(), TokenKind::Comment);
        }
        return LineState::Normal;
    }
    if language == Language::Env && starts_with(chars, i, "export") {
        let after = i + "export".len();
        if chars.get(after).copied().is_some_and(is_ws) {
            out.push(i..after, TokenKind::Keyword);
            i = skip_ws(chars, after);
        }
    }
    // The key runs to the first separator; properties also split on spaces.
    let mut j = i;
    let mut separator = None;
    while j < chars.len() {
        let c = chars[j];
        if properties && c == '\\' {
            j += 2;
            continue;
        }
        if c == '=' || (c == ':' && language != Language::Env) {
            separator = Some(j);
            break;
        }
        if is_ws(c) && (properties || language == Language::Config) {
            // `key value` (properties, ssh/nginx-style config); a later `=`
            // or `:` after only spaces still counts as the separator.
            let next = skip_ws(chars, j);
            if matches!(chars.get(next), Some('=' | ':')) {
                separator = Some(next);
                break;
            }
            out.push(i..j, TokenKind::Key);
            value_text(language, chars, next..chars.len(), out);
            return continuation(properties, chars);
        }
        j += 1;
    }
    let j = j.min(chars.len());
    let Some(sep) = separator else {
        // A bare key or flag line.
        out.push(i..trim_end(chars, i, j), TokenKind::Key);
        return continuation(properties, chars);
    };
    out.push(i..trim_end(chars, i, sep), TokenKind::Key);
    out.push(sep..sep + 1, TokenKind::Punctuation);
    let start = skip_ws(chars, sep + 1);
    value_text(language, chars, start..chars.len(), out);
    continuation(properties, chars)
}

/// A properties line ending in an odd number of backslashes continues.
fn continuation(properties: bool, chars: &[char]) -> LineState {
    if !properties {
        return LineState::Normal;
    }
    let slashes = chars.iter().rev().take_while(|&&c| c == '\\').count();
    if slashes % 2 == 1 {
        LineState::Continuation
    } else {
        LineState::Normal
    }
}

/// An INI-family value: quoted strings, typed scalars, `${…}` references and
/// trailing comments (not in properties, whose values are literal).
fn value_text(language: Language, chars: &[char], range: Range<usize>, out: &mut Out) {
    let Range { start, mut end } = range;
    if start >= end {
        return;
    }
    if matches!(chars[start], '"' | '\'') {
        let quote = chars[start];
        // Only dotenv interprets escapes; INI and config paths such as
        // "C:\new" are literal.
        let escapes = quote == '"' && language == Language::Env;
        let close = close_quote(chars, start + 1, quote, escapes).unwrap_or(end);
        string_body(chars, start..close, escapes, out);
        let rest = skip_ws(chars, close);
        if rest < end {
            if language != Language::Properties && matches!(chars[rest], '#' | ';') {
                out.push(rest..end, TokenKind::Comment);
            } else {
                out.push(rest..end, TokenKind::String);
            }
        }
        return;
    }
    let mut comment = None;
    if language != Language::Properties {
        for i in start..end {
            let marker = chars[i] == '#' || (chars[i] == ';' && language != Language::Env);
            if marker && i > start && is_ws(chars[i - 1]) {
                comment = Some(i);
                break;
            }
        }
    }
    if let Some(at) = comment {
        end = at;
    }
    let full_end = trim_end(chars, start, end);
    // nginx-style `value;` and `name {`: the terminators are punctuation.
    let mut value_end = full_end;
    if language == Language::Config {
        while value_end > start && matches!(chars[value_end - 1], ';' | '{' | '}') {
            value_end = trim_end(chars, start, value_end - 1);
        }
    }
    let text = word(chars, start..value_end);
    let kind = scalar_kind(&text);
    if kind == TokenKind::String {
        references(chars, start..value_end, out);
    } else {
        out.push(start..value_end, kind);
    }
    for (j, &c) in chars.iter().enumerate().take(full_end).skip(value_end) {
        if !is_ws(c) {
            out.push(j..j + 1, TokenKind::Punctuation);
        }
    }
    if let Some(at) = comment {
        out.push(at..range.end, TokenKind::Comment);
    }
}

/// String text with `${NAME}` and `$NAME` references marked as attributes.
pub(crate) fn references(chars: &[char], range: Range<usize>, out: &mut Out) {
    let mut start = range.start;
    let mut i = range.start;
    while i < range.end {
        if chars[i] == '$' && i + 1 < range.end {
            let end = if chars[i + 1] == '{' {
                (i + 2..range.end).find(|&j| chars[j] == '}').map(|j| j + 1)
            } else if chars[i + 1] == '_' || chars[i + 1].is_ascii_alphabetic() {
                let mut j = i + 1;
                while j < range.end && (chars[j] == '_' || chars[j].is_ascii_alphanumeric()) {
                    j += 1;
                }
                Some(j)
            } else {
                None
            };
            if let Some(end) = end {
                out.push(start..i, TokenKind::String);
                out.push(i..end, TokenKind::Attribute);
                start = end;
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out.push(start..range.end, TokenKind::String);
}

// ---------------------------------------------------------------------- TOML

fn bare_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Segments of a (dotted) key starting at `i` when it is followed by `=`;
/// returns the segment ranges and the index of the `=`.
fn toml_key(chars: &[char], mut i: usize) -> Option<(Vec<Range<usize>>, usize)> {
    let mut segments = Vec::new();
    loop {
        let start = i;
        match chars.get(i)? {
            '"' => i = close_quote(chars, i + 1, '"', true)?,
            '\'' => i = close_quote(chars, i + 1, '\'', false)?,
            &c if bare_key_char(c) => {
                while chars.get(i).copied().is_some_and(bare_key_char) {
                    i += 1;
                }
            }
            _ => return None,
        }
        segments.push(start..i);
        i = skip_ws(chars, i);
        match chars.get(i)? {
            '.' => i = skip_ws(chars, i + 1),
            '=' => return Some((segments, i)),
            _ => return None,
        }
    }
}

/// `[table]` / `[[array.of.tables]]` header content: keys, dots and spaces.
fn toml_header(chars: &[char], i: usize) -> Option<(usize, usize, usize)> {
    let double = chars.get(i + 1) == Some(&'[');
    let open = if double { 2 } else { 1 };
    let mut j = i + open;
    while j < chars.len() && chars[j] != ']' {
        match chars[j] {
            '"' => j = close_quote(chars, j + 1, '"', true)?,
            '\'' => j = close_quote(chars, j + 1, '\'', false)?,
            c if bare_key_char(c) || c == '.' || is_ws(c) => j += 1,
            _ => return None,
        }
    }
    let close = j;
    if close >= chars.len() || (double && chars.get(close + 1) != Some(&']')) {
        return None;
    }
    let after = close + open;
    let rest = skip_ws(chars, after);
    if rest < chars.len() && chars[rest] != '#' {
        return None;
    }
    Some((i + open, close, after))
}

fn toml_triple(chars: &[char], from: usize, quote: char) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if quote == '"' && chars[i] == '\\' {
            i += 2;
        } else if chars[i] == quote
            && chars.get(i + 1) == Some(&quote)
            && chars.get(i + 2) == Some(&quote)
        {
            // Up to two quotes before the delimiter belong to the string.
            let mut end = i + 3;
            while end < chars.len() && chars[end] == quote && end < i + 5 {
                end += 1;
            }
            return Some(end);
        } else {
            i += 1;
        }
    }
    None
}

fn toml(chars: &[char], state: LineState, out: &mut Out) -> LineState {
    let mut i = 0;
    if let LineState::TripleString(quote) = state {
        match toml_triple(chars, 0, quote) {
            Some(end) => {
                string_body(chars, 0..end, quote == '"', out);
                i = end;
            }
            None => {
                string_body(chars, 0..chars.len(), quote == '"', out);
                return state;
            }
        }
    }
    let first = skip_ws(chars, i);
    if state == LineState::Normal
        && chars.get(first) == Some(&'[')
        && let Some((start, close, after)) = toml_header(chars, first)
    {
        out.push(first..start, TokenKind::Punctuation);
        let mut j = start;
        while j < close {
            let c = chars[j];
            if c == '.' {
                out.push(j..j + 1, TokenKind::Punctuation);
                j += 1;
            } else if is_ws(c) {
                j += 1;
            } else {
                let end = match c {
                    '"' => close_quote(chars, j + 1, '"', true).unwrap_or(close),
                    '\'' => close_quote(chars, j + 1, '\'', false).unwrap_or(close),
                    _ => {
                        let mut e = j;
                        while e < close && bare_key_char(chars[e]) {
                            e += 1;
                        }
                        e.max(j + 1)
                    }
                };
                out.push(j..end, TokenKind::Heading);
                j = end;
            }
        }
        out.push(close..after, TokenKind::Punctuation);
        i = after;
    }
    while i < chars.len() {
        let c = chars[i];
        if is_ws(c) {
            i += 1;
            continue;
        }
        if c == '#' {
            out.push(i..chars.len(), TokenKind::Comment);
            return LineState::Normal;
        }
        if let Some((segments, eq)) = toml_key(chars, i) {
            for (n, segment) in segments.iter().enumerate() {
                if n > 0 {
                    let dot = (segments[n - 1].end..segment.start)
                        .find(|&d| chars[d] == '.')
                        .unwrap_or(segment.start);
                    out.push(dot..dot + 1, TokenKind::Punctuation);
                }
                out.push(segment.clone(), TokenKind::Key);
            }
            out.push(eq..eq + 1, TokenKind::Punctuation);
            i = eq + 1;
            continue;
        }
        match c {
            '"' | '\'' => {
                let escapes = c == '"';
                if chars.get(i + 1) == Some(&c) && chars.get(i + 2) == Some(&c) {
                    match toml_triple(chars, i + 3, c) {
                        Some(end) => {
                            string_body(chars, i..end, escapes, out);
                            i = end;
                        }
                        None => {
                            string_body(chars, i..chars.len(), escapes, out);
                            return LineState::TripleString(c);
                        }
                    }
                } else {
                    let end = close_quote(chars, i + 1, c, escapes).unwrap_or(chars.len());
                    string_body(chars, i..end, escapes, out);
                    i = end;
                }
            }
            '[' | ']' | '{' | '}' | ',' | '=' | '.' => {
                out.push(i..i + 1, TokenKind::Punctuation);
                i += 1;
            }
            _ => {
                let start = i;
                let mut end = i;
                while end < chars.len()
                    && (chars[end].is_ascii_alphanumeric()
                        || matches!(chars[end], '_' | '.' | ':' | '+' | '-'))
                {
                    end += 1;
                }
                // `1979-05-27 07:32:00`: a space-separated date-time.
                if end - start == 10
                    && chars.get(end) == Some(&' ')
                    && chars.get(end + 1).is_some_and(char::is_ascii_digit)
                    && is_date_time(&word(chars, start..end))
                {
                    let mut e = end + 1;
                    while e < chars.len()
                        && (chars[e].is_ascii_alphanumeric()
                            || matches!(chars[e], '.' | ':' | '+' | '-'))
                    {
                        e += 1;
                    }
                    if is_date_time(&word(chars, start..e)) {
                        end = e;
                    }
                }
                if end == start {
                    i += 1;
                    continue;
                }
                let text = word(chars, start..end);
                let kind = if text == "true" || text == "false" {
                    Some(TokenKind::Constant)
                } else if is_number(&text) || is_date_time(&text) {
                    Some(TokenKind::Number)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    out.push(start..end, kind);
                }
                i = end;
            }
        }
    }
    LineState::Normal
}

// ---------------------------------------------------------------------- YAML

fn yaml(chars: &[char], state: LineState, out: &mut Out) -> LineState {
    let indent = skip_ws(chars, 0);
    if let LineState::BlockScalar(parent) = state {
        if indent >= chars.len() {
            return state;
        }
        if indent > usize::from(parent) {
            out.push(indent..chars.len(), TokenKind::String);
            return state;
        }
    }
    let mut i = indent;
    if i >= chars.len() {
        return LineState::Normal;
    }
    if i == 0
        && (starts_with(chars, 0, "---") || starts_with(chars, 0, "..."))
        && chars.get(3).is_none_or(|&c| is_ws(c))
    {
        out.push(0..3, TokenKind::Heading);
        i = skip_ws(chars, 3);
        if i >= chars.len() {
            return LineState::Normal;
        }
        return yaml_value(chars, i, 0, out);
    }
    if i == 0 && chars[0] == '%' {
        let end = comment_start(chars, 0).unwrap_or(chars.len());
        out.push(0..trim_end(chars, 0, end), TokenKind::Attribute);
        if end < chars.len() {
            out.push(end..chars.len(), TokenKind::Comment);
        }
        return LineState::Normal;
    }
    if chars[i] == '#' {
        out.push(i..chars.len(), TokenKind::Comment);
        return LineState::Normal;
    }
    // Sequence entries (`- `, possibly nested) and explicit keys (`? `, `: `).
    let mut column = i;
    while i < chars.len()
        && matches!(chars[i], '-' | '?' | ':')
        && chars.get(i + 1).is_none_or(|&c| is_ws(c))
    {
        out.push(i..i + 1, TokenKind::Punctuation);
        column = i;
        i = skip_ws(chars, i + 1);
    }
    if i >= chars.len() {
        return LineState::Normal;
    }
    // `- NAME=value` list items (Compose `environment:`, build args).
    if i > indent && chars[indent] == '-' {
        let mut end = i;
        while end < chars.len() && (chars[end] == '_' || chars[end].is_ascii_alphanumeric()) {
            end += 1;
        }
        if end > i && chars[i] != '-' && !chars[i].is_ascii_digit() && chars.get(end) == Some(&'=')
        {
            out.push(i..end, TokenKind::Key);
            out.push(end..end + 1, TokenKind::Punctuation);
            let close = comment_start(chars, end + 1).unwrap_or(chars.len());
            references(chars, end + 1..trim_end(chars, end + 1, close), out);
            if close < chars.len() {
                out.push(close..chars.len(), TokenKind::Comment);
            }
            return LineState::Normal;
        }
    }
    if let Some((key, colon)) = yaml_key(chars, i) {
        out.push(key, TokenKind::Key);
        out.push(colon..colon + 1, TokenKind::Punctuation);
        let value = skip_ws(chars, colon + 1);
        if value >= chars.len() {
            return LineState::Normal;
        }
        return yaml_value(chars, value, i, out);
    }
    yaml_value(chars, i, column, out)
}

/// Start of a `#` comment: at `from` or after whitespace.
fn comment_start(chars: &[char], from: usize) -> Option<usize> {
    (from..chars.len()).find(|&j| chars[j] == '#' && (j == from || is_ws(chars[j - 1])))
}

/// A block mapping key at `i` and the index of its `:` indicator.
fn yaml_key(chars: &[char], i: usize) -> Option<(Range<usize>, usize)> {
    let c = chars[i];
    if matches!(c, '"' | '\'') {
        let end = if c == '"' {
            close_quote(chars, i + 1, '"', true)?
        } else {
            yaml_single(chars, i + 1)?
        };
        let colon = skip_ws(chars, end);
        return (chars.get(colon) == Some(&':') && chars.get(colon + 1).is_none_or(|&n| is_ws(n)))
            .then_some((i..end, colon));
    }
    if matches!(
        c,
        '[' | '{' | ']' | '}' | ',' | '#' | '&' | '*' | '!' | '|' | '>' | '%' | '@' | '`'
    ) {
        return None;
    }
    let mut j = i;
    while j < chars.len() {
        if chars[j] == '#' && j > i && is_ws(chars[j - 1]) {
            return None;
        }
        if chars[j] == ':' && chars.get(j + 1).is_none_or(|&n| is_ws(n)) {
            let end = trim_end(chars, i, j);
            return (end > i).then_some((i..end, j));
        }
        j += 1;
    }
    None
}

/// Index past a single-quoted scalar (`''` escapes a quote).
fn yaml_single(chars: &[char], mut i: usize) -> Option<usize> {
    while i < chars.len() {
        if chars[i] == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                i += 2;
                continue;
            }
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

/// A YAML value from `i`; `parent` is the column block scalars nest under.
fn yaml_value(chars: &[char], mut i: usize, parent: usize, out: &mut Out) -> LineState {
    // Node properties: anchors, aliases and tags.
    while i < chars.len() && matches!(chars[i], '&' | '*' | '!') {
        let mut end = i + 1;
        if chars[i] == '!' && chars.get(end) == Some(&'<') {
            end = (end..chars.len())
                .find(|&j| chars[j] == '>')
                .map_or(chars.len(), |j| j + 1);
        } else {
            while end < chars.len()
                && !is_ws(chars[end])
                && !matches!(chars[end], ',' | '[' | ']' | '{' | '}')
            {
                end += 1;
            }
        }
        out.push(i..end, TokenKind::Attribute);
        i = skip_ws(chars, end);
    }
    let Some(&c) = chars.get(i) else {
        return LineState::Normal;
    };
    match c {
        '#' => {
            out.push(i..chars.len(), TokenKind::Comment);
            LineState::Normal
        }
        '|' | '>' => {
            let mut end = i + 1;
            while end < chars.len()
                && (chars[end].is_ascii_digit() || matches!(chars[end], '+' | '-'))
            {
                end += 1;
            }
            out.push(i..end, TokenKind::Operator);
            let rest = skip_ws(chars, end);
            if rest < chars.len() {
                out.push(rest..chars.len(), TokenKind::Comment);
            }
            LineState::BlockScalar(u16::try_from(parent).unwrap_or(u16::MAX))
        }
        '[' | '{' => {
            yaml_flow(chars, i, out);
            LineState::Normal
        }
        '"' | '\'' => {
            let end = if c == '"' {
                close_quote(chars, i + 1, '"', true)
            } else {
                yaml_single(chars, i + 1)
            }
            .unwrap_or(chars.len());
            // `${VAR}` interpolation (Compose) inside double quotes.
            if c == '"' && chars[i..end].contains(&'$') {
                references(chars, i..end, out);
            } else {
                string_body(chars, i..end, c == '"', out);
            }
            if let Some(at) = comment_start(chars, end) {
                out.push(at..chars.len(), TokenKind::Comment);
            }
            LineState::Normal
        }
        _ => {
            let end = comment_start(chars, i).unwrap_or(chars.len());
            let value_end = trim_end(chars, i, end);
            let kind = scalar_kind(&word(chars, i..value_end));
            if kind == TokenKind::String {
                references(chars, i..value_end, out);
            } else {
                out.push(i..value_end, kind);
            }
            if end < chars.len() {
                out.push(end..chars.len(), TokenKind::Comment);
            }
            LineState::Normal
        }
    }
}

/// Flow collections: `[a, b]`, `{key: value}` (keys inside are marked too).
fn yaml_flow(chars: &[char], mut i: usize, out: &mut Out) {
    while i < chars.len() {
        let c = chars[i];
        if is_ws(c) {
            i += 1;
            continue;
        }
        if c == '#' && i > 0 && is_ws(chars[i - 1]) {
            out.push(i..chars.len(), TokenKind::Comment);
            return;
        }
        if matches!(c, '[' | ']' | '{' | '}' | ',') {
            out.push(i..i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }
        if c == ':' {
            out.push(i..i + 1, TokenKind::Punctuation);
            i += 1;
            continue;
        }
        if matches!(c, '&' | '*' | '!') {
            let mut end = i + 1;
            while end < chars.len()
                && !is_ws(chars[end])
                && !matches!(chars[end], ',' | '[' | ']' | '{' | '}')
            {
                end += 1;
            }
            out.push(i..end, TokenKind::Attribute);
            i = end;
            continue;
        }
        let (end, quoted) = if matches!(c, '"' | '\'') {
            let end = if c == '"' {
                close_quote(chars, i + 1, '"', true)
            } else {
                yaml_single(chars, i + 1)
            };
            (end.unwrap_or(chars.len()), true)
        } else {
            let mut end = i;
            while end < chars.len()
                && !matches!(chars[end], ',' | '[' | ']' | '{' | '}')
                && !(chars[end] == ':'
                    && chars
                        .get(end + 1)
                        .is_none_or(|&n| is_ws(n) || matches!(n, ',' | ']' | '}')))
                && !(chars[end] == '#' && end > i && is_ws(chars[end - 1]))
            {
                end += 1;
            }
            (trim_end(chars, i, end), false)
        };
        let next = skip_ws(chars, end);
        let key = chars.get(next) == Some(&':');
        if key {
            out.push(i..end, TokenKind::Key);
        } else if quoted {
            string_body(chars, i..end, c == '"', out);
        } else {
            out.push(i..end, scalar_kind(&word(chars, i..end)));
        }
        i = end.max(i + 1);
    }
}

// -------------------------------------------------------------------- markup

fn name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == ':'
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | ':' | '-' | '.')
}

fn markup(chars: &[char], state: LineState, out: &mut Out) -> LineState {
    let mut i = 0;
    match state {
        LineState::MarkupComment => match find(chars, 0, "-->") {
            Some(end) => {
                out.push(0..end + 3, TokenKind::Comment);
                i = end + 3;
            }
            None => {
                out.push(0..chars.len(), TokenKind::Comment);
                return state;
            }
        },
        LineState::Cdata => match find(chars, 0, "]]>") {
            Some(end) => {
                out.push(0..end, TokenKind::String);
                out.push(end..end + 3, TokenKind::Punctuation);
                i = end + 3;
            }
            None => {
                out.push(0..chars.len(), TokenKind::String);
                return state;
            }
        },
        LineState::MarkupTag | LineState::MarkupValue(_) => {
            match markup_tag(chars, 0, state, out) {
                Ok(end) => i = end,
                Err(state) => return state,
            }
        }
        _ => {}
    }
    markup_text(chars, i, out)
}

/// Element content: tags, comments, CDATA, declarations and entities.
fn markup_text(chars: &[char], mut i: usize, out: &mut Out) -> LineState {
    while i < chars.len() {
        match chars[i] {
            '<' => {
                if starts_with(chars, i, "<!--") {
                    match find(chars, i + 4, "-->") {
                        Some(end) => {
                            out.push(i..end + 3, TokenKind::Comment);
                            i = end + 3;
                        }
                        None => {
                            out.push(i..chars.len(), TokenKind::Comment);
                            return LineState::MarkupComment;
                        }
                    }
                } else if starts_with(chars, i, "<![CDATA[") {
                    out.push(i..i + 9, TokenKind::Punctuation);
                    match find(chars, i + 9, "]]>") {
                        Some(end) => {
                            out.push(i + 9..end, TokenKind::String);
                            out.push(end..end + 3, TokenKind::Punctuation);
                            i = end + 3;
                        }
                        None => {
                            out.push(i + 9..chars.len(), TokenKind::String);
                            return LineState::Cdata;
                        }
                    }
                } else if chars.get(i + 1) == Some(&'!') {
                    // <!DOCTYPE …> and other declarations.
                    match (i + 2..chars.len()).find(|&j| chars[j] == '>') {
                        Some(end) => {
                            out.push(i..end + 1, TokenKind::Attribute);
                            i = end + 1;
                        }
                        None => {
                            out.push(i..chars.len(), TokenKind::Attribute);
                            return LineState::MarkupTag;
                        }
                    }
                } else if chars.get(i + 1) == Some(&'?') {
                    out.push(i..i + 2, TokenKind::Punctuation);
                    let mut end = i + 2;
                    while end < chars.len() && name_char(chars[end]) {
                        end += 1;
                    }
                    out.push(i + 2..end, TokenKind::Attribute);
                    match markup_tag(chars, end, LineState::MarkupTag, out) {
                        Ok(end) => i = end,
                        Err(state) => return state,
                    }
                } else {
                    let closing = chars.get(i + 1) == Some(&'/');
                    let name = i + 1 + usize::from(closing);
                    if chars.get(name).copied().is_some_and(name_start) {
                        out.push(i..name, TokenKind::Punctuation);
                        let mut end = name;
                        while end < chars.len() && name_char(chars[end]) {
                            end += 1;
                        }
                        out.push(name..end, TokenKind::Keyword);
                        match markup_tag(chars, end, LineState::MarkupTag, out) {
                            Ok(end) => i = end,
                            Err(state) => return state,
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            '&' => {
                let end = (i + 1..chars.len().min(i + 34))
                    .find(|&j| !(chars[j] == '#' || chars[j].is_ascii_alphanumeric()));
                if let Some(end) = end
                    && end > i + 1
                    && chars[end] == ';'
                {
                    out.push(i..end + 1, TokenKind::Escape);
                    i = end + 1;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    LineState::Normal
}

/// Inside a start/end tag or processing instruction: attributes until `>`.
/// `Ok` is the index past the closing `>`; `Err` the state when the tag
/// continues on the next line.
fn markup_tag(
    chars: &[char],
    mut i: usize,
    state: LineState,
    out: &mut Out,
) -> Result<usize, LineState> {
    if let LineState::MarkupValue(quote) = state {
        match close_quote(chars, i, quote, false) {
            Some(end) => {
                attribute_value(chars, i..end, out);
                i = end;
            }
            None => {
                attribute_value(chars, i..chars.len(), out);
                return Err(state);
            }
        }
    }
    let mut after_eq = false;
    while i < chars.len() {
        let c = chars[i];
        if is_ws(c) {
            i += 1;
            continue;
        }
        if c == '>' || ((c == '/' || c == '?') && chars.get(i + 1) == Some(&'>')) {
            let end = if c == '>' { i + 1 } else { i + 2 };
            out.push(i..end, TokenKind::Punctuation);
            return Ok(end);
        }
        if c == '=' {
            out.push(i..i + 1, TokenKind::Punctuation);
            after_eq = true;
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            match close_quote(chars, i + 1, c, false) {
                Some(end) => {
                    attribute_value(chars, i..end, out);
                    i = end;
                }
                None => {
                    attribute_value(chars, i..chars.len(), out);
                    return Err(LineState::MarkupValue(c));
                }
            }
            after_eq = false;
            continue;
        }
        let mut end = i;
        while end < chars.len()
            && !is_ws(chars[end])
            && !matches!(chars[end], '=' | '>' | '"' | '\'')
            && !(matches!(chars[end], '/' | '?') && chars.get(end + 1) == Some(&'>'))
        {
            end += 1;
        }
        let end = end.max(i + 1);
        // HTML allows unquoted attribute values after `=`.
        out.push(
            i..end,
            if after_eq {
                TokenKind::String
            } else {
                TokenKind::Key
            },
        );
        after_eq = false;
        i = end;
    }
    Err(LineState::MarkupTag)
}

/// A quoted attribute value with entity references marked.
fn attribute_value(chars: &[char], range: Range<usize>, out: &mut Out) {
    let mut start = range.start;
    let mut i = range.start;
    while i < range.end {
        if chars[i] == '&' {
            let end = (i + 1..range.end.min(i + 34))
                .find(|&j| !(chars[j] == '#' || chars[j].is_ascii_alphanumeric()));
            if let Some(end) = end
                && end > i + 1
                && chars[end] == ';'
            {
                out.push(start..i, TokenKind::String);
                out.push(i..end + 1, TokenKind::Escape);
                start = end + 1;
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out.push(start..range.end, TokenKind::String);
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    /// `(text, kind)` for every span of `line` lexed from `state`.
    fn tokens(
        language: Language,
        line: &str,
        state: LineState,
    ) -> Vec<(std::string::String, TokenKind)> {
        let chars: Vec<char> = line.chars().collect();
        lex(language, &chars, state)
            .0
            .into_iter()
            .map(|span| (word(&chars, span.chars), span.kind))
            .collect()
    }

    fn has(language: Language, line: &str, text: &str, kind: TokenKind) -> bool {
        tokens(language, line, LineState::Normal)
            .iter()
            .any(|(t, k)| t == text && *k == kind)
    }

    fn end(language: Language, line: &str, state: LineState) -> LineState {
        let chars: Vec<char> = line.chars().collect();
        lex(language, &chars, state).1
    }

    #[test]
    fn toml_keys_values_and_headers() {
        let t = Language::Toml;
        assert_eq!(
            tokens(t, "[[bin.\"x y\"]] # c", LineState::Normal),
            [
                ("[[".into(), Punctuation),
                ("bin".into(), Heading),
                (".".into(), Punctuation),
                ("\"x y\"".into(), Heading),
                ("]]".into(), Punctuation),
                ("# c".into(), Comment),
            ]
        );
        assert_eq!(
            tokens(t, "site.\"tên\" = 'C:\\x' # note", LineState::Normal),
            [
                ("site".into(), Key),
                (".".into(), Punctuation),
                ("\"tên\"".into(), Key),
                ("=".into(), Punctuation),
                ("'C:\\x'".into(), String),
                ("# note".into(), Comment),
            ]
        );
        let line = "a = { b = 1, c.d = \"x\\n\", e = [1.5, -2, inf] }";
        for (text, kind) in [
            ("a", Key),
            ("b", Key),
            ("c", Key),
            ("d", Key),
            ("1", Number),
            ("\"x", String),
            ("\\n", Escape),
            ("1.5", Number),
            ("-2", Number),
            ("inf", Number),
        ] {
            assert!(has(t, line, text, kind), "{text} {kind:?} in {line}");
        }
        assert!(has(t, "on = true", "true", Constant));
        assert!(has(
            t,
            "d = 1979-05-27T07:32:00Z",
            "1979-05-27T07:32:00Z",
            Number
        ));
        assert!(has(
            t,
            "d = 1979-05-27 07:32:00",
            "1979-05-27 07:32:00",
            Number
        ));
        assert!(has(t, "t = 07:32:00", "07:32:00", Number));
        assert!(has(t, "1234 = \"digits key\"", "1234", Key));
        // A float is not a dotted key, an array of arrays is not a header.
        assert!(has(t, "pi = 3.14", "3.14", Number));
        assert!(
            !tokens(t, "  [1, 2],", LineState::Normal)
                .iter()
                .any(|(_, k)| *k == Heading)
        );
    }

    #[test]
    fn toml_multiline_strings_carry_state() {
        let t = Language::Toml;
        assert_eq!(
            end(t, "s = \"\"\"start", LineState::Normal),
            LineState::TripleString('"')
        );
        let state = LineState::TripleString('"');
        assert_eq!(
            tokens(t, "mid = not a key", state),
            [("mid = not a key".into(), String)]
        );
        assert_eq!(end(t, "still \\\"\"\" escaped", state), state);
        assert_eq!(
            tokens(t, "done\"\"\" # c", state),
            [("done\"\"\"".into(), String), ("# c".into(), Comment)]
        );
        assert_eq!(end(t, "done\"\"\"", state), LineState::Normal);
        let literal = LineState::TripleString('\'');
        assert_eq!(end(t, "x = '''raw \\", LineState::Normal), literal);
        assert_eq!(end(t, "C:\\path'''", literal), LineState::Normal);
        // A header is not recognised inside a string that just closed.
        assert!(
            !tokens(t, "\"\"\" [x]", state)
                .iter()
                .any(|(_, k)| *k == Heading)
        );
    }

    #[test]
    fn yaml_keys_and_typed_values() {
        let y = Language::Yaml;
        assert_eq!(
            tokens(y, "  my-key.with_dots: plain value # c", LineState::Normal),
            [
                ("my-key.with_dots".into(), Key),
                (":".into(), Punctuation),
                ("plain value".into(), String),
                ("# c".into(), Comment),
            ]
        );
        assert!(has(y, "\"quoted key\": 'it''s'", "\"quoted key\"", Key));
        assert!(has(y, "\"quoted key\": 'it''s'", "'it''s'", String));
        assert!(has(
            y,
            "url: http://x.vn/#anchor",
            "http://x.vn/#anchor",
            String
        ));
        assert!(has(y, "kind: Deployment", "Deployment", String));
        assert!(has(y, "tên: Việt Nam", "tên", Key));
        assert!(has(y, "tên: Việt Nam", "Việt Nam", String));
        for (value, kind) in [
            ("3", Number),
            ("-0.5e3", Number),
            ("0x1F", Number),
            (".inf", Number),
            ("2026-12-12", Number),
            ("true", Constant),
            ("No", Constant),
            ("~", Constant),
            ("null", Constant),
        ] {
            assert!(has(y, &format!("k: {value}"), value, kind), "{value}");
        }
        assert!(has(y, "- - item", "item", String));
        assert!(has(y, "- name: x", "name", Key));
        assert!(has(y, "base: &anchor", "&anchor", Attribute));
        assert!(has(y, "other: *anchor", "*anchor", Attribute));
        assert!(has(y, "n: !!str 123", "!!str", Attribute));
        assert!(has(y, "n: !!str 123", "123", Number));
        assert!(has(y, "---", "---", Heading));
        assert!(has(y, "%YAML 1.2", "%YAML 1.2", Attribute));
        assert!(has(y, "# only", "# only", Comment));
        // `key:value` without a space is a scalar, not a key.
        assert!(has(y, "key:value", "key:value", String));
        // CRLF lines keep their keys.
        assert!(has(y, "key:\r", "key", Key));
        assert!(has(y, "key: v\r", "v", String));
    }

    #[test]
    fn yaml_flow_collections_and_block_scalars() {
        let y = Language::Yaml;
        let line = "labels: {app: web, \"tier\": 'front', n: 2} # c";
        for (text, kind) in [
            ("labels", Key),
            ("app", Key),
            ("web", String),
            ("\"tier\"", Key),
            ("'front'", String),
            ("n", Key),
            ("2", Number),
            ("# c", Comment),
        ] {
            assert!(has(y, line, text, kind), "{text}");
        }
        assert!(has(y, "- [1, two, true]", "two", String));
        let state = end(y, "  text: |-", LineState::Normal);
        assert_eq!(state, LineState::BlockScalar(2));
        assert_eq!(
            tokens(y, "    key: not a key # nor a comment", state),
            [("key: not a key # nor a comment".into(), String)]
        );
        assert_eq!(end(y, "", state), state, "blank lines stay inside");
        assert_eq!(end(y, "    more", state), state);
        assert_eq!(end(y, "  next: 1", state), LineState::Normal);
        assert!(
            tokens(y, "  next: 1", state)
                .iter()
                .any(|(t, k)| t == "next" && *k == Key)
        );
        assert_eq!(end(y, "- >", LineState::Normal), LineState::BlockScalar(0));
        assert_eq!(
            end(y, "  - |", LineState::Normal),
            LineState::BlockScalar(2)
        );
    }

    #[test]
    fn compose_interpolation_and_environment_items() {
        let y = Language::Yaml;
        assert!(has(
            y,
            "image: \"nginx:${TAG:-1.27}\"",
            "${TAG:-1.27}",
            Attribute
        ));
        assert!(has(y, "image: \"nginx:${TAG:-1.27}\"", "\"nginx:", String));
        assert!(has(y, "image: nginx:$TAG", "$TAG", Attribute));
        assert!(has(y, "  - API_URL=http://api:3000 # c", "API_URL", Key));
        assert!(has(
            y,
            "  - API_URL=http://api:3000 # c",
            "http://api:3000",
            String
        ));
        assert!(has(y, "  - API_URL=http://api:3000 # c", "# c", Comment));
        // Only after a sequence dash, and not for options or numbers.
        assert!(has(y, "API_URL=x", "API_URL=x", String));
        assert!(has(y, "- --flag=x", "--flag=x", String));
        assert!(has(y, "- \"8080:80\"", "\"8080:80\"", String));
    }

    #[test]
    fn config_braces_terminators_and_sections() {
        let c = Language::Config;
        assert_eq!(
            tokens(c, "    listen 80;", LineState::Normal),
            [
                ("listen".into(), Key),
                ("80".into(), Number),
                (";".into(), Punctuation),
            ]
        );
        assert!(has(c, "location / {", "/", String));
        assert!(has(c, "location / {", "{", Punctuation));
        assert!(has(c, "  }", "}", Punctuation));
        assert!(has(c, "server_name a.vn b.vn;", "a.vn b.vn", String));
        assert!(has(c, "<VirtualHost *:80>", "VirtualHost", Keyword));
        assert!(has(c, "</VirtualHost>", "</", Punctuation));
        // INI files keep `;` comments and literal values.
        assert!(has(Language::Ini, "a = b;c", "b;c", String));
    }

    #[test]
    fn ini_family_sections_keys_and_values() {
        assert_eq!(
            tokens(Language::Ini, "[server] ; main", LineState::Normal),
            [
                ("[".into(), Punctuation),
                ("server".into(), Heading),
                ("]".into(), Punctuation),
                ("; main".into(), Comment),
            ]
        );
        let ini = Language::Ini;
        assert!(has(ini, "port=8080", "port", Key));
        assert!(has(ini, "port=8080", "8080", Number));
        assert!(has(ini, "on = yes", "yes", Constant));
        assert!(has(ini, "name: Guinea Note ; c", "Guinea Note", String));
        assert!(has(ini, "name: Guinea Note ; c", "; c", Comment));
        assert!(has(ini, "url = http://x#y", "http://x#y", String));
        // INI paths are literal: no escape spans in quoted values.
        assert!(has(ini, "root = \"C:\\new\"", "\"C:\\new\"", String));
        assert!(has(ini, "path = ${HOME}/bin", "${HOME}", Attribute));
        let env = Language::Env;
        assert!(has(env, "export API_URL=https://x.vn", "export", Keyword));
        assert!(has(env, "export API_URL=https://x.vn", "API_URL", Key));
        assert!(has(
            env,
            "export API_URL=https://x.vn",
            "https://x.vn",
            String
        ));
        assert!(has(env, "MSG=\"a\\nb\"", "\\n", Escape));
        assert!(has(env, "P=$HOME/x", "$HOME", Attribute));
        let config = Language::Config;
        assert!(has(config, "Host example.com", "Host", Key));
        assert!(has(config, "Host example.com", "example.com", String));
        assert!(has(config, "indent_size = 4", "indent_size", Key));
        let props = Language::Properties;
        assert!(has(props, "! bang", "! bang", Comment));
        assert!(has(props, "app.name=Guinea", "app.name", Key));
        assert!(has(props, "a\\:b = c", "a\\:b", Key));
        assert!(has(props, "key value", "key", Key));
        let state = end(props, "long = first \\", LineState::Normal);
        assert_eq!(state, LineState::Continuation);
        assert_eq!(
            tokens(props, "  second", state),
            [("second".into(), String)]
        );
        assert_eq!(end(props, "  second", state), LineState::Normal);
        assert_eq!(
            end(props, "a = b \\\\", LineState::Normal),
            LineState::Normal
        );
    }

    #[test]
    fn markup_tags_attributes_and_text() {
        let x = Language::Xml;
        assert_eq!(
            tokens(
                x,
                "<a:b id=\"1 &amp; 2\" x='y'>Tiếng &lt; Việt</a:b>",
                LineState::Normal
            ),
            [
                ("<".into(), Punctuation),
                ("a:b".into(), Keyword),
                ("id".into(), Key),
                ("=".into(), Punctuation),
                ("\"1 ".into(), String),
                ("&amp;".into(), Escape),
                (" 2\"".into(), String),
                ("x".into(), Key),
                ("=".into(), Punctuation),
                ("'y'".into(), String),
                (">".into(), Punctuation),
                ("&lt;".into(), Escape),
                ("</".into(), Punctuation),
                ("a:b".into(), Keyword),
                (">".into(), Punctuation),
            ]
        );
        assert!(has(x, "<?xml version=\"1.0\"?>", "xml", Attribute));
        assert!(has(x, "<?xml version=\"1.0\"?>", "?>", Punctuation));
        assert!(has(x, "<!DOCTYPE note>", "<!DOCTYPE note>", Attribute));
        assert!(has(x, "<e/>", "/>", Punctuation));
        assert!(!has(x, "a < b && c", "&", Escape));
        assert!(tokens(x, "a < b", LineState::Normal).is_empty());
        assert!(has(
            Language::Html,
            "<input value=plain disabled>",
            "plain",
            String
        ));
        assert!(has(
            Language::Html,
            "<input value=plain disabled>",
            "disabled",
            Key
        ));
    }

    #[test]
    fn markup_constructs_span_lines() {
        let x = Language::Xml;
        assert_eq!(
            end(x, "<!-- open", LineState::Normal),
            LineState::MarkupComment
        );
        assert_eq!(
            tokens(x, "still --> <a>", LineState::MarkupComment)[0],
            ("still -->".into(), Comment)
        );
        assert_eq!(
            end(x, "<![CDATA[ raw <x>", LineState::Normal),
            LineState::Cdata
        );
        let cdata = tokens(x, "<y> ]]><b/>", LineState::Cdata);
        assert_eq!(cdata[0], ("<y> ".into(), String));
        // Adjacent punctuation merges into one span: `]]>` then `<`.
        assert_eq!(cdata[1], ("]]><".into(), Punctuation));
        assert!(cdata.contains(&("b".into(), Keyword)));
        let tag = end(x, "<book id=\"1\"", LineState::Normal);
        assert_eq!(tag, LineState::MarkupTag);
        assert_eq!(
            tokens(x, "  lang=\"vi\">text", tag),
            [
                ("lang".into(), Key),
                ("=".into(), Punctuation),
                ("\"vi\"".into(), String),
                (">".into(), Punctuation),
            ]
        );
        let value = end(x, "<path d=\"M0 0", LineState::Normal);
        assert_eq!(value, LineState::MarkupValue('"'));
        assert_eq!(
            tokens(x, "L 1 1\" fill=\"red\"/>", value)[0],
            ("L 1 1\"".into(), String)
        );
        assert_eq!(end(x, "L 1 1\"/>", value), LineState::Normal);
    }

    /// Deterministic fuzz: spans are ordered, disjoint, in bounds and the
    /// span-free state scan agrees with the full lexer.
    #[test]
    fn spans_are_ordered_and_end_state_agrees() {
        let alphabet: Vec<char> = "ab1 \t=:#;![]{},.\"'\\<>/?&-|*~é\r$_".chars().collect();
        let states = [
            LineState::Normal,
            LineState::TripleString('"'),
            LineState::TripleString('\''),
            LineState::BlockScalar(1),
            LineState::Continuation,
            LineState::MarkupTag,
            LineState::MarkupValue('\''),
            LineState::MarkupComment,
            LineState::Cdata,
            LineState::BlockComment,
        ];
        let languages = [
            Language::Toml,
            Language::Yaml,
            Language::Ini,
            Language::Config,
            Language::Properties,
            Language::Env,
            Language::Xml,
            Language::Html,
            Language::Sql,
            Language::Dockerfile,
        ];
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..4000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let len = (seed % 24) as usize;
            let line: Vec<char> = (0..len)
                .map(|i| alphabet[((seed >> (i % 50)) as usize + i * 7) % alphabet.len()])
                .collect();
            for language in languages {
                for state in states {
                    let (spans, end) = lex(language, &line, state);
                    assert_eq!(end_state(language, &line, state), end);
                    let mut last = 0;
                    for span in &spans {
                        assert!(span.chars.start >= last, "{language:?} {line:?} {spans:?}");
                        assert!(span.chars.start < span.chars.end && span.chars.end <= line.len());
                        last = span.chars.end;
                    }
                }
            }
        }
    }

    #[test]
    fn one_huge_markup_line_does_not_recurse() {
        let line: Vec<char> = "<a b=\"c\">x</a>".repeat(200_000).chars().collect();
        let (spans, end) = lex(Language::Xml, &line, LineState::Normal);
        assert_eq!(end, LineState::Normal);
        assert!(spans.len() > 1_000_000);
    }
}
