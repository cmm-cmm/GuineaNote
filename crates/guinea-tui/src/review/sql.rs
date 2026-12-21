//! SQL review: what a script does at a glance (statements by kind, tables
//! read and written, checks for risky statements), a card per `CREATE TABLE`
//! with keys and relations, each statement laid out clause by clause, and
//! the rows of `INSERT … VALUES` as an interactive grid (`v`).
//!
//! The review never runs SQL; it reads the text with a small lexer that
//! knows strings, quoted names, comments, dollar quoting and parameters of
//! the common dialects (SQLite, PostgreSQL, MySQL, SQL Server).
use super::grid::Grid;
use super::structured::summary_card;
use super::{DataView, OutlineEntry, Writer, code_line};
use crate::{i18n::Locale, theme::Theme, workspace_render::clipped};
use guinea_syntax::{Language, LineState};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const MAX_OUTLINE: usize = super::structured::MAX_OUTLINE;
/// Rows of one `INSERT … VALUES` shown in the overview; the grid has them all.
const SHOWN_VALUES: usize = 12;
/// Rows the grid takes from inserts, across statements of one table.
const MAX_GRID_ROWS: usize = 200_000;
/// A clause shorter than this stays on one line.
const COMPACT: usize = 88;

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

fn label<'a>(locale: Locale, en: &'a str, vi: &'a str) -> &'a str {
    if locale == Locale::Vi { vi } else { en }
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    /// `"name"`, `` `name` `` or `[name]`.
    Quoted,
    Str,
    Num,
    /// `-- …`, `# …` is not taken (it is an operator in PostgreSQL).
    LineComment,
    BlockComment,
    /// `$1`, `?`, `:name`, `@name`.
    Param,
    Punct,
    /// psql meta-command (`\connect db`), a line of its own.
    Meta,
}

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    /// Zero-based source line where the token starts.
    line: usize,
    /// A line break separates it from the previous token.
    line_start: bool,
}

impl Token<'_> {
    fn is(&self, word: &str) -> bool {
        self.kind == Kind::Word && self.text.eq_ignore_ascii_case(word)
    }
    fn is_any(&self, words: &[&str]) -> bool {
        self.kind == Kind::Word && words.iter().any(|w| self.text.eq_ignore_ascii_case(w))
    }
    fn punct(&self, p: &str) -> bool {
        self.kind == Kind::Punct && self.text == p
    }
    fn comment(&self) -> bool {
        matches!(self.kind, Kind::LineComment | Kind::BlockComment)
    }
}

struct Lexed<'a> {
    tokens: Vec<Token<'a>>,
    /// Unterminated string or comment: (line, what).
    unterminated: Option<(usize, &'static str)>,
}

fn lex(text: &str) -> Lexed<'_> {
    let bytes = text.as_bytes();
    // About one token per five bytes of SQL: one allocation, not a dozen.
    let mut tokens = Vec::with_capacity(bytes.len() / 5 + 16);
    let mut unterminated = None;
    let mut i = 0;
    let mut line = 0;
    let mut line_start = true;
    let newlines = |from: usize, to: usize| bytes[from..to].iter().filter(|&&b| b == b'\n').count();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            line_start = true;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let start_line = line;
        let kind;
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            kind = Kind::LineComment;
        } else if b == b'\\' && line_start {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            kind = Kind::Meta;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            match text[i + 2..].find("*/") {
                Some(end) => i += 2 + end + 2,
                None => {
                    i = bytes.len();
                    unterminated.get_or_insert((start_line, "comment"));
                }
            }
            kind = Kind::BlockComment;
        } else if b == b'\'' {
            i += 1;
            loop {
                match bytes.get(i) {
                    None => {
                        unterminated.get_or_insert((start_line, "string"));
                        break;
                    }
                    Some(b'\'') if bytes.get(i + 1) == Some(&b'\'') => i += 2,
                    Some(b'\'') => {
                        i += 1;
                        break;
                    }
                    Some(b'\\') if bytes.get(i + 1) == Some(&b'\'') => i += 2,
                    Some(_) => i += 1,
                }
            }
            kind = Kind::Str;
        } else if b == b'"' || b == b'`' {
            match text[i + 1..].find(b as char) {
                Some(end) => i += 1 + end + 1,
                None => {
                    i = bytes.len();
                    unterminated.get_or_insert((start_line, "name"));
                }
            }
            kind = Kind::Quoted;
        } else if b == b'$' {
            // `$1` parameter, or `$tag$ … $tag$` dollar quoting.
            let tag_end = text[i + 1..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map_or(bytes.len(), |n| i + 1 + n);
            let tag = &text[i + 1..tag_end];
            if bytes.get(tag_end) == Some(&b'$') && !tag.starts_with(|c: char| c.is_ascii_digit()) {
                let delimiter = &text[i..=tag_end];
                match text[tag_end + 1..].find(delimiter) {
                    Some(end) => i = tag_end + 1 + end + delimiter.len(),
                    None => {
                        i = bytes.len();
                        unterminated.get_or_insert((start_line, "string"));
                    }
                }
                kind = Kind::Str;
            } else {
                i = tag_end.max(i + 1);
                kind = Kind::Param;
            }
        } else if b.is_ascii_digit()
            || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'.'
                    || ((bytes[i] == b'+' || bytes[i] == b'-')
                        && matches!(bytes[i - 1], b'e' | b'E')))
            {
                i += 1;
            }
            kind = Kind::Num;
        } else if (b == b':' || b == b'@')
            && bytes
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_' || *c == b'@')
            && !(b == b':' && i > 0 && bytes[i - 1] == b':')
        {
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'@'))
            {
                i += 1;
            }
            kind = Kind::Param;
        } else if b == b'?' {
            i += 1;
            kind = Kind::Param;
        } else if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 {
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || matches!(bytes[i], b'_' | b'$')
                    || bytes[i] >= 0x80)
            {
                i += 1;
            }
            kind = Kind::Word;
        } else {
            const PAIRS: [&str; 11] = [
                "<=", ">=", "<>", "!=", "||", "::", "->", "=>", ":=", "<<", ">>",
            ];
            let two = text.get(i..i + 2).unwrap_or("");
            if text.get(i..i + 3) == Some("->>") {
                i += 3;
            } else if PAIRS.contains(&two) {
                i += 2;
            } else {
                // One scalar (never splits UTF-8; non-ASCII is a word above).
                i += 1;
            }
            kind = Kind::Punct;
        }
        line += newlines(start, i);
        // A line comment of a CRLF file stops before the `\r`: kept, it
        // became `\r\r\n` once the editor wrote the line break back.
        let end =
            if matches!(kind, Kind::LineComment | Kind::Meta) && i > start && bytes[i - 1] == b'\r'
            {
                i - 1
            } else {
                i
            };
        tokens.push(Token {
            kind,
            text: &text[start..end],
            line: start_line,
            line_start,
        });
        line_start = false;
    }
    Lexed {
        tokens,
        unterminated,
    }
}

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

/// Statements as token ranges, without their `;`. Splits on `;` outside
/// parentheses and `BEGIN … END` bodies, and on a T-SQL `GO` line.
fn split<'a, 'b>(tokens: &'b [Token<'a>]) -> Vec<&'b [Token<'a>]> {
    let mut statements = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;
    let mut block = 0i32;
    let mut create = false;
    let mut first = true;
    for (i, t) in tokens.iter().enumerate() {
        if first && !t.comment() {
            create = t.is_any(&["CREATE", "DO"]);
            first = false;
        }
        match t.kind {
            Kind::Punct if t.text == "(" => depth += 1,
            Kind::Punct if t.text == ")" => depth = (depth - 1).max(0),
            Kind::Word if t.is("CASE") => block += 1,
            Kind::Word if create && t.is("BEGIN") => block += 1,
            Kind::Word if t.is("END") && block > 0 => block -= 1,
            _ => {}
        }
        let go =
            t.is("GO") && t.line_start && tokens.get(i + 1).is_none_or(|next| next.line != t.line);
        let end = (t.punct(";") && depth == 0 && block == 0) || go;
        if end || t.kind == Kind::Meta {
            let body = &tokens[start..i];
            if body.iter().any(|t| !t.comment()) {
                statements.push(body);
            }
            if t.kind == Kind::Meta {
                statements.push(&tokens[i..=i]);
            }
            start = i + 1;
            depth = 0;
            block = 0;
            first = true;
        }
    }
    if tokens[start..].iter().any(|t| !t.comment()) {
        statements.push(&tokens[start..]);
    }
    statements
}

/// Name made of `a.b.c` parts starting at `i`; returns it and the next index.
fn name_at(tokens: &[Token<'_>], mut i: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    loop {
        let t = tokens.get(i)?;
        match t.kind {
            Kind::Word | Kind::Quoted => name.push_str(unquote(t.text)),
            _ => return (!name.is_empty()).then_some((name, i)),
        }
        i += 1;
        if tokens.get(i).is_some_and(|t| t.punct(".")) {
            name.push('.');
            i += 1;
        } else {
            return Some((name, i));
        }
    }
}

fn unquote(text: &str) -> &str {
    let b = text.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'"' | b'`') && b[b.len() - 1] == b[0] {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

const NOT_ALIAS: &[&str] = &[
    "WHERE",
    "JOIN",
    "LEFT",
    "RIGHT",
    "FULL",
    "INNER",
    "OUTER",
    "CROSS",
    "NATURAL",
    "ON",
    "USING",
    "GROUP",
    "ORDER",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "UNION",
    "EXCEPT",
    "INTERSECT",
    "SET",
    "VALUES",
    "RETURNING",
    "WINDOW",
    "FETCH",
    "FOR",
    "LATERAL",
    "AS",
    "SELECT",
    "DEFAULT",
    "OUTPUT",
    "WITH",
    "STRAIGHT_JOIN",
    "QUALIFY",
];

#[derive(Default)]
struct Statement {
    kind: String,
    line: usize,
    reads: Vec<String>,
    writes: Vec<String>,
    checks: Vec<Check>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Error,
    Danger,
    Warning,
    Note,
}

struct Check {
    level: Level,
    en: String,
    vi: String,
}

fn check(level: Level, en: impl Into<String>, vi: impl Into<String>) -> Check {
    Check {
        level,
        en: en.into(),
        vi: vi.into(),
    }
}

fn words<'a, 'b>(tokens: &'b [Token<'a>]) -> impl Iterator<Item = (usize, &'b Token<'a>)> {
    tokens.iter().enumerate().filter(|(_, t)| !t.comment())
}

/// Index of the next token after `i` that is not a comment.
fn next_code(tokens: &[Token<'_>], i: usize) -> Option<usize> {
    (i + 1..tokens.len()).find(|&j| !tokens[j].comment())
}

fn kind_of(tokens: &[Token<'_>]) -> String {
    // Only the first words are looked at: no list of every token.
    let mut code = tokens.iter().filter(|t| !t.comment());
    let Some(first) = code.next() else {
        return String::new();
    };
    if first.kind == Kind::Meta {
        return "psql".into();
    }
    let upper = |t: &Token| t.text.to_ascii_uppercase();
    let head = upper(first);
    match head.as_str() {
        "WITH" => {
            // The statement after the CTEs: the first DML word at depth 0
            // that follows a `)` closing a CTE body.
            let mut depth = 0;
            for t in code {
                if t.punct("(") {
                    depth += 1;
                } else if t.punct(")") {
                    depth -= 1;
                } else if depth == 0 && t.is_any(&["SELECT", "INSERT", "UPDATE", "DELETE", "MERGE"])
                {
                    return upper(t);
                }
            }
            "WITH".into()
        }
        "CREATE" | "ALTER" | "DROP" => {
            const SKIP: &[&str] = &[
                "OR",
                "REPLACE",
                "TEMP",
                "TEMPORARY",
                "UNIQUE",
                "UNLOGGED",
                "GLOBAL",
                "LOCAL",
                "MATERIALIZED",
                "VIRTUAL",
                "IF",
                "NOT",
                "EXISTS",
                "DEFINER",
                "ALGORITHM",
                "CLUSTERED",
                "NONCLUSTERED",
                "RECURSIVE",
            ];
            let object = code
                .find(|t| t.kind == Kind::Word && !t.is_any(SKIP) && !t.text.contains('='))
                .map(upper)
                .unwrap_or_default();
            if object.is_empty() {
                head
            } else {
                format!("{head} {object}")
            }
        }
        "INSERT" | "REPLACE" | "UPSERT" => "INSERT".into(),
        "START" | "BEGIN" => "BEGIN".into(),
        "END" => "COMMIT".into(),
        _ => head,
    }
}

fn analyse(tokens: &[Token<'_>], kind: &str, tables: &BTreeMap<String, Table>) -> Statement {
    let mut statement = Statement {
        kind: kind.to_string(),
        line: tokens.iter().find(|t| !t.comment()).map_or(0, |t| t.line),
        ..Default::default()
    };
    let mut ctes = Vec::new();
    // CTE names: `WITH a AS (…), b AS (…)`.
    if tokens
        .iter()
        .find(|t| !t.comment())
        .is_some_and(|t| t.is("WITH"))
    {
        let mut depth = 0;
        let mut expect = true;
        for (i, t) in words(tokens).skip(1) {
            if t.punct("(") {
                depth += 1;
            } else if t.punct(")") {
                depth -= 1;
            } else if depth == 0 && t.punct(",") {
                expect = true;
            } else if depth == 0 && expect && matches!(t.kind, Kind::Word | Kind::Quoted) {
                if t.is("RECURSIVE") {
                    continue;
                }
                if t.is_any(&["SELECT", "INSERT", "UPDATE", "DELETE", "MERGE"]) {
                    break;
                }
                if let Some((name, _)) = name_at(tokens, i) {
                    ctes.push(name.to_ascii_lowercase());
                }
                expect = false;
            }
        }
    }
    let add = |list: &mut Vec<String>, name: String| {
        if !ctes.contains(&name.to_ascii_lowercase()) && !list.contains(&name) {
            list.push(name);
        }
    };
    let code: Vec<usize> = words(tokens).map(|(i, _)| i).collect();
    let mut where_seen = false;
    let mut order_seen = false;
    let mut limit_seen = false;
    let mut depth = 0;
    for (n, &i) in code.iter().enumerate() {
        let t = &tokens[i];
        let after = |k: usize| code.get(n + k).map(|&j| &tokens[j]);
        if t.punct("(") {
            depth += 1;
        } else if t.punct(")") {
            depth -= 1;
        }
        if depth == 0 && t.is("WHERE") {
            where_seen = true;
        }
        if depth == 0 && t.is("ORDER") {
            order_seen = true;
        }
        if depth == 0 && t.is_any(&["LIMIT", "TOP", "FETCH"]) {
            limit_seen = true;
        }
        if t.is_any(&["FROM", "JOIN", "USING"])
            && !(t.is("USING") && after(1).is_some_and(|t| t.punct("(")))
        {
            // `DELETE FROM t` and `MERGE … USING s` write/read; FROM lists
            // may name several tables separated by commas.
            let writes = t.is("FROM") && n > 0 && tokens[code[n - 1]].is("DELETE");
            let mut k = n + 1;
            while let Some(&j) = code.get(k) {
                if tokens[j].is("ONLY") {
                    k += 1;
                    continue;
                }
                if tokens[j].punct("(")
                    || tokens[j].kind == Kind::Param
                    || tokens[j].is_any(NOT_ALIAS)
                {
                    break;
                }
                let Some((name, next)) = name_at(tokens, j) else {
                    break;
                };
                // A function in FROM (`generate_series(…)`) is not a table.
                if tokens.get(next).is_some_and(|t| t.punct("(")) {
                    break;
                }
                if writes {
                    add(&mut statement.writes, name);
                } else {
                    add(&mut statement.reads, name);
                }
                // Skip `AS alias` / `alias`.
                let mut m = code.partition_point(|&x| x < next);
                if code.get(m).is_some_and(|&x| tokens[x].is("AS")) {
                    m += 1;
                }
                if code.get(m).is_some_and(|&x| {
                    matches!(tokens[x].kind, Kind::Word | Kind::Quoted)
                        && !tokens[x].is_any(NOT_ALIAS)
                }) {
                    m += 1;
                }
                if t.is("FROM") && code.get(m).is_some_and(|&x| tokens[x].punct(",")) {
                    k = m + 1;
                    continue;
                }
                break;
            }
        }
        if t.is_any(&["INTO", "UPDATE", "TRUNCATE", "TABLE"]) && depth == 0 {
            let starts = match t.text.to_ascii_uppercase().as_str() {
                "INTO" => {
                    n > 0
                        && tokens[code[n - 1]]
                            .is_any(&["INSERT", "REPLACE", "MERGE", "IGNORE", "OR"])
                        || kind == "INSERT" && n <= 3
                }
                "UPDATE" => n == 0 || kind == "UPDATE" && tokens[code[n - 1]].punct(")"),
                "TRUNCATE" => true,
                "TABLE" => kind.ends_with("TABLE") && n <= 6,
                _ => false,
            };
            if starts {
                let mut k = n + 1;
                while code.get(k).is_some_and(|&j| {
                    tokens[j].is_any(&["TABLE", "IF", "NOT", "EXISTS", "ONLY", "OR", "IGNORE"])
                }) {
                    k += 1;
                }
                if let Some((name, _)) = code.get(k).and_then(|&j| name_at(tokens, j)) {
                    add(&mut statement.writes, name);
                }
            }
        }
        // `= NULL` never matches anything.
        if t.kind == Kind::Punct
            && matches!(t.text, "=" | "<>" | "!=")
            && after(1).is_some_and(|t| t.is("NULL"))
            && !(kind == "UPDATE" && n > 0 && depth == 0 && !where_seen)
        {
            let op = if t.text == "=" {
                "IS NULL"
            } else {
                "IS NOT NULL"
            };
            statement.checks.push(check(
                Level::Warning,
                format!("“{} NULL” is never true; use {op}", t.text),
                format!("“{} NULL” không bao giờ đúng; dùng {op}", t.text),
            ));
        }
        if t.is("JOIN") {
            let kind_word = n > 0 && tokens[code[n - 1]].is_any(&["CROSS", "NATURAL"]);
            // The join condition follows the joined table at the same depth.
            let mut d = 0;
            let mut found = false;
            for &j in &code[n + 1..] {
                let u = &tokens[j];
                if u.punct("(") {
                    d += 1;
                } else if u.punct(")") {
                    if d == 0 {
                        break;
                    }
                    d -= 1;
                } else if d == 0 && u.is_any(&["ON", "USING"]) {
                    found = true;
                    break;
                } else if d == 0
                    && u.is_any(&[
                        "JOIN", "WHERE", "GROUP", "ORDER", "LIMIT", "UNION", "LEFT", "RIGHT",
                        "INNER", "FULL", "CROSS",
                    ])
                {
                    break;
                }
            }
            if !found && !kind_word {
                statement.checks.push(check(
                    Level::Warning,
                    "JOIN without ON or USING pairs every row with every row",
                    "JOIN thiếu ON hoặc USING sẽ ghép mọi dòng với mọi dòng",
                ));
            }
        }
        if t.punct("*")
            && n > 0
            && tokens[code[n - 1]].is("SELECT")
            && depth == 0
            && kind == "SELECT"
        {
            statement.checks.push(check(
                Level::Note,
                "SELECT * returns every column; listing them keeps the result stable",
                "SELECT * lấy mọi cột; liệt kê cột giúp kết quả ổn định",
            ));
        }
    }
    match kind {
        "UPDATE" | "DELETE" if !where_seen => statement.checks.push(check(
            Level::Danger,
            format!("{kind} without WHERE changes every row"),
            format!("{kind} không có WHERE sẽ tác động mọi dòng"),
        )),
        "DROP TABLE" | "DROP DATABASE" | "DROP SCHEMA" | "TRUNCATE" => {
            statement.checks.push(check(
                Level::Danger,
                format!("{kind} removes data for good"),
                format!("{kind} xóa dữ liệu vĩnh viễn"),
            ))
        }
        "SELECT" if limit_seen && !order_seen => statement.checks.push(check(
            Level::Note,
            "LIMIT without ORDER BY may return different rows each time",
            "LIMIT không có ORDER BY có thể trả về dòng khác nhau mỗi lần",
        )),
        "INSERT" => {
            // `INSERT INTO t VALUES` with no column list depends on column order.
            let into = code.iter().position(|&i| tokens[i].is("INTO"));
            if let Some(p) = into
                && let Some((_, next)) = code.get(p + 1).and_then(|&j| name_at(tokens, j))
                && let Some(after) = next_code(tokens, next.saturating_sub(1))
                    .filter(|&a| a >= next)
                    .or(Some(next))
                && tokens
                    .get(after)
                    .is_some_and(|t| t.is_any(&["VALUES", "SELECT"]))
            {
                let known = statement
                    .writes
                    .first()
                    .and_then(|name| tables.get(&name.to_ascii_lowercase()))
                    .is_some();
                statement.checks.push(check(
                    Level::Note,
                    if known {
                        "INSERT without a column list relies on the table's column order"
                    } else {
                        "INSERT without a column list relies on column order"
                    },
                    "INSERT không ghi danh sách cột sẽ phụ thuộc thứ tự cột",
                ));
            }
        }
        _ => {}
    }
    let mut depth = 0i32;
    for t in tokens {
        if t.punct("(") {
            depth += 1;
        } else if t.punct(")") {
            depth -= 1;
            if depth < 0 {
                break;
            }
        }
    }
    if depth != 0 {
        statement.checks.push(check(
            Level::Error,
            if depth > 0 {
                "A parenthesis is not closed"
            } else {
                "A closing parenthesis has no opening one"
            },
            if depth > 0 {
                "Có dấu ngoặc mở chưa đóng"
            } else {
                "Có dấu ngoặc đóng không có ngoặc mở"
            },
        ));
    }
    statement.checks.sort_by_key(|c| c.level);
    statement.checks.dedup_by(|a, b| a.en == b.en);
    statement
}

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

#[derive(Default, Clone)]
struct Column {
    name: String,
    kind: String,
    primary: bool,
    not_null: bool,
    unique: bool,
    auto: bool,
    default: Option<String>,
    references: Option<String>,
}

#[derive(Default, Clone)]
struct Table {
    name: String,
    line: usize,
    columns: Vec<Column>,
    indexes: Vec<String>,
}

const CONSTRAINT_WORDS: &[&str] = &[
    "NOT",
    "NULL",
    "PRIMARY",
    "UNIQUE",
    "DEFAULT",
    "REFERENCES",
    "CHECK",
    "CONSTRAINT",
    "GENERATED",
    "AUTO_INCREMENT",
    "AUTOINCREMENT",
    "COLLATE",
    "IDENTITY",
    "COMMENT",
    "ON",
    "KEY",
    "AS",
    "CHARACTER",
    "CHARSET",
];

/// Text of tokens joined the way the formatter joins them.
fn joined(tokens: &[Token<'_>]) -> String {
    let mut out = String::new();
    let mut prev: Option<&Token> = None;
    for t in tokens.iter().filter(|t| !t.comment()) {
        if let Some(p) = prev
            && space_between(p, t)
        {
            out.push(' ');
        }
        out.push_str(t.text);
        prev = Some(t);
    }
    out
}

/// Split `tokens` on commas at depth 0.
fn items<'a, 'b>(tokens: &'b [Token<'a>]) -> Vec<&'b [Token<'a>]> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, t) in tokens.iter().enumerate() {
        if t.punct("(") {
            depth += 1;
        } else if t.punct(")") {
            depth -= 1;
        } else if depth == 0 && t.punct(",") {
            out.push(&tokens[start..i]);
            start = i + 1;
        }
    }
    if start < tokens.len() {
        out.push(&tokens[start..]);
    }
    out
}

/// Inside of the parentheses opening at `open`, and the index after `)`.
fn parenthesised<'a, 'b>(tokens: &'b [Token<'a>], open: usize) -> Option<(&'b [Token<'a>], usize)> {
    if !tokens.get(open)?.punct("(") {
        return None;
    }
    let mut depth = 0;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        if t.punct("(") {
            depth += 1;
        } else if t.punct(")") {
            depth -= 1;
            if depth == 0 {
                return Some((&tokens[open + 1..i], i + 1));
            }
        }
    }
    None
}

fn name_list(tokens: &[Token<'_>]) -> Vec<String> {
    items(tokens)
        .into_iter()
        .filter_map(|item| {
            item.iter()
                .find(|t| matches!(t.kind, Kind::Word | Kind::Quoted))
                .map(|t| unquote(t.text).to_string())
        })
        .collect()
}

fn create_table(tokens: &[Token<'_>]) -> Option<Table> {
    let code: Vec<Token> = tokens.iter().filter(|t| !t.comment()).copied().collect();
    let at = code.iter().position(|t| t.is("TABLE"))?;
    let mut i = at + 1;
    while code
        .get(i)
        .is_some_and(|t| t.is_any(&["IF", "NOT", "EXISTS"]))
    {
        i += 1;
    }
    let (name, next) = name_at(&code, i)?;
    let (body, _) = parenthesised(&code, next)?;
    let mut table = Table {
        name,
        line: code.first().map_or(0, |t| t.line),
        ..Default::default()
    };
    let mut foreign = Vec::new();
    for item in items(body) {
        let Some(first) = item.first() else { continue };
        if first.is_any(&[
            "CONSTRAINT",
            "PRIMARY",
            "FOREIGN",
            "UNIQUE",
            "CHECK",
            "KEY",
            "INDEX",
            "EXCLUDE",
        ]) {
            let p = item.iter().position(|t| t.punct("("));
            let columns = p
                .and_then(|p| parenthesised(item, p))
                .map(|(inner, _)| name_list(inner))
                .unwrap_or_default();
            let has = |w: &str| item.iter().any(|t| t.is(w));
            if has("PRIMARY") {
                foreign.push((columns, None, "pk"));
            } else if has("FOREIGN") {
                let r = item.iter().position(|t| t.is("REFERENCES"));
                let target = r.and_then(|r| {
                    let (table, next) = name_at(item, r + 1)?;
                    let col = parenthesised(item, next)
                        .map(|(inner, _)| name_list(inner).join(", "))
                        .unwrap_or_default();
                    Some(if col.is_empty() {
                        table
                    } else {
                        format!("{table}.{col}")
                    })
                });
                foreign.push((columns, target, "fk"));
            } else if has("UNIQUE") {
                foreign.push((columns, None, "unique"));
            }
            continue;
        }
        if !matches!(first.kind, Kind::Word | Kind::Quoted) || first.is("LIKE") {
            continue;
        }
        let mut column = Column {
            name: unquote(first.text).to_string(),
            ..Default::default()
        };
        let rest = &item[1..];
        let type_end = rest
            .iter()
            .position(|t| t.is_any(CONSTRAINT_WORDS))
            .unwrap_or(rest.len());
        column.kind = joined(&rest[..type_end]);
        let upper = column.kind.to_ascii_uppercase();
        column.auto = upper.contains("SERIAL");
        let tail = &rest[type_end..];
        let mut k = 0;
        while k < tail.len() {
            let t = &tail[k];
            if t.is("PRIMARY") {
                column.primary = true;
                column.not_null = true;
            } else if t.is("NOT") && tail.get(k + 1).is_some_and(|t| t.is("NULL")) {
                column.not_null = true;
                k += 1;
            } else if t.is("UNIQUE") {
                column.unique = true;
            } else if t.is_any(&["AUTO_INCREMENT", "AUTOINCREMENT", "IDENTITY"])
                || t.is("GENERATED") && tail.iter().any(|t| t.is("IDENTITY"))
            {
                column.auto = true;
            } else if t.is("DEFAULT") {
                let end = tail[k + 1..]
                    .iter()
                    .position(|t| t.is_any(CONSTRAINT_WORDS) && !t.is("NULL"))
                    .map_or(tail.len(), |p| k + 1 + p);
                column.default = Some(joined(&tail[k + 1..end]));
                k = end;
                continue;
            } else if t.is("REFERENCES")
                && let Some((target, next)) = name_at(tail, k + 1)
            {
                let col = parenthesised(tail, next)
                    .map(|(inner, _)| name_list(inner).join(", "))
                    .unwrap_or_default();
                column.references = Some(if col.is_empty() {
                    target
                } else {
                    format!("{target}.{col}")
                });
            }
            k += 1;
        }
        table.columns.push(column);
    }
    for (columns, target, what) in foreign {
        for name in &columns {
            if let Some(column) = table
                .columns
                .iter_mut()
                .find(|c| c.name.eq_ignore_ascii_case(name))
            {
                match what {
                    "pk" => {
                        column.primary = true;
                        column.not_null = true;
                    }
                    "unique" if columns.len() == 1 => column.unique = true,
                    "fk" if columns.len() == 1 => column.references = target.clone(),
                    _ => {}
                }
            }
        }
    }
    Some(table)
}

/// `ALTER TABLE t ADD [COLUMN] c type …` and `CREATE INDEX i ON t (…)`.
fn alter_schema(tokens: &[Token<'_>], kind: &str, tables: &mut BTreeMap<String, Table>) {
    let code: Vec<Token> = tokens.iter().filter(|t| !t.comment()).copied().collect();
    if kind == "ALTER TABLE" {
        let Some(at) = code.iter().position(|t| t.is("TABLE")) else {
            return;
        };
        let mut i = at + 1;
        while code
            .get(i)
            .is_some_and(|t| t.is_any(&["IF", "EXISTS", "ONLY"]))
        {
            i += 1;
        }
        let Some((name, mut next)) = name_at(&code, i) else {
            return;
        };
        let Some(table) = tables.get_mut(&name.to_ascii_lowercase()) else {
            return;
        };
        if !code.get(next).is_some_and(|t| t.is("ADD")) {
            return;
        }
        next += 1;
        if code.get(next).is_some_and(|t| t.is("COLUMN")) {
            next += 1;
        }
        if code.get(next).is_some_and(|t| {
            t.is_any(&[
                "CONSTRAINT",
                "PRIMARY",
                "FOREIGN",
                "UNIQUE",
                "CHECK",
                "INDEX",
                "KEY",
            ])
        }) {
            // Apply the constraint directly to the known columns.
            let item = &code[next..];
            let p = item.iter().position(|t| t.punct("("));
            let columns = p
                .and_then(|p| parenthesised(item, p))
                .map(|(inner, _)| name_list(inner))
                .unwrap_or_default();
            let target = item.iter().position(|t| t.is("REFERENCES")).and_then(|r| {
                let (target, next) = name_at(item, r + 1)?;
                let col = parenthesised(item, next)
                    .map(|(inner, _)| name_list(inner).join(", "))
                    .unwrap_or_default();
                Some(if col.is_empty() {
                    target
                } else {
                    format!("{target}.{col}")
                })
            });
            for name in &columns {
                if let Some(column) = table
                    .columns
                    .iter_mut()
                    .find(|c| c.name.eq_ignore_ascii_case(name))
                {
                    if item.iter().any(|t| t.is("PRIMARY")) {
                        column.primary = true;
                    } else if target.is_some() && columns.len() == 1 {
                        column.references = target.clone();
                    } else if item.iter().any(|t| t.is("UNIQUE")) && columns.len() == 1 {
                        column.unique = true;
                    }
                }
            }
            return;
        }
        let mut fake: Vec<Token> = vec![
            Token {
                kind: Kind::Word,
                text: "TABLE",
                line: 0,
                line_start: false,
            },
            Token {
                kind: Kind::Word,
                text: "t",
                line: 0,
                line_start: false,
            },
            Token {
                kind: Kind::Punct,
                text: "(",
                line: 0,
                line_start: false,
            },
        ];
        fake.extend_from_slice(&code[next..]);
        fake.push(Token {
            kind: Kind::Punct,
            text: ")",
            line: 0,
            line_start: false,
        });
        if let Some(parsed) = create_table(&fake) {
            for column in parsed.columns {
                if !table
                    .columns
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(&column.name))
                {
                    table.columns.push(column);
                }
            }
        }
    } else if kind == "CREATE INDEX" {
        let unique = code.iter().take(3).any(|t| t.is("UNIQUE"));
        let Some(on) = code.iter().position(|t| t.is("ON")) else {
            return;
        };
        let Some((target, next)) = name_at(&code, on + 1) else {
            return;
        };
        let mut open = next;
        if code.get(open).is_some_and(|t| t.is("USING")) {
            open += 2;
        }
        let columns = parenthesised(&code, open)
            .map(|(inner, _)| {
                items(inner)
                    .into_iter()
                    .map(joined)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let index_name = code
            .iter()
            .skip(1)
            .take_while(|t| !t.is("ON"))
            .filter(|t| {
                matches!(t.kind, Kind::Word | Kind::Quoted)
                    && !t.is_any(&["UNIQUE", "INDEX", "IF", "NOT", "EXISTS", "CONCURRENTLY"])
            })
            .last()
            .map(|t| unquote(t.text).to_string());
        if let Some(table) = tables.get_mut(&target.to_ascii_lowercase()) {
            let mut text = format!("({columns})");
            if unique {
                text = format!("UNIQUE {text}");
            }
            if let Some(name) = index_name {
                text = format!("{name} {text}");
            }
            table.indexes.push(text);
        }
    }
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

fn space_between(prev: &Token<'_>, t: &Token<'_>) -> bool {
    if prev.kind == Kind::LineComment {
        return true;
    }
    if t.kind == Kind::Punct && matches!(t.text, "," | ")" | "." | ";" | "::" | "]") {
        return false;
    }
    if prev.kind == Kind::Punct && matches!(prev.text, "(" | "." | "::" | "[") {
        return false;
    }
    if t.punct("(") {
        // Keep the author's choice when both come from the source text:
        // `users (id)` stays apart, `count(id)` stays together.
        let end = prev.text.as_ptr() as usize + prev.text.len();
        let start = t.text.as_ptr() as usize;
        if start >= end && start - end < 4096 && prev.kind != Kind::Punct {
            return start > end;
        }
        // Function calls and types hug their parenthesis; keywords do not.
        return match prev.kind {
            Kind::Word => prev.is_any(&[
                "IN",
                "VALUES",
                "AS",
                "ON",
                "AND",
                "OR",
                "NOT",
                "EXISTS",
                "FROM",
                "JOIN",
                "USING",
                "WHERE",
                "SELECT",
                "INTO",
                "OVER",
                "ANY",
                "ALL",
                "SOME",
                "THEN",
                "ELSE",
                "WHEN",
                "RETURNS",
                "TABLE",
                "BY",
                "SET",
                "WITH",
                "UNION",
                "EXCEPT",
                "INTERSECT",
                "IS",
                "LIKE",
                "BETWEEN",
                "CHECK",
                "KEY",
                "REFERENCES",
                "RETURN",
                "CASE",
                "DEFAULT",
                "LATERAL",
                "ROW",
                "FILTER",
                "WITHIN",
            ]),
            Kind::Quoted | Kind::Param => false,
            Kind::Punct => !matches!(prev.text, "(" | "[" | "." | "::"),
            _ => true,
        };
    }
    if t.punct("[") {
        return !matches!(prev.kind, Kind::Word | Kind::Quoted | Kind::Param) && !prev.punct(")");
    }
    true
}

/// Clause heads, as the words they start with. `JOIN` heads are indented.
fn clause_head(tokens: &[Token<'_>], i: usize) -> Option<(usize, bool)> {
    let t = &tokens[i];
    if t.kind != Kind::Word {
        return None;
    }
    let next = next_code(tokens, i).map(|j| &tokens[j]);
    let upper = t.text.to_ascii_uppercase();
    let head = match upper.as_str() {
        "SELECT" | "FROM" | "WHERE" | "HAVING" | "LIMIT" | "OFFSET" | "VALUES" | "SET"
        | "RETURNING" | "WINDOW" | "UNION" | "INTERSECT" | "EXCEPT" | "QUALIFY" => (1, false),
        "GROUP" | "ORDER" if next.is_some_and(|n| n.is("BY")) => (2, false),
        "INSERT" | "DELETE" | "UPDATE" | "MERGE" => (1, false),
        "FETCH" if next.is_some_and(|n| n.is_any(&["FIRST", "NEXT"])) => (1, false),
        "JOIN" => (1, true),
        "LEFT" | "RIGHT" | "FULL" | "INNER" | "CROSS" | "NATURAL"
            if next.is_some_and(|n| n.is_any(&["JOIN", "OUTER", "INNER", "LEFT", "RIGHT"])) =>
        {
            (1, true)
        }
        "ON" if next.is_some_and(|n| n.is("CONFLICT")) => (2, false),
        "WHEN" if next.is_some_and(|n| n.is_any(&["MATCHED", "NOT"])) => (1, true),
        _ => return None,
    };
    Some(head)
}

struct Clause<'a, 'b> {
    indent: bool,
    tokens: &'b [Token<'a>],
}

/// The statement as clauses at depth 0.
fn clauses<'a, 'b>(tokens: &'b [Token<'a>]) -> Vec<Clause<'a, 'b>> {
    let mut out: Vec<Clause> = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    let mut indent = false;
    let mut skip_until = 0;
    for i in 0..tokens.len() {
        let t = &tokens[i];
        if t.punct("(") {
            depth += 1;
        } else if t.punct(")") {
            depth -= 1;
        }
        if depth != 0 || i < skip_until || i == 0 {
            continue;
        }
        // `UNION ALL`, `INSERT INTO`, `LEFT OUTER JOIN` stay one head.
        if let Some((_, nested)) = clause_head(tokens, i) {
            let prev = tokens[..i].iter().rev().find(|t| !t.comment());
            let continues = prev.is_some_and(|p| {
                p.is_any(&[
                    "LEFT",
                    "RIGHT",
                    "FULL",
                    "INNER",
                    "CROSS",
                    "NATURAL",
                    "OUTER",
                    "UNION",
                    "EXCEPT",
                    "INTERSECT",
                    "DISTINCT",
                    "INSERT",
                    "DELETE",
                    "FOR",
                    "ON",
                    "DO",
                    "BY",
                ]) || (t.is("SELECT") && p.punct("("))
                    || (t.is("SET") && p.is_any(&["UPDATE", "DO", "THEN"]))
                    || (t.is("UPDATE") && p.is_any(&["DO", "THEN", "FOR"]))
                    || (t.is("DELETE") && p.is("THEN"))
            }) || (t.is("SET")
                && prev.is_some_and(|p| p.kind == Kind::Word)
                && tokens[..i].iter().filter(|t| !t.comment()).count() == 2
                && tokens[0].is("UPDATE")
                && false);
            if continues {
                continue;
            }
            out.push(Clause {
                indent,
                tokens: &tokens[start..i],
            });
            start = i;
            indent = nested;
            skip_until = i + 1;
        }
    }
    out.push(Clause {
        indent,
        tokens: &tokens[start..],
    });
    out.retain(|c| !c.tokens.is_empty());
    out
}

/// Lines of one clause: one line when short, else one item per line.
fn clause_lines(
    clause: &Clause<'_, '_>,
    limit: usize,
    max_rows: usize,
    values: &mut usize,
    out: &mut Vec<String>,
) {
    let pad = if clause.indent { "  " } else { "" };
    let tokens = clause.tokens;
    let inline = joined(tokens);
    let has_line_comment = tokens.iter().any(|t| t.kind == Kind::LineComment);
    if pad.len() + inline.len() <= limit && !has_line_comment {
        out.push(format!("{pad}{inline}"));
        return;
    }
    // Head words up to the first body token.
    let head_len = tokens
        .iter()
        .take_while(|t| {
            t.is_any(&[
                "SELECT",
                "DISTINCT",
                "ALL",
                "FROM",
                "WHERE",
                "HAVING",
                "GROUP",
                "ORDER",
                "BY",
                "VALUES",
                "SET",
                "RETURNING",
                "LEFT",
                "RIGHT",
                "FULL",
                "INNER",
                "OUTER",
                "CROSS",
                "NATURAL",
                "JOIN",
                "ON",
                "CONFLICT",
                "UNION",
                "INTERSECT",
                "EXCEPT",
                "LIMIT",
                "OFFSET",
            ]) && !t.is("ON")
        })
        .count()
        .max(1)
        .min(tokens.len());
    let is_values = tokens[0].is("VALUES");
    let head = joined(&tokens[..head_len]);
    let body = &tokens[head_len..];
    out.push(format!("{pad}{head}"));
    let inner = format!("{pad}  ");
    // Items: commas at depth 0, or AND/OR at depth 0 for conditions.
    let mut current = String::new();
    let mut depth = 0;
    let mut between = false;
    let mut prev: Option<&Token> = None;
    let mut shown_rows = 0;
    let flush = |current: &mut String, out: &mut Vec<String>| {
        if !current.trim().is_empty() {
            out.push(format!("{inner}{}", current.trim_end()));
        }
        current.clear();
    };
    for (k, t) in body.iter().enumerate() {
        if t.punct("(") {
            depth += 1;
        } else if t.punct(")") {
            depth -= 1;
        }
        if depth == 0 && t.is("BETWEEN") {
            between = true;
        }
        let breaks_before = if depth == 0 && t.is_any(&["AND", "OR"]) {
            // `BETWEEN a AND b` keeps its AND.
            !(t.is("AND") && std::mem::take(&mut between))
        } else {
            false
        };
        if breaks_before && !current.trim().is_empty() {
            flush(&mut current, out);
            prev = None;
        }
        if let Some(p) = prev
            && space_between(p, t)
        {
            current.push(' ');
        }
        current.push_str(t.text);
        prev = Some(t);
        if t.kind == Kind::LineComment {
            flush(&mut current, out);
            prev = None;
            continue;
        }
        if depth == 0 && t.punct(",") {
            if is_values {
                shown_rows += 1;
                if shown_rows >= max_rows {
                    let rest = items(&body[k + 1..]).len();
                    *values += rest;
                    flush(&mut current, out);
                    out.push(format!("{inner}… {{more}}{rest}"));
                    return;
                }
            }
            flush(&mut current, out);
            prev = None;
        }
    }
    flush(&mut current, out);
}

/// `CREATE TABLE name (` with one definition per line.
fn create_lines(tokens: &[Token<'_>], limit: usize, out: &mut Vec<String>) -> bool {
    let code: Vec<Token> = tokens
        .iter()
        .filter(|t| t.kind != Kind::LineComment)
        .copied()
        .collect();
    let Some(open) = code.iter().position(|t| t.punct("(")) else {
        return false;
    };
    let Some((body, after)) = parenthesised(&code, open) else {
        return false;
    };
    let head = joined(&code[..open]);
    let tail = joined(&code[after..]);
    let inline = joined(&code);
    if inline.len() <= limit {
        out.push(inline);
        return true;
    }
    out.push(format!("{head} ("));
    let defs = items(body);
    let last = defs.len().saturating_sub(1);
    for (i, def) in defs.into_iter().enumerate() {
        out.push(format!(
            "  {}{}",
            joined(def),
            if i < last { "," } else { "" }
        ));
    }
    out.push(if tail.is_empty() {
        ")".into()
    } else {
        format!(") {tail}")
    });
    true
}

/// The statement laid out clause by clause, the first rows of a long
/// `VALUES` list only.
fn layout(tokens: &[Token<'_>], kind: &str, limit: usize) -> (Vec<String>, usize) {
    layout_rows(tokens, kind, limit, SHOWN_VALUES)
}

fn layout_rows(
    tokens: &[Token<'_>],
    kind: &str,
    limit: usize,
    max_rows: usize,
) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let mut more = 0;
    let code_start = tokens.iter().position(|t| !t.comment()).unwrap_or(0);
    let body = &tokens[code_start..];
    if body.first().is_some_and(|t| t.kind == Kind::Meta) {
        out.push(body[0].text.to_string());
        return (out, 0);
    }
    if (kind == "CREATE TABLE"
        || kind.starts_with("CREATE") && body.iter().all(|t| !t.is("SELECT")))
        && create_lines(body, limit, &mut out)
    {
        return (out, 0);
    }
    let dml = matches!(
        kind,
        "SELECT" | "INSERT" | "UPDATE" | "DELETE" | "MERGE" | "WITH"
    ) || kind.starts_with("CREATE") && body.iter().any(|t| t.is("SELECT"));
    if !dml {
        let inline = joined(body);
        if inline.len() <= limit && !body.iter().any(|t| t.kind == Kind::LineComment) {
            out.push(inline);
        } else {
            // Keep the author's line breaks for procedural or unknown code.
            let mut line = String::new();
            let mut prev: Option<&Token> = None;
            for t in body {
                if t.line_start && !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                    prev = None;
                }
                if let Some(p) = prev
                    && space_between(p, t)
                {
                    line.push(' ');
                }
                line.push_str(t.text);
                prev = Some(t);
            }
            if !line.is_empty() {
                out.push(line);
            }
        }
        return (out, 0);
    }
    for clause in clauses(body) {
        clause_lines(&clause, limit, max_rows, &mut more, &mut out);
    }
    (out, more)
}

/// The whole script laid out for the editor: each statement clause by
/// clause (every `VALUES` row kept), a blank line between statements, the
/// author's comments where they were. A statement whose layout would drop or
/// change a token (a comment inside it, say) keeps its own text. Only
/// whitespace changes; the tokens are checked to make sure.
pub(crate) fn format_sql(text: &str) -> Result<String, crate::format::Problem> {
    use crate::format::Problem;
    let lexed = lex(text);
    if let Some((line, what)) = lexed.unterminated {
        return Err(Problem::Invalid {
            line: line + 1,
            column: 1,
            what: match what {
                "string" => "unterminated string",
                "comment" => "unterminated comment",
                _ => "unterminated quoted name",
            },
        });
    }
    let tokens = &lexed.tokens;
    let index_of = |slice: &[Token<'_>]| {
        (slice.as_ptr() as usize - tokens.as_ptr() as usize) / std::mem::size_of::<Token>()
    };
    let same = |a: &[Token<'_>], b: &[Token<'_>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.text == y.text)
    };
    let mut lines: Vec<String> = Vec::new();
    // Tokens outside statements: `;`, `GO`, comments after the last one.
    let gap = |slice: &[Token<'_>], lines: &mut Vec<String>| {
        for t in slice {
            match lines.last_mut() {
                Some(last) if t.punct(";") => last.push(';'),
                Some(last) if t.comment() && !t.line_start => {
                    last.push(' ');
                    last.push_str(t.text);
                }
                _ => lines.extend(t.text.lines().map(str::to_string)),
            }
        }
    };
    let mut next = 0;
    for statement in split(tokens) {
        let start = index_of(statement);
        gap(&tokens[next..start], &mut lines);
        next = start + statement.len();
        let code = statement
            .iter()
            .position(|t| !t.comment())
            .unwrap_or(statement.len());
        let mut first = true;
        for comment in &statement[..code] {
            if !comment.line_start
                && let Some(last) = lines.last_mut()
            {
                last.push(' ');
                last.push_str(comment.text);
                continue;
            }
            if first && !lines.is_empty() {
                lines.push(String::new());
            }
            first = false;
            lines.extend(comment.text.lines().map(str::to_string));
        }
        let body = &statement[code..];
        if body.is_empty() {
            continue;
        }
        if first && !lines.is_empty() {
            lines.push(String::new());
        }
        let (laid, _) = layout_rows(body, &kind_of(body), COMPACT, usize::MAX);
        let joined = laid.join("\n");
        let again = lex(&joined);
        if again.unterminated.is_none() && same(&again.tokens, body) {
            lines.extend(laid);
        } else {
            // The author's own text for this statement.
            let from = body[0].text.as_ptr() as usize - text.as_ptr() as usize;
            let last = body[body.len() - 1].text;
            let to = last.as_ptr() as usize - text.as_ptr() as usize + last.len();
            lines.extend(text[from..to].lines().map(|l| l.trim_end().to_string()));
        }
    }
    gap(&tokens[next..], &mut lines);
    let out = lines.join("\n");
    let again = lex(&out);
    if again.unterminated.is_some() || !same(&again.tokens, tokens) {
        return Err(Problem::Unsafe);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// INSERT rows
// ---------------------------------------------------------------------------

fn literal(tokens: &[Token<'_>]) -> Value {
    let code: Vec<&Token> = tokens.iter().filter(|t| !t.comment()).collect();
    match code.as_slice() {
        [t] if t.kind == Kind::Str && t.text.starts_with('\'') => {
            let inner = &t.text[1..];
            let inner = inner.strip_suffix('\'').unwrap_or(inner);
            Value::String(inner.replace("''", "'"))
        }
        [t] if t.kind == Kind::Num => t
            .text
            .parse::<i64>()
            .map(Value::from)
            .or_else(|_| {
                t.text.parse::<f64>().map(|f| {
                    serde_json::Number::from_f64(f)
                        .map_or(Value::String(t.text.into()), Value::Number)
                })
            })
            .unwrap_or_else(|_| Value::String(t.text.into())),
        [sign, t] if sign.punct("-") && t.kind == Kind::Num => {
            match literal(&tokens[tokens.len() - 1..]) {
                Value::Number(n) => n
                    .as_i64()
                    .map(|i| Value::from(-i))
                    .or_else(|| {
                        n.as_f64()
                            .and_then(|f| serde_json::Number::from_f64(-f))
                            .map(Value::Number)
                    })
                    .unwrap_or(Value::Null),
                other => other,
            }
        }
        [t] if t.is("NULL") => Value::Null,
        [t] if t.is("TRUE") => Value::Bool(true),
        [t] if t.is("FALSE") => Value::Bool(false),
        _ => Value::String(joined(tokens)),
    }
}

/// Rows inserted with `VALUES`, by table, as JSON records.
fn insert_rows(
    tokens: &[Token<'_>],
    tables: &BTreeMap<String, Table>,
    rows: &mut BTreeMap<String, (String, Vec<Value>)>,
) {
    let code: Vec<Token> = tokens.iter().filter(|t| !t.comment()).copied().collect();
    let Some(into) = code.iter().position(|t| t.is("INTO")) else {
        return;
    };
    let Some((name, mut next)) = name_at(&code, into + 1) else {
        return;
    };
    let mut columns = parenthesised(&code, next)
        .map(|(inner, after)| {
            next = after;
            name_list(inner)
        })
        .unwrap_or_default();
    if !code
        .get(next)
        .is_some_and(|t| t.is_any(&["VALUES", "VALUE"]))
    {
        return;
    }
    if columns.is_empty()
        && let Some(table) = tables.get(&name.to_ascii_lowercase())
    {
        columns = table.columns.iter().map(|c| c.name.clone()).collect();
    }
    let entry = rows
        .entry(name.to_ascii_lowercase())
        .or_insert_with(|| (name.clone(), Vec::new()));
    let mut i = next + 1;
    while entry.1.len() < MAX_GRID_ROWS {
        let Some((tuple, after)) = parenthesised(&code, i) else {
            break;
        };
        let mut record = Map::new();
        for (n, value) in items(tuple).into_iter().enumerate() {
            let key = columns
                .get(n)
                .cloned()
                .unwrap_or_else(|| format!("column{}", n + 1));
            record.insert(key, literal(value));
        }
        entry.1.push(Value::Object(record));
        if code.get(after).is_some_and(|t| t.punct(",")) {
            i = after + 1;
        } else {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn level_style(level: Level, theme: Theme) -> (Style, &'static str) {
    let (color, mark) = match level {
        Level::Error => (theme.danger, " ! "),
        Level::Danger => (theme.danger, " ! "),
        Level::Warning => (theme.warm, " ! "),
        Level::Note => (theme.key, " i "),
    };
    (
        Style::default()
            .fg(theme.canvas)
            .bg(color)
            .add_modifier(Modifier::BOLD),
        mark,
    )
}

fn section(writer: &mut Writer, text: &str, theme: Theme) -> usize {
    writer.blank();
    let row = writer.lines.len();
    let width = writer.width;
    let title = clipped(text, width.saturating_sub(4));
    let used = Line::from(title.as_str()).width() + 3;
    writer.row(Line::from(vec![
        Span::styled("── ", fg(theme.line)),
        Span::styled(title, bold(theme.accent)),
        Span::styled(
            format!(" {}", "─".repeat(width.saturating_sub(used + 1).min(80))),
            fg(theme.line),
        ),
    ]));
    row
}

fn plural(count: usize, en: &str) -> String {
    if count == 1 {
        format!("1 {en}")
    } else {
        format!("{count} {en}s")
    }
}

fn table_card(writer: &mut Writer, table: &Table, theme: Theme) {
    let locale = writer.locale;
    let width = writer.width;
    let card_w = width.min(96);
    let inner = card_w.saturating_sub(4);
    let title = format!(
        "{} · {}",
        table.name,
        if locale == Locale::Vi {
            format!("{} cột", table.columns.len())
        } else {
            plural(table.columns.len(), "column")
        }
    );
    let title = clipped(&title, card_w.saturating_sub(6));
    let fill = card_w.saturating_sub(Line::from(title.as_str()).width() + 5);
    writer.row(Line::from(vec![
        Span::styled("╭─ ", fg(theme.accent)),
        Span::styled(title, bold(theme.accent)),
        Span::styled(format!(" {}╮", "─".repeat(fill)), fg(theme.accent)),
    ]));
    let name_w = table
        .columns
        .iter()
        .map(|c| Line::from(c.name.as_str()).width())
        .max()
        .unwrap_or(0)
        .clamp(4, 24)
        .min(inner / 3);
    let type_w = table
        .columns
        .iter()
        .map(|c| c.kind.len())
        .max()
        .unwrap_or(0)
        .clamp(4, 22)
        .min(inner / 4);
    let side = |line: Vec<Span<'static>>, used: usize| {
        let mut spans = vec![Span::styled("│ ", fg(theme.accent))];
        spans.extend(line);
        spans.push(Span::raw(" ".repeat(inner.saturating_sub(used))));
        spans.push(Span::styled(" │", fg(theme.accent)));
        Line::from(spans).style(Style::default().bg(theme.raised))
    };
    for column in &table.columns {
        let mark = if column.primary {
            ("◆ ", theme.warm)
        } else if column.references.is_some() {
            ("→ ", theme.key)
        } else {
            ("  ", theme.muted)
        };
        let name = clipped(&column.name, name_w);
        let name_cells = Line::from(name.as_str()).width();
        let kind = clipped(&column.kind, type_w);
        let kind_cells = Line::from(kind.as_str()).width();
        let mut tags: Vec<(String, Color)> = Vec::new();
        if column.primary {
            tags.push(("PK".into(), theme.warm));
        }
        if column.auto {
            tags.push(("AUTO".into(), theme.secondary));
        }
        if column.not_null && !column.primary {
            tags.push(("NOT NULL".into(), theme.text));
        }
        if column.unique {
            tags.push(("UNIQUE".into(), theme.keyword));
        }
        if let Some(target) = &column.references {
            tags.push((format!("→ {target}"), theme.key));
        }
        if let Some(default) = &column.default {
            tags.push((format!("= {default}"), theme.muted));
        }
        let mut spans = vec![
            Span::styled(mark.0, bold(mark.1)),
            Span::styled(name, bold(theme.text)),
            Span::raw(" ".repeat(name_w.saturating_sub(name_cells) + 2)),
            Span::styled(kind, fg(theme.secondary)),
            Span::raw(" ".repeat(type_w.saturating_sub(kind_cells) + 2)),
        ];
        let mut used = 2 + name_w + 2 + type_w + 2;
        for (tag, color) in tags {
            let room = inner.saturating_sub(used);
            if room < 4 {
                break;
            }
            let text = clipped(&tag, room.saturating_sub(1));
            used += Line::from(text.as_str()).width() + 1;
            spans.push(Span::styled(text, fg(color)));
            spans.push(Span::raw(" "));
        }
        writer.row(side(spans, used));
    }
    for index in &table.indexes {
        let text = clipped(
            &format!("{} {index}", label(locale, "index", "chỉ mục")),
            inner.saturating_sub(2),
        );
        let used = Line::from(text.as_str()).width() + 2;
        writer.row(side(
            vec![
                Span::styled("# ", fg(theme.muted)),
                Span::styled(text, fg(theme.muted)),
            ],
            used,
        ));
    }
    writer.row(Line::styled(
        format!("╰{}╯", "─".repeat(card_w.saturating_sub(2))),
        fg(theme.accent),
    ));
}

/// The SQL review for `view`; the grid when `view` is `Table`.
pub(super) fn render(
    writer: &mut Writer,
    text: &str,
    theme: Theme,
    view: DataView,
) -> Result<Option<Grid>, String> {
    let locale = writer.locale;
    let lexed = lex(text);
    let statements = split(&lexed.tokens);
    let kinds: Vec<String> = statements.iter().map(|s| kind_of(s)).collect();
    let mut tables: BTreeMap<String, Table> = BTreeMap::new();
    for (tokens, kind) in statements.iter().zip(&kinds) {
        if kind == "CREATE TABLE"
            && let Some(table) = create_table(tokens)
        {
            tables.insert(table.name.to_ascii_lowercase(), table);
        } else if kind == "ALTER TABLE" || kind == "CREATE INDEX" {
            alter_schema(tokens, kind, &mut tables);
        }
    }
    if view == DataView::Table {
        let mut rows = BTreeMap::new();
        for (tokens, kind) in statements.iter().zip(&kinds) {
            if kind == "INSERT" {
                insert_rows(tokens, &tables, &mut rows);
            }
        }
        let Some((_, (name, records))) = rows.into_iter().max_by_key(|(_, (_, r))| r.len()) else {
            writer.row(Line::styled(
                label(
                    locale,
                    "No INSERT … VALUES rows to show as a table; press v for the overview.",
                    "Không có dòng INSERT … VALUES để xem dạng bảng; nhấn v để về bản tổng quan.",
                )
                .to_string(),
                fg(theme.warm),
            ));
            return Ok(None);
        };
        return Ok(super::data::table(
            writer,
            &format!("SQL · {name}"),
            &Value::Array(records),
            theme,
        ));
    }
    let analysed: Vec<Statement> = statements
        .iter()
        .zip(&kinds)
        .map(|(tokens, kind)| analyse(tokens, kind, &tables))
        .collect();

    // Summary: statements by kind.
    let mut counts: Vec<(String, usize)> = Vec::new();
    for kind in &kinds {
        match counts.iter_mut().find(|(k, _)| k == kind) {
            Some((_, n)) => *n += 1,
            None => counts.push((kind.clone(), 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let badge = if locale == Locale::Vi {
        format!("SQL · {} câu lệnh", statements.len())
    } else {
        format!("SQL · {}", plural(statements.len(), "statement"))
    };
    let detail = counts
        .iter()
        .map(|(k, n)| format!("{n} {k}"))
        .collect::<Vec<_>>()
        .join(" · ");
    summary_card(writer, &badge, &detail, theme.accent, theme);

    if let Some((line, what)) = lexed.unterminated {
        let (style, mark) = level_style(Level::Error, theme);
        let what_vi = match what {
            "comment" => "chú thích",
            "name" => "tên trong ngoặc kép",
            _ => "chuỗi",
        };
        writer.row(Line::from(vec![
            Span::styled(mark, style),
            Span::styled(
                if locale == Locale::Vi {
                    format!(" Dòng {}: {what_vi} chưa đóng", line + 1)
                } else {
                    format!(" Line {}: unterminated {what}", line + 1)
                },
                fg(theme.danger),
            ),
        ]));
    }

    // Tables: reads, writes and columns, with a bar of how often each is used.
    let mut usage: BTreeMap<String, (String, usize, usize)> = BTreeMap::new();
    for s in &analysed {
        for name in &s.reads {
            usage
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| (name.clone(), 0, 0))
                .1 += 1;
        }
        for name in &s.writes {
            usage
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| (name.clone(), 0, 0))
                .2 += 1;
        }
    }
    for (key, table) in &tables {
        usage
            .entry(key.clone())
            .or_insert_with(|| (table.name.clone(), 0, 0));
    }
    if !usage.is_empty() {
        let row = section(
            writer,
            &if locale == Locale::Vi {
                format!("Bảng · {}", usage.len())
            } else {
                format!("Tables · {}", usage.len())
            },
            theme,
        );
        writer.outline.push(OutlineEntry {
            level: 1,
            title: label(locale, "Tables", "Bảng").to_string(),
            row,
            column: None,
        });
        let mut list: Vec<_> = usage.into_values().collect();
        list.sort_by(|a, b| (b.1 + b.2).cmp(&(a.1 + a.2)).then_with(|| a.0.cmp(&b.0)));
        let most = list.iter().map(|(_, r, w)| r + w).max().unwrap_or(1).max(1);
        let name_w = list
            .iter()
            .map(|(n, _, _)| Line::from(n.as_str()).width())
            .max()
            .unwrap_or(4)
            .clamp(6, 28)
            .min(writer.width / 3);
        let bar_room = writer.width.saturating_sub(name_w + 34).clamp(0, 24);
        let (read_label, write_label, cols_label) = if locale == Locale::Vi {
            ("đọc", "ghi", "cột")
        } else {
            ("reads", "writes", "cols")
        };
        writer.row(Line::from(vec![
            Span::styled(format!("{:name_w$}  ", ""), fg(theme.muted)),
            Span::styled(
                format!("{read_label:>5} {write_label:>6} {cols_label:>5}"),
                fg(theme.muted),
            ),
        ]));
        for (name, reads, writes) in list.iter().take(200) {
            let columns = tables
                .get(&name.to_ascii_lowercase())
                .map_or("·".to_string(), |t| t.columns.len().to_string());
            let shown = clipped(name, name_w);
            let pad = name_w.saturating_sub(Line::from(shown.as_str()).width());
            let read_bar = (reads * bar_room).div_ceil(most).min(bar_room);
            let write_bar = (writes * bar_room)
                .div_ceil(most)
                .min(bar_room.saturating_sub(read_bar));
            writer.row(Line::from(vec![
                Span::styled(shown, bold(theme.text)),
                Span::raw(" ".repeat(pad + 2)),
                Span::styled(format!("{reads:>5} "), fg(theme.key)),
                Span::styled(
                    format!("{writes:>6} "),
                    fg(if *writes > 0 { theme.warm } else { theme.muted }),
                ),
                Span::styled(format!("{columns:>5}  "), fg(theme.secondary)),
                Span::styled("█".repeat(read_bar), fg(theme.key)),
                Span::styled("█".repeat(write_bar), fg(theme.warm)),
            ]));
        }
        if list.len() > 200 {
            writer.row(Line::styled(
                format!("… +{}", list.len() - 200),
                fg(theme.muted),
            ));
        }
    }

    // Checks across the script.
    let flagged: usize = analysed.iter().map(|s| s.checks.len()).sum();
    if flagged > 0 {
        let row = section(
            writer,
            &if locale == Locale::Vi {
                format!("Cần xem lại · {flagged}")
            } else {
                format!("Checks · {flagged}")
            },
            theme,
        );
        writer.outline.push(OutlineEntry {
            level: 1,
            title: label(locale, "Checks", "Cần xem lại").to_string(),
            row,
            column: None,
        });
        let mut shown = 0;
        'checks: for level in [Level::Error, Level::Danger, Level::Warning, Level::Note] {
            for (n, s) in analysed.iter().enumerate() {
                for c in s.checks.iter().filter(|c| c.level == level) {
                    if shown >= 300 {
                        writer.row(Line::styled(
                            format!("… +{}", flagged - shown),
                            fg(theme.muted),
                        ));
                        break 'checks;
                    }
                    shown += 1;
                    let (style, mark) = level_style(level, theme);
                    let place = if locale == Locale::Vi {
                        format!(" #{} · dòng {} ", n + 1, s.line + 1)
                    } else {
                        format!(" #{} · line {} ", n + 1, s.line + 1)
                    };
                    let message = if locale == Locale::Vi { &c.vi } else { &c.en };
                    let room = writer.width.saturating_sub(3 + place.len());
                    writer.row(Line::from(vec![
                        Span::styled(mark, style),
                        Span::styled(place, fg(theme.muted)),
                        Span::styled(clipped(message, room), fg(theme.text)),
                    ]));
                }
            }
        }
    }

    // Schema cards and relations.
    if !tables.is_empty() {
        let row = section(
            writer,
            &if locale == Locale::Vi {
                format!("Lược đồ · {} bảng", tables.len())
            } else {
                format!("Schema · {}", plural(tables.len(), "table"))
            },
            theme,
        );
        writer.outline.push(OutlineEntry {
            level: 1,
            title: label(locale, "Schema", "Lược đồ").to_string(),
            row,
            column: None,
        });
        let mut ordered: Vec<&Table> = tables.values().collect();
        ordered.sort_by_key(|t| t.line);
        for table in ordered {
            if writer.full() {
                break;
            }
            writer.blank();
            if writer.outline.len() < MAX_OUTLINE {
                writer.outline.push(OutlineEntry {
                    level: 2,
                    title: clipped(&table.name, 120),
                    row: writer.lines.len(),
                    column: None,
                });
            }
            writer.mark_source(table.line);
            table_card(writer, table, theme);
        }
        let relations: Vec<(String, String)> = tables
            .values()
            .flat_map(|t| {
                t.columns.iter().filter_map(move |c| {
                    c.references
                        .as_ref()
                        .map(|target| (format!("{}.{}", t.name, c.name), target.clone()))
                })
            })
            .collect();
        if !relations.is_empty() {
            writer.blank();
            writer.row(Line::styled(
                label(locale, "Relations", "Quan hệ").to_string(),
                bold(theme.secondary),
            ));
            let from_w = relations
                .iter()
                .map(|(f, _)| Line::from(f.as_str()).width())
                .max()
                .unwrap_or(0)
                .min(writer.width / 2);
            for (from, to) in relations.iter().take(500) {
                let from = clipped(from, from_w);
                let pad = from_w.saturating_sub(Line::from(from.as_str()).width());
                writer.row(Line::from(vec![
                    Span::styled(format!("  {from}"), fg(theme.text)),
                    Span::raw(" ".repeat(pad)),
                    Span::styled(" ──▶ ", fg(theme.key)),
                    Span::styled(to.clone(), bold(theme.key)),
                ]));
            }
        }
    }

    // Statements, clause by clause.
    let row = section(
        writer,
        &if locale == Locale::Vi {
            format!("Câu lệnh · {}", statements.len())
        } else {
            format!("Statements · {}", statements.len())
        },
        theme,
    );
    writer.outline.push(OutlineEntry {
        level: 1,
        title: label(locale, "Statements", "Câu lệnh").to_string(),
        row,
        column: None,
    });
    let limit = writer.width.saturating_sub(4).clamp(36, COMPACT);
    for (n, (tokens, s)) in statements.iter().zip(&analysed).enumerate() {
        if writer.full() {
            break;
        }
        writer.blank();
        writer.mark_source(s.line);
        let mut tags = String::new();
        if !s.writes.is_empty() {
            tags.push_str(&format!(
                " {} {}",
                label(locale, "writes", "ghi"),
                s.writes.join(", ")
            ));
        }
        if !s.reads.is_empty() {
            tags.push_str(&format!(
                " {} {}",
                label(locale, "reads", "đọc"),
                s.reads.join(", ")
            ));
        }
        let place = if locale == Locale::Vi {
            format!("dòng {}", s.line + 1)
        } else {
            format!("line {}", s.line + 1)
        };
        if writer.outline.len() < MAX_OUTLINE {
            let target = s
                .writes
                .first()
                .or(s.reads.first())
                .map_or(String::new(), |t| format!(" · {t}"));
            writer.outline.push(OutlineEntry {
                level: 2,
                title: clipped(&format!("{}. {}{target}", n + 1, s.kind), 120),
                row: writer.lines.len(),
                column: None,
            });
        }
        let kind_style = match s.kind.split(' ').next().unwrap_or("") {
            "SELECT" | "WITH" | "EXPLAIN" => theme.key,
            "INSERT" | "UPDATE" | "MERGE" => theme.warm,
            "DELETE" | "DROP" | "TRUNCATE" => theme.danger,
            "CREATE" | "ALTER" => theme.keyword,
            _ => theme.secondary,
        };
        let mut head = vec![
            Span::styled(format!("{:>3} ", n + 1), fg(theme.muted)),
            Span::styled(
                format!(" {} ", s.kind),
                Style::default()
                    .fg(theme.canvas)
                    .bg(kind_style)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" {place}"), fg(theme.muted)),
        ];
        let used: usize = head.iter().map(|s| s.width()).sum();
        if !tags.is_empty() {
            head.push(Span::styled(
                clipped(&format!(" ·{tags}"), writer.width.saturating_sub(used)),
                fg(theme.secondary),
            ));
        }
        if let Some(worst) = s.checks.first().filter(|c| c.level <= Level::Warning) {
            let (style, mark) = level_style(worst.level, theme);
            let used: usize = head.iter().map(|s| s.width()).sum();
            if used + 4 <= writer.width {
                head.push(Span::raw(" "));
                head.push(Span::styled(mark, style));
            }
        }
        writer.row(Line::from(head));
        // Comments before the statement, as written.
        for t in tokens.iter().take_while(|t| t.comment()) {
            for line in t.text.lines() {
                writer.push(&format!("    {}", line.trim()), fg(theme.muted));
                writer.newline();
            }
        }
        let (lines, more) = layout(tokens, &s.kind, limit);
        let mut state = LineState::Normal;
        for line in lines {
            if writer.full() {
                break;
            }
            if let Some(rest) = line.trim_start().strip_prefix("… {more}") {
                let count: usize = rest.parse().unwrap_or(more);
                writer.row(Line::styled(
                    if locale == Locale::Vi {
                        format!("    … thêm {count} dòng · nhấn v để xem dạng bảng")
                    } else {
                        format!("    … {count} more rows · press v for the table")
                    },
                    fg(theme.muted),
                ));
                continue;
            }
            state = code_line(writer, &format!("    {line}"), Language::Sql, theme, state);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<String> {
        let lexed = lex(text);
        split(&lexed.tokens).iter().map(|s| kind_of(s)).collect()
    }

    #[test]
    fn statements_split_on_semicolons_outside_strings_bodies_and_comments() {
        let text = "-- seed\nINSERT INTO t VALUES ('a;b'); /* ; */ SELECT 1;\n\
            CREATE TRIGGER x AFTER INSERT ON t BEGIN UPDATE t SET a = CASE WHEN 1 THEN 2 END; END;\n\
            CREATE FUNCTION f() RETURNS int AS $$ SELECT 1; $$ LANGUAGE sql;\n\
            SELECT 2\nGO\nWITH c AS (SELECT 1) DELETE FROM t WHERE id IN (SELECT * FROM c)";
        assert_eq!(
            kinds(text),
            [
                "INSERT",
                "SELECT",
                "CREATE TRIGGER",
                "CREATE FUNCTION",
                "SELECT",
                "DELETE"
            ]
        );
        let lexed = lex("SELECT 'it''s' -- note\n, \"a b\" FROM `t`");
        assert!(lexed.unterminated.is_none());
        assert_eq!(lexed.tokens[1].kind, Kind::Str);
        assert_eq!(lexed.tokens[2].kind, Kind::LineComment);
        assert_eq!(lexed.tokens[2].line, 0);
        assert_eq!(lexed.tokens[3].line, 1);
        assert!(lex("SELECT 'open").unterminated.is_some());
        assert!(lex("SELECT 1 /* open").unterminated.is_some());
    }

    #[test]
    fn analysis_finds_tables_and_flags_risky_statements() {
        let tables = BTreeMap::new();
        let text = "SELECT u.id, o.total FROM users u, teams t JOIN orders AS o ON o.user_id = u.id\
            ;UPDATE users SET active = false\
            ;DELETE FROM sessions WHERE expires < now()\
            ;SELECT * FROM logs WHERE level = NULL LIMIT 5\
            ;WITH recent AS (SELECT * FROM orders) SELECT * FROM recent JOIN users\
            ;INSERT INTO audit SELECT * FROM users\
            ;DROP TABLE old_users";
        let lexed = lex(text);
        let statements = split(&lexed.tokens);
        let analysed: Vec<Statement> = statements
            .iter()
            .map(|s| analyse(s, &kind_of(s), &tables))
            .collect();
        assert_eq!(analysed[0].reads, ["users", "teams", "orders"]);
        assert!(analysed[0].checks.is_empty());
        assert_eq!(analysed[1].writes, ["users"]);
        assert_eq!(analysed[1].checks[0].level, Level::Danger);
        assert_eq!(analysed[2].writes, ["sessions"]);
        assert!(analysed[2].checks.is_empty(), "a DELETE with WHERE is fine");
        let messages: Vec<&str> = analysed[3].checks.iter().map(|c| c.en.as_str()).collect();
        assert!(
            messages.iter().any(|m| m.contains("IS NULL")),
            "{messages:?}"
        );
        assert!(
            messages.iter().any(|m| m.contains("ORDER BY")),
            "{messages:?}"
        );
        assert!(
            messages.iter().any(|m| m.contains("SELECT *")),
            "{messages:?}"
        );
        assert_eq!(analysed[4].kind, "SELECT");
        assert_eq!(
            analysed[4].reads,
            ["orders", "users"],
            "the CTE is not a table"
        );
        assert!(
            analysed[4]
                .checks
                .iter()
                .any(|c| c.en.contains("JOIN without"))
        );
        assert_eq!(analysed[5].writes, ["audit"]);
        assert_eq!(analysed[5].reads, ["users"]);
        assert_eq!(analysed[6].kind, "DROP TABLE");
        assert_eq!(analysed[6].writes, ["old_users"]);
        assert_eq!(analysed[6].checks[0].level, Level::Danger);
    }

    #[test]
    fn schema_reads_columns_keys_relations_and_indexes() {
        let text = "CREATE TABLE IF NOT EXISTS \"users\" (\n  id INTEGER PRIMARY KEY AUTOINCREMENT,\n  \
            email VARCHAR(255) NOT NULL UNIQUE,\n  team_id INT REFERENCES teams(id),\n  \
            created TIMESTAMP DEFAULT CURRENT_TIMESTAMP NOT NULL\n);\n\
            CREATE TABLE orders (id SERIAL, user_id INT NOT NULL, total NUMERIC(10, 2),\n  \
            PRIMARY KEY (id), FOREIGN KEY (user_id) REFERENCES users (id));\n\
            ALTER TABLE orders ADD COLUMN note TEXT;\n\
            CREATE UNIQUE INDEX orders_user ON orders (user_id, total DESC);";
        let lexed = lex(text);
        let mut tables = BTreeMap::new();
        for s in split(&lexed.tokens) {
            let kind = kind_of(s);
            if kind == "CREATE TABLE" {
                let t = create_table(s).unwrap();
                tables.insert(t.name.to_ascii_lowercase(), t);
            } else {
                alter_schema(s, &kind, &mut tables);
            }
        }
        let users = &tables["users"];
        assert_eq!(users.columns.len(), 4);
        assert!(users.columns[0].primary && users.columns[0].auto);
        assert_eq!(users.columns[1].kind, "VARCHAR(255)");
        assert!(users.columns[1].not_null && users.columns[1].unique);
        assert_eq!(users.columns[2].references.as_deref(), Some("teams.id"));
        assert_eq!(
            users.columns[3].default.as_deref(),
            Some("CURRENT_TIMESTAMP")
        );
        assert!(users.columns[3].not_null);
        let orders = &tables["orders"];
        assert_eq!(orders.columns[2].kind, "NUMERIC(10, 2)");
        assert!(orders.columns[0].primary && orders.columns[0].auto);
        assert_eq!(orders.columns[1].references.as_deref(), Some("users.id"));
        assert_eq!(orders.columns.last().unwrap().name, "note");
        assert_eq!(orders.indexes, ["orders_user UNIQUE (user_id, total DESC)"]);
    }

    #[test]
    fn format_of_a_crlf_file_keeps_no_carriage_return() {
        let text =
            "-- customers\r\nselect a from t where x = 1; -- done\r\n\\set x 1\r\nselect 2;\r\n";
        let out = format_sql(text).unwrap();
        assert!(!out.contains('\r'), "{out:?}");
        assert!(
            out.starts_with("-- customers\nselect a\nfrom t\nwhere x = 1; -- done\n"),
            "{out:?}"
        );
    }

    #[test]
    fn format_lays_out_statements_and_keeps_comments_and_every_row() {
        let text = "-- customers\nselect id, name, email, created_at, updated_at, status from customers c join orders o on o.customer_id = c.id where c.status = 'active' and o.total > 100 order by c.name; -- done\ninsert into t values (1,'a'),(2,'b');\nselect /* keep */ 1";
        let out = format_sql(text).unwrap();
        assert_eq!(
            out,
            "-- customers\nselect id, name, email, created_at, updated_at, status\nfrom customers c\n  join orders o on o.customer_id = c.id\nwhere c.status = 'active' and o.total > 100\norder by c.name; -- done\n\ninsert into t\nvalues (1, 'a'), (2, 'b');\n\nselect /* keep */ 1"
        );
        // A long VALUES list keeps all its rows.
        let rows: Vec<String> = (0..40)
            .map(|i| format!("({i}, 'name {i}', 'city')"))
            .collect();
        let insert = format!("insert into t (id, name, city) values {};", rows.join(", "));
        let out = format_sql(&insert).unwrap();
        assert!(out.contains("(39, 'name 39', 'city');"), "{out}");
        assert!(!out.contains('…'));
        // Formatting twice changes nothing more.
        assert_eq!(format_sql(&out).unwrap(), out);
        assert!(matches!(
            format_sql("select 'open"),
            Err(crate::format::Problem::Invalid { .. })
        ));
    }

    #[test]
    fn layout_keeps_short_queries_on_a_line_and_breaks_long_ones_by_clause() {
        let lexed = lex("select id, name from users where id = 1");
        let s = split(&lexed.tokens)[0];
        assert_eq!(
            layout(s, "SELECT", 80).0,
            ["select id, name", "from users", "where id = 1"]
        );
        let lexed = lex(
            "SELECT u.id, u.email, count(o.id) AS orders, sum(o.total) AS spent, max(o.created_at) AS last_order \
             FROM users u LEFT OUTER JOIN orders o ON o.user_id = u.id \
             WHERE u.active AND o.total BETWEEN 10 AND 100 OR u.vip GROUP BY u.id, u.email ORDER BY spent DESC LIMIT 10",
        );
        let s = split(&lexed.tokens)[0];
        let (lines, _) = layout(s, "SELECT", 50);
        assert_eq!(
            lines,
            [
                "SELECT",
                "  u.id,",
                "  u.email,",
                "  count(o.id) AS orders,",
                "  sum(o.total) AS spent,",
                "  max(o.created_at) AS last_order",
                "FROM users u",
                "  LEFT OUTER JOIN orders o ON o.user_id = u.id",
                "WHERE",
                "  u.active",
                "  AND o.total BETWEEN 10 AND 100",
                "  OR u.vip",
                "GROUP BY u.id, u.email",
                "ORDER BY spent DESC",
                "LIMIT 10",
            ]
        );
    }

    #[test]
    fn any_text_reviews_without_panicking_at_any_width() {
        const PIECES: &[&str] = &[
            "SELECT",
            "FROM",
            "WHERE",
            "JOIN",
            "ON",
            "INSERT INTO",
            "VALUES",
            "CREATE TABLE",
            "(",
            ")",
            ",",
            ";",
            "'",
            "''",
            "\"",
            "`",
            "--",
            "/*",
            "*/",
            "$$",
            "$1",
            "?",
            ":a",
            "@b",
            "\\x",
            "\n",
            " ",
            "ă",
            "Việt",
            "👩‍💻",
            "e\u{301}",
            "1.5e-3",
            "-",
            "=",
            "NULL",
            "CASE",
            "END",
            "BEGIN",
            "GO",
            "UPDATE",
            "SET",
            "DELETE",
            "REFERENCES",
            "PRIMARY KEY",
            "BETWEEN",
            "AND",
            "OR",
            "WITH",
            "AS",
            "*",
            ".",
            "\t",
            "x",
            "users",
        ];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for round in 0..600 {
            let mut text = String::new();
            for _ in 0..(round % 60) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                text.push_str(PIECES[(seed as usize) % PIECES.len()]);
                if seed.is_multiple_of(3) {
                    text.push(' ');
                }
            }
            for width in [1, 12, 40, 120] {
                for view in [DataView::Primary, DataView::Table] {
                    let _ = super::super::render_content(
                        &text,
                        Language::Sql,
                        None,
                        width,
                        Theme::new(false),
                        if round % 2 == 0 {
                            Locale::Vi
                        } else {
                            Locale::En
                        },
                        super::super::TableOptions::default(),
                        view,
                    );
                }
            }
        }
    }

    #[test]
    fn inserted_rows_become_records_with_types() {
        let text = "CREATE TABLE t (id INT, name TEXT, score REAL, ok BOOLEAN);\n\
            INSERT INTO t VALUES (1, 'Ann''s', 2.5, TRUE), (2, NULL, -3, FALSE);\n\
            INSERT INTO t (name, id) VALUES ('Bo', 3);";
        let lexed = lex(text);
        let statements = split(&lexed.tokens);
        let mut tables = BTreeMap::new();
        let t = create_table(statements[0]).unwrap();
        tables.insert("t".to_string(), t);
        let mut rows = BTreeMap::new();
        for s in &statements[1..] {
            insert_rows(s, &tables, &mut rows);
        }
        let (_, records) = &rows["t"];
        assert_eq!(records.len(), 3);
        assert_eq!(
            records[0],
            serde_json::json!({"id": 1, "name": "Ann's", "score": 2.5, "ok": true})
        );
        assert_eq!(
            records[1],
            serde_json::json!({"id": 2, "name": null, "score": -3, "ok": false})
        );
        assert_eq!(records[2], serde_json::json!({"name": "Bo", "id": 3}));
    }
}
