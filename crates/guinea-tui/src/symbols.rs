//! Go to symbol (Ctrl+R): the functions, classes, types, sections and
//! headings of the document, found by a line scanner per language, in a
//! filterable list. Enter selects the symbol's name in the editor.
//!
//! The scanner reads one line at a time and looks at how a definition
//! starts (`fn`, `def`, `class`, `func`, a C-style signature, a heading,
//! a `[section]` …). It does not parse, so it is fast on large files and
//! never fails, at the cost of missing an unusual definition now and then.
use guinea_syntax::Language;
use ratatui::layout::Rect;
use unicode_segmentation::UnicodeSegmentation;

/// Lines scanned at most; the rest of a larger file is not listed.
pub const MAX_LINES: usize = 2_000_000;
/// Characters of a line the scanner looks at.
const MAX_LINE: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Short kind label: `fn`, `class`, `struct`, `#`, `[ ]` …
    pub kind: &'static str,
    pub name: String,
    /// 0-based line and the name's character column on it.
    pub line: usize,
    pub column: usize,
    /// Nesting by indentation, for display.
    pub level: usize,
}

/// Whether the language has a symbol scanner.
pub fn supports(language: Language) -> bool {
    !matches!(
        language,
        Language::Plain
            | Language::Generic
            | Language::Other(_)
            | Language::Json
            | Language::Json5
            | Language::Notebook
            | Language::Csv
            | Language::Tsv
            | Language::Env
            | Language::Properties
            | Language::Diff
            | Language::Xml
            | Language::Html
    )
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The identifier at the start of `s` (after spaces), with its byte offset
/// in `s`.
fn name_at(s: &str) -> Option<(usize, &str)> {
    let start = s.len() - s.trim_start().len();
    let rest = &s[start..];
    let end = rest.find(|c: char| !ident(c)).unwrap_or(rest.len());
    (end > 0).then(|| (start, &rest[..end]))
}

/// `rest` after `word` and at least one space, if `s` starts with it.
fn after_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(word)?;
    if rest.starts_with(|c: char| c.is_whitespace()) {
        Some(rest)
    } else {
        None
    }
}

/// Strip modifiers such as `pub`, `export`, `async`, `public static`.
fn strip_modifiers(mut s: &str) -> &str {
    const WORDS: &[&str] = &[
        "pub",
        "export",
        "default",
        "async",
        "static",
        "public",
        "private",
        "protected",
        "internal",
        "abstract",
        "final",
        "sealed",
        "open",
        "override",
        "virtual",
        "unsafe",
        "extern",
        "inline",
        "partial",
        "readonly",
        "declare",
        "local",
        "data",
        "suspend",
        "inner",
        "fileprivate",
        "mutating",
        "required",
        "convenience",
        "lazy",
        "synchronized",
        "native",
        "strictfp",
        "transient",
        "volatile",
        "new",
        "constexpr",
        "friend",
        "explicit",
        "noexcept",
        "annotation",
    ];
    loop {
        if let Some(rest) = s.strip_prefix("pub(")
            && let Some(close) = rest.find(')')
        {
            s = rest[close + 1..].trim_start();
            continue;
        }
        let end = s.find(|c: char| !ident(c)).unwrap_or(s.len());
        let word = &s[..end];
        let rest = &s[end..];
        if end == 0 || !rest.starts_with(|c: char| c.is_whitespace()) {
            return s;
        }
        let rest = rest.trim_start();
        // `extern "C"`.
        if word == "extern" && rest.starts_with('"') {
            s = rest[1..]
                .find('"')
                .map_or(rest, |close| rest[close + 2..].trim_start());
            continue;
        }
        if !WORDS.contains(&word) {
            return s;
        }
        s = rest;
    }
}

const CONTROL: &[&str] = &[
    "if", "for", "while", "switch", "return", "sizeof", "catch", "else", "do", "new", "delete",
    "throw", "case", "foreach", "using", "lock", "fixed", "when", "match", "elif", "until",
    "unless", "defer", "go", "select", "with", "await", "yield", "typeof", "assert", "print",
    "println", "echo", "require", "include", "import", "from",
];

/// A C-style signature: `type name(args) {` or `type name(args)` with
/// the brace on the next line. Returns the name's byte offset and the name.
fn c_signature<'a>(s: &'a str, next: Option<&str>) -> Option<(usize, &'a str)> {
    let open = s.find('(')?;
    let head = s[..open].trim_end();
    let tail = s[open..].trim_end();
    let ends = tail.ends_with('{')
        || (!tail.ends_with(';')
            && tail.contains(')')
            && next.is_some_and(|n| n.trim_start().starts_with('{')));
    if !ends || head.contains('=') || head.contains('.') && !head.contains("::") {
        return None;
    }
    // A signature has a type (or modifiers) before the name.
    let name_start = head
        .rfind(|c: char| !(ident(c) || c == ':' || c == '~'))
        .map_or(0, |i| i + 1);
    let name = &head[name_start..];
    let name = name.rsplit("::").next().unwrap_or(name);
    let name_start = head.len() - name.len();
    if name.is_empty()
        || name_start == 0
        || CONTROL.contains(&name)
        || head[..name_start].trim().is_empty()
        || head.starts_with("return")
        || head.starts_with("else")
    {
        return None;
    }
    Some((name_start, name))
}

/// The symbol a line defines, as (kind, byte offset of the name, name).
fn definition<'a>(
    language: Language,
    line: &'a str,
    next: Option<&str>,
) -> Option<(&'static str, usize, &'a str)> {
    use Language as L;
    let trimmed = line.trim_start();
    let lead = line.len() - trimmed.len();
    // Offset of `name` (a slice of `line`) in `line`.
    let offset = |name: &str| name.as_ptr() as usize - line.as_ptr() as usize;
    let keyword = |s: &'a str, words: &[(&str, &'static str)]| {
        for (word, kind) in words {
            if let Some(rest) = after_word(s, word)
                && let Some((_, name)) = name_at(rest)
            {
                return Some((*kind, offset(name), name));
            }
        }
        None
    };
    match language {
        L::Markdown => {
            let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hashes) && lead < 4 {
                let title = trimmed[hashes..].trim();
                if trimmed[hashes..].starts_with(' ') && !title.is_empty() {
                    let title = title.trim_end_matches('#').trim_end();
                    let kind = ["#", "##", "###", "####", "#####", "######"][hashes - 1];
                    return Some((kind, offset(title), title));
                }
            }
            None
        }
        L::Toml | L::Ini | L::Config => {
            if trimmed.starts_with('[') {
                let inner = trimmed.trim_start_matches('[');
                let end = inner.find(']')?;
                let name = inner[..end].trim();
                return (!name.is_empty()).then(|| ("[ ]", offset(name), name));
            }
            None
        }
        L::Yaml => {
            if lead == 0 && !trimmed.starts_with(['#', '-', ' ']) {
                let colon = trimmed.find(':')?;
                let name = trimmed[..colon].trim().trim_matches(['"', '\'']);
                if !name.is_empty() && !name.contains(' ') || name.len() < 40 && !name.is_empty() {
                    return Some(("key", offset(name), name));
                }
            }
            None
        }
        L::Makefile => {
            if lead == 0 && !trimmed.starts_with(['#', '.', '\t']) {
                let colon = trimmed.find(':')?;
                if trimmed[colon..].starts_with(":=") || trimmed[..colon].contains('=') {
                    return None;
                }
                let name = trimmed[..colon].trim();
                return (!name.is_empty() && !name.contains('$'))
                    .then(|| ("target", offset(name), name));
            }
            None
        }
        L::Dockerfile => {
            let upper = trimmed.to_ascii_uppercase();
            if upper.starts_with("FROM ") {
                if let Some(pos) = upper.find(" AS ") {
                    let name = trimmed[pos + 4..].trim();
                    return (!name.is_empty()).then(|| ("stage", offset(name), name));
                }
                let name = trimmed[5..].trim();
                return (!name.is_empty()).then(|| ("from", offset(name), name));
            }
            None
        }
        L::Css => {
            let body = trimmed.trim_end();
            if lead == 0 && body.ends_with('{') && !trimmed.starts_with(['/', '*', '}']) {
                let name = body.trim_end_matches('{').trim_end();
                return (!name.is_empty()).then(|| ("rule", offset(name), name));
            }
            None
        }
        L::Sql => {
            let upper = trimmed.to_ascii_uppercase();
            let mut rest_upper = upper.strip_prefix("CREATE ")?;
            let mut skip = 7;
            for word in [
                "OR REPLACE ",
                "OR ALTER ",
                "TEMPORARY ",
                "TEMP ",
                "UNIQUE ",
                "MATERIALIZED ",
            ] {
                if let Some(r) = rest_upper.strip_prefix(word) {
                    rest_upper = r;
                    skip += word.len();
                }
            }
            for (word, kind) in [
                ("TABLE ", "table"),
                ("VIEW ", "view"),
                ("FUNCTION ", "function"),
                ("PROCEDURE ", "procedure"),
                ("PROC ", "procedure"),
                ("TRIGGER ", "trigger"),
                ("INDEX ", "index"),
                ("TYPE ", "type"),
                ("SCHEMA ", "schema"),
                ("SEQUENCE ", "sequence"),
            ] {
                if rest_upper.starts_with(word) {
                    let mut rest = trimmed[skip + word.len()..].trim_start();
                    let upper_rest = rest.to_ascii_uppercase();
                    for word in ["IF NOT EXISTS ", "CONCURRENTLY "] {
                        if upper_rest.starts_with(word) {
                            rest = rest[word.len()..].trim_start();
                        }
                    }
                    let end = rest
                        .find(|c: char| c.is_whitespace() || c == '(' || c == ';')
                        .unwrap_or(rest.len());
                    let name = rest[..end].trim_matches(['"', '`', '[', ']']);
                    return (!name.is_empty()).then(|| (kind, offset(name), name));
                }
            }
            None
        }
        L::Shell => {
            if let Some(found) = keyword(trimmed, &[("function", "function")]) {
                return Some(found);
            }
            let (_, name) = name_at(trimmed)?;
            let rest = trimmed[name.len()..].trim_start();
            if rest.starts_with("()") && (rest.ends_with('{') || rest.trim_end() == "()") {
                return Some(("function", offset(name), name));
            }
            None
        }
        L::PowerShell => {
            let lower = trimmed.to_ascii_lowercase();
            for (word, kind) in [
                ("function", "function"),
                ("filter", "filter"),
                ("class", "class"),
            ] {
                if after_word(&lower, word).is_some() {
                    let rest = &trimmed[word.len()..];
                    let start = rest.len() - rest.trim_start().len();
                    let rest = rest.trim_start();
                    let end = rest
                        .find(|c: char| !(ident(c) || c == '-'))
                        .unwrap_or(rest.len());
                    let name = &trimmed[word.len() + start..word.len() + start + end];
                    return (!name.is_empty()).then(|| (kind, offset(name), name));
                }
            }
            None
        }
        L::Python => keyword(
            strip_modifiers(trimmed),
            &[("def", "def"), ("class", "class")],
        ),
        L::Ruby => {
            if let Some(rest) = after_word(trimmed, "def") {
                let rest = rest.trim_start();
                let rest = rest.strip_prefix("self.").unwrap_or(rest);
                let end = rest
                    .find(|c: char| !(ident(c) || matches!(c, '?' | '!' | '=')))
                    .unwrap_or(rest.len());
                let name = &rest[..end];
                return (!name.is_empty()).then(|| ("def", offset(name), name));
            }
            keyword(trimmed, &[("class", "class"), ("module", "module")])
        }
        L::Lua => {
            let s = strip_modifiers(trimmed);
            if let Some(rest) = after_word(s, "function") {
                let rest = rest.trim_start();
                let end = rest
                    .find(|c: char| !(ident(c) || matches!(c, '.' | ':')))
                    .unwrap_or(rest.len());
                let name = &rest[..end];
                return (!name.is_empty()).then(|| ("function", offset(name), name));
            }
            // `M.name = function(`.
            let eq = s.find('=')?;
            if s[eq + 1..].trim_start().starts_with("function") {
                let name = s[..eq].trim();
                if !name.is_empty() && name.chars().all(|c| ident(c) || c == '.' || c == ':') {
                    return Some(("function", offset(name), name));
                }
            }
            None
        }
        L::Rust => {
            let s = strip_modifiers(trimmed);
            let s = after_word(s, "const")
                .filter(|r| r.trim_start().starts_with("fn "))
                .map_or(s, str::trim_start);
            if let Some(rest) = s.strip_prefix("macro_rules!") {
                let (_, name) = name_at(rest)?;
                return Some(("macro", offset(name), name));
            }
            if let Some(rest) = s
                .strip_prefix("impl")
                .filter(|r| r.starts_with(|c: char| c.is_whitespace() || c == '<'))
            {
                // `impl<T> Trait for Type<T> {` → the text up to `{`/`where`.
                let mut rest = rest.trim_start();
                if rest.starts_with('<') {
                    let mut depth = 0;
                    for (i, c) in rest.char_indices() {
                        match c {
                            '<' => depth += 1,
                            '>' => {
                                depth -= 1;
                                if depth == 0 {
                                    rest = rest[i + 1..].trim_start();
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                let end = [rest.find('{'), rest.find(" where")]
                    .into_iter()
                    .flatten()
                    .min()
                    .unwrap_or(rest.len());
                let name = rest[..end].trim();
                return (!name.is_empty()).then(|| ("impl", offset(name), name));
            }
            keyword(
                s,
                &[
                    ("fn", "fn"),
                    ("struct", "struct"),
                    ("enum", "enum"),
                    ("trait", "trait"),
                    ("mod", "mod"),
                    ("union", "union"),
                    ("type", "type"),
                ],
            )
        }
        L::Go => {
            if let Some(rest) = after_word(trimmed, "func") {
                let mut rest = rest.trim_start();
                if rest.starts_with('(') {
                    let close = rest.find(')')?;
                    rest = &rest[close + 1..];
                }
                let (_, name) = name_at(rest)?;
                return Some(("func", offset(name), name));
            }
            keyword(trimmed, &[("type", "type")])
        }
        L::JavaScript | L::TypeScript => {
            let s = strip_modifiers(trimmed);
            if let Some(rest) = s
                .strip_prefix("function*")
                .or_else(|| after_word(s, "function"))
            {
                let (_, name) = name_at(rest)?;
                return Some(("function", offset(name), name));
            }
            if let Some(found) = keyword(
                s,
                &[
                    ("class", "class"),
                    ("interface", "interface"),
                    ("enum", "enum"),
                    ("namespace", "namespace"),
                    ("type", "type"),
                ],
            ) {
                return Some(found);
            }
            for word in ["const", "let", "var"] {
                if let Some(rest) = after_word(s, word) {
                    let (_, name) = name_at(rest)?;
                    let after = rest.trim_start()[name.len()..].trim_start();
                    let after = after
                        .strip_prefix(':')
                        .map_or(after, |t| t.find('=').map_or("", |e| &t[e..]));
                    let value = after.strip_prefix('=')?.trim_start();
                    let value = value.strip_prefix("async").map_or(value, str::trim_start);
                    if value.starts_with("function")
                        || value.starts_with('(') && value.contains("=>")
                        || name_at(value)
                            .is_some_and(|(_, v)| value[v.len()..].trim_start().starts_with("=>"))
                    {
                        return Some(("function", offset(name), name));
                    }
                    return None;
                }
            }
            // A method in a class body: `name(args) {`, `get name() {`.
            if lead > 0 {
                let s = s
                    .strip_prefix("get ")
                    .or_else(|| s.strip_prefix("set "))
                    .unwrap_or(s);
                let s = s.strip_prefix('*').unwrap_or(s);
                let (_, name) = name_at(s)?;
                let after = s[name.len()..].trim_start();
                let after = after.strip_prefix('?').unwrap_or(after);
                if (after.starts_with('(') || after.starts_with('<'))
                    && s.trim_end().ends_with('{')
                    && !CONTROL.contains(&name)
                    && !s.contains("=>")
                {
                    return Some(("method", offset(name), name));
                }
            }
            None
        }
        L::Kotlin | L::Swift | L::Php => {
            let s = strip_modifiers(trimmed);
            let s = s.strip_prefix("@objc ").unwrap_or(s);
            if let Some(found) = keyword(
                s,
                &[
                    ("fun", "fun"),
                    ("func", "func"),
                    ("function", "function"),
                    ("class", "class"),
                    ("interface", "interface"),
                    ("object", "object"),
                    ("struct", "struct"),
                    ("enum", "enum"),
                    ("protocol", "protocol"),
                    ("extension", "extension"),
                    ("trait", "trait"),
                    ("typealias", "type"),
                ],
            ) {
                return Some(found);
            }
            // `fun <T> name(`, `fun Type.name(`.
            if let Some(rest) = after_word(s, "fun") {
                let rest = rest.trim_start();
                let rest = if rest.starts_with('<') {
                    &rest[rest.find('>')? + 1..]
                } else {
                    rest
                };
                let open = rest.find('(')?;
                let name = rest[..open].trim().rsplit('.').next()?;
                return (!name.is_empty()).then(|| ("fun", offset(name), name));
            }
            None
        }
        L::C | L::Cpp | L::CSharp | L::Java => {
            if trimmed.starts_with('#') || trimmed.starts_with('@') {
                return None;
            }
            let s = strip_modifiers(trimmed);
            let s = s
                .strip_prefix("template")
                .filter(|r| r.trim_start().starts_with('<'))
                .and_then(|r| r.find('>').map(|e| r[e + 1..].trim_start()))
                .unwrap_or(s);
            if let Some(found) = keyword(
                s,
                &[
                    ("class", "class"),
                    ("struct", "struct"),
                    ("interface", "interface"),
                    ("enum", "enum"),
                    ("record", "record"),
                    ("namespace", "namespace"),
                    ("union", "union"),
                ],
            ) {
                // A forward declaration or a variable of struct type is not
                // a definition.
                let after = &line[found.1 + found.2.len()..];
                if after.trim_end().ends_with(';') && !after.contains('{') {
                    return None;
                }
                return Some(found);
            }
            if let Some((start, name)) = c_signature(s, next) {
                return Some(("fn", offset(&s[start..start + name.len()]), name));
            }
            // A constructor: `public Shop(int n) {`.
            if s.len() < trimmed.len() {
                let (_, name) = name_at(s)?;
                let after = s[name.len()..].trim_start();
                if after.starts_with('(')
                    && (after.trim_end().ends_with('{')
                        || next.is_some_and(|n| n.trim_start().starts_with('{')))
                    && name.starts_with(char::is_uppercase)
                {
                    return Some(("fn", offset(name), name));
                }
            }
            None
        }
        _ => None,
    }
}

/// A cheap test on the line's first word that rules out most lines (bodies,
/// calls, assignments) before the per-language rules run.
fn may_define(language: Language, trimmed: &str) -> bool {
    use Language as L;
    let end = trimmed
        .find(|c: char| !(ident(c) || c == '!'))
        .unwrap_or(trimmed.len());
    let first = &trimmed[..end];
    let any = |words: &[&str]| words.contains(&first);
    match language {
        L::Rust => any(&[
            "pub",
            "fn",
            "struct",
            "enum",
            "trait",
            "impl",
            "mod",
            "union",
            "type",
            "macro_rules!",
            "const",
            "async",
            "unsafe",
            "extern",
            "default",
        ]),
        L::Python => any(&["def", "class", "async"]),
        L::Go => any(&["func", "type"]),
        L::Ruby => any(&["def", "class", "module"]),
        L::JavaScript | L::TypeScript => {
            any(&[
                "function",
                "class",
                "interface",
                "enum",
                "namespace",
                "type",
                "const",
                "let",
                "var",
                "export",
                "default",
                "async",
                "declare",
                "abstract",
            ]) || trimmed.contains('(') && trimmed.trim_end().ends_with('{')
        }
        L::C | L::Cpp | L::CSharp | L::Java => {
            trimmed.contains('(') || {
                any(&[
                    "class",
                    "struct",
                    "interface",
                    "enum",
                    "record",
                    "namespace",
                    "union",
                    "template",
                    "public",
                    "private",
                    "protected",
                    "internal",
                    "static",
                    "abstract",
                    "final",
                    "sealed",
                    "partial",
                    "export",
                    "typedef",
                ])
            }
        }
        L::Kotlin | L::Swift | L::Php => {
            !first.is_empty()
                && (trimmed.contains('(') || trimmed.contains(' '))
                && !any(&[
                    "return", "if", "for", "while", "val", "var", "let", "echo", "$this",
                ])
        }
        _ => true,
    }
}

/// Whether a line is a comment (so its words are not definitions).
fn comment(language: Language, trimmed: &str) -> bool {
    use Language as L;
    match language {
        L::Python
        | L::Ruby
        | L::Shell
        | L::PowerShell
        | L::Yaml
        | L::Toml
        | L::Makefile
        | L::Dockerfile => trimmed.starts_with('#'),
        L::Sql | L::Lua => trimmed.starts_with("--"),
        L::Markdown => false,
        L::Ini | L::Config => trimmed.starts_with([';', '#']),
        _ => {
            trimmed.starts_with("//")
                || trimmed.starts_with("/*")
                || trimmed.starts_with('*')
                || trimmed.starts_with('#') && language == L::Php
        }
    }
}

/// Scan `lines` (each without its line break) for symbols.
pub fn scan<'a>(language: Language, lines: impl Iterator<Item = &'a str>) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut indents: Vec<usize> = Vec::new();
    let mut fence = false;
    let mut lines = lines.take(MAX_LINES).enumerate().peekable();
    while let Some((number, line)) = lines.next() {
        let line = if line.len() > MAX_LINE {
            match line.char_indices().nth(MAX_LINE) {
                Some((end, _)) => &line[..end],
                None => line,
            }
        } else {
            line
        };
        let trimmed = line.trim_start();
        if trimmed.is_empty() || !may_define(language, trimmed) {
            continue;
        }
        if language == Language::Markdown
            && (trimmed.starts_with("```") || trimmed.starts_with("~~~"))
        {
            fence = !fence;
            continue;
        }
        if fence || comment(language, trimmed) {
            continue;
        }
        let next = lines.peek().map(|(_, l)| *l);
        let Some((kind, at, name)) = definition(language, line, next) else {
            continue;
        };
        let indent = line[..line.len() - trimmed.len()]
            .chars()
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let level = if language == Language::Markdown {
            kind.len() - 1
        } else {
            while indents.last().is_some_and(|&top| top >= indent) {
                indents.pop();
            }
            let level = indents.len();
            indents.push(indent);
            level
        };
        out.push(Symbol {
            kind,
            name: name.chars().take(120).collect(),
            line: number,
            column: line[..at].chars().count(),
            level: level.min(8),
        });
    }
    out
}

/// The Ctrl+R dialog.
pub struct Picker {
    pub query: String,
    pub symbols: Vec<Symbol>,
    folded: Vec<String>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub top: usize,
    pub height: usize,
    pub list: Rect,
    /// The file has more lines than were scanned.
    pub truncated: bool,
    /// Width of the kind column: the longest kind plus a space.
    pub kind_width: usize,
}

impl Picker {
    pub fn new(symbols: Vec<Symbol>, caret_line: usize, truncated: bool) -> Self {
        let folded = symbols.iter().map(|s| s.name.to_lowercase()).collect();
        // The symbol the caret is in (the last one starting at or above it).
        let selected = symbols
            .iter()
            .rposition(|s| s.line <= caret_line)
            .unwrap_or(0);
        let kind_width = symbols.iter().map(|s| s.kind.len()).max().unwrap_or(0) + 1;
        Self {
            kind_width,
            query: String::new(),
            filtered: (0..symbols.len()).collect(),
            symbols,
            folded,
            selected,
            top: 0,
            height: 10,
            list: Rect::default(),
            truncated,
        }
    }

    pub fn current(&self) -> Option<&Symbol> {
        self.filtered.get(self.selected).map(|&i| &self.symbols[i])
    }

    pub fn move_by(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.filtered.len().saturating_sub(1));
    }

    /// Names containing the query first, then names that have its letters
    /// in order (`gtu` finds `get_user`); each group in file order.
    pub fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let query = query.trim();
        let mut contains = Vec::new();
        let mut spread = Vec::new();
        for (i, name) in self.folded.iter().enumerate() {
            if name.contains(query) {
                contains.push(i);
            } else if subsequence(query, name) {
                spread.push(i);
            }
        }
        contains.extend(spread);
        self.filtered = contains;
        self.selected = 0;
        self.top = 0;
    }

    pub fn paste(&mut self, text: &str) {
        self.query.push_str(&text.replace(['\r', '\n'], ""));
        self.filter();
    }

    pub fn backspace(&mut self) {
        if let Some((byte, _)) = self.query.grapheme_indices(true).next_back() {
            self.query.truncate(byte);
            self.filter();
        }
    }
}

fn subsequence(query: &str, name: &str) -> bool {
    let mut letters = name.chars();
    query
        .chars()
        .filter(|c| !c.is_whitespace())
        .all(|q| letters.any(|c| c == q))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(language: Language, text: &str) -> Vec<(String, &'static str, usize, usize)> {
        scan(language, text.lines())
            .into_iter()
            .map(|s| (s.name, s.kind, s.line, s.column))
            .collect()
    }

    fn just_names(language: Language, text: &str) -> Vec<String> {
        scan(language, text.lines())
            .into_iter()
            .map(|s| s.name)
            .collect()
    }

    #[test]
    fn rust_items_with_modifiers_and_impls() {
        let text = "use std::io;\n\npub struct App {\n    x: u8,\n}\n\nimpl<T: Clone> Display for Wrapper<T> where T: Debug {\n    pub(crate) async fn render(&self) {}\n    const fn size() -> usize { 1 }\n}\n// fn commented() {}\nmacro_rules! make {\n}\npub(super) enum Mode { A }\n";
        assert_eq!(
            names(Language::Rust, text),
            vec![
                ("App".into(), "struct", 2, 11),
                ("Display for Wrapper<T>".into(), "impl", 6, 15),
                ("render".into(), "fn", 7, 24),
                ("size".into(), "fn", 8, 13),
                ("make".into(), "macro", 11, 13),
                ("Mode".into(), "enum", 13, 16),
            ]
        );
        let levels: Vec<usize> = scan(Language::Rust, text.lines())
            .iter()
            .map(|s| s.level)
            .collect();
        assert_eq!(levels, vec![0, 0, 1, 1, 0, 0]);
    }

    #[test]
    fn python_js_go_and_c_family() {
        assert_eq!(
            just_names(
                Language::Python,
                "class Shop:\n    def __init__(self):\n        pass\n    async def load(self): ...\n# def hidden():\n"
            ),
            vec!["Shop", "__init__", "load"]
        );
        assert_eq!(
            just_names(
                Language::JavaScript,
                "export default function App() {}\nconst add = (a, b) => a + b;\nconst total = 3;\nexport const load = async () => {};\nclass Cart {\n  get size() {\n    if (x) {\n    }\n    return 1;\n  }\n  addItem(item) {\n  }\n}\n"
            ),
            vec!["App", "add", "load", "Cart", "size", "addItem"]
        );
        assert_eq!(
            just_names(
                Language::TypeScript,
                "export interface User {}\ntype Id = string;\nconst f: Handler = (e) => {};\n"
            ),
            vec!["User", "Id", "f"]
        );
        assert_eq!(
            just_names(
                Language::Go,
                "func main() {\n}\nfunc (s *Server) Start(ctx context.Context) error {\n}\ntype Server struct {\n}\n"
            ),
            vec!["main", "Start", "Server"]
        );
        assert_eq!(
            just_names(
                Language::C,
                "#include <stdio.h>\nstruct point;\nstruct point {\n  int x;\n};\nstatic int add(int a, int b)\n{\n  if (a) {\n  }\n  return a + b;\n}\nint main(void) {\n  printf(\"x\");\n}\n"
            ),
            vec!["point", "add", "main"]
        );
        assert_eq!(
            just_names(
                Language::Java,
                "public class Shop {\n    private final int n;\n    public Shop(int n) {\n    }\n    public static List<String> names(int a) throws IOException {\n        for (int i = 0; i < n; i++) {\n        }\n    }\n}\n"
            ),
            vec!["Shop", "Shop", "names"]
        );
        assert_eq!(
            just_names(
                Language::Cpp,
                "namespace app {\nvoid Widget::draw() const {\n}\n}\n"
            ),
            vec!["app", "draw"]
        );
    }

    #[test]
    fn data_markup_and_scripts() {
        assert_eq!(
            just_names(
                Language::Markdown,
                "# Title\ntext\n```\n# not a heading\n```\n## Part two ##\n"
            ),
            vec!["Title", "Part two"]
        );
        assert_eq!(
            just_names(Language::Toml, "[package]\nname = \"x\"\n[[bin]]\n"),
            vec!["package", "bin"]
        );
        assert_eq!(
            just_names(
                Language::Sql,
                "create table if not exists khach_hang (id int);\nCREATE OR REPLACE VIEW v_top AS select 1;\nselect * from t;\ncreate unique index ix_name on t(name);\n"
            ),
            vec!["khach_hang", "v_top", "ix_name"]
        );
        assert_eq!(
            just_names(Language::Shell, "build() {\n}\nfunction deploy {\n}\n"),
            vec!["build", "deploy"]
        );
        assert_eq!(
            just_names(Language::PowerShell, "function Get-Data {\n}\n"),
            vec!["Get-Data"]
        );
        assert_eq!(
            just_names(Language::Yaml, "name: ci\non:\n  push:\njobs:\n  build:\n"),
            vec!["name", "on", "jobs"]
        );
    }

    #[test]
    fn picker_filters_by_substring_then_letters_in_order() {
        let symbols = scan(
            Language::Rust,
            "fn get_user() {}\nfn render() {}\nfn update_user() {}\n".lines(),
        );
        let mut picker = Picker::new(symbols, 1, false);
        assert_eq!(picker.current().unwrap().name, "render");
        picker.paste("user");
        let names: Vec<&str> = picker
            .filtered
            .iter()
            .map(|&i| picker.symbols[i].name.as_str())
            .collect();
        assert_eq!(names, vec!["get_user", "update_user"]);
        picker.query.clear();
        picker.paste("gtu");
        assert_eq!(picker.current().unwrap().name, "get_user");
    }
}

#[cfg(test)]
mod bench {
    #[test]
    #[ignore]
    fn scan_speed() {
        let mut text = String::new();
        for i in 0..120000 {
            text.push_str(&format!(
                "pub fn handler_{i}(input: &str) -> usize {{\n    input.len() + {i}\n}}\n\n"
            ));
        }
        let t = std::time::Instant::now();
        let s = super::scan(guinea_syntax::Language::Rust, text.lines());
        let scan = t.elapsed();
        let t = std::time::Instant::now();
        let p = super::Picker::new(s, 0, false);
        eprintln!(
            "scan {scan:?} picker {:?} n={}",
            t.elapsed(),
            p.symbols.len()
        );
    }
}
