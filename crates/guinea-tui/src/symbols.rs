//! Go to section (Ctrl+R): the headings of a Markdown document, the
//! `[sections]` of TOML/INI/config files, YAML top-level keys and SQL
//! `CREATE` objects, in a filterable list. Enter selects the name in the
//! editor.
//!
//! The scanner reads one line at a time and does not parse, so it is fast on
//! large files and never fails.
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

/// Whether the language has an outline: Markdown headings, the sections
/// of TOML/INI/config files, YAML top-level keys and SQL `CREATE` objects.
/// Programming languages have none: Guinea Note is for reading content and
/// data, not for code navigation.
pub fn supports(language: Language) -> bool {
    matches!(
        language,
        Language::Markdown
            | Language::Toml
            | Language::Ini
            | Language::Config
            | Language::Yaml
            | Language::Sql
    )
}

/// The symbol a line defines, as (kind, byte offset of the name, name).
fn definition(language: Language, line: &str) -> Option<(&'static str, usize, &str)> {
    use Language as L;
    let trimmed = line.trim_start();
    let lead = line.len() - trimmed.len();
    // Offset of `name` (a slice of `line`) in `line`.
    let offset = |name: &str| name.as_ptr() as usize - line.as_ptr() as usize;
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
        _ => None,
    }
}

/// Whether a line is a comment (so its words are not definitions).
fn comment(language: Language, trimmed: &str) -> bool {
    use Language as L;
    match language {
        L::Yaml | L::Toml => trimmed.starts_with('#'),
        L::Sql => trimmed.starts_with("--"),
        L::Ini | L::Config => trimmed.starts_with([';', '#']),
        _ => false,
    }
}

/// Scan `lines` (each without its line break) for symbols.
pub fn scan<'a>(language: Language, lines: impl Iterator<Item = &'a str>) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut indents: Vec<usize> = Vec::new();
    let mut fence = false;
    for (number, line) in lines.take(MAX_LINES).enumerate() {
        let line = if line.len() > MAX_LINE {
            match line.char_indices().nth(MAX_LINE) {
                Some((end, _)) => &line[..end],
                None => line,
            }
        } else {
            line
        };
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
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
        let Some((kind, at, name)) = definition(language, line) else {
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
    fn headings_have_levels_and_columns() {
        let text = "# Guide\n\n## Install ##\ntext\n### Linux\n";
        assert_eq!(
            names(Language::Markdown, text),
            vec![
                ("Guide".into(), "#", 0, 2),
                ("Install".into(), "##", 2, 3),
                ("Linux".into(), "###", 4, 4),
            ]
        );
        let levels: Vec<usize> = scan(Language::Markdown, text.lines())
            .iter()
            .map(|s| s.level)
            .collect();
        assert_eq!(levels, vec![0, 1, 2]);
    }

    #[test]
    fn code_languages_have_no_outline() {
        for language in [
            Language::Rust,
            Language::Python,
            Language::JavaScript,
            Language::Shell,
        ] {
            assert!(!supports(language));
            assert!(scan(language, "fn main() {}\ndef f():\n".lines()).is_empty());
        }
        assert!(supports(Language::Markdown) && supports(Language::Yaml));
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
            just_names(Language::Ini, "; note\n[server]\nport=1\n"),
            vec!["server"]
        );
        assert_eq!(
            just_names(Language::Yaml, "name: ci\non:\n  push:\njobs:\n  build:\n"),
            vec!["name", "on", "jobs"]
        );
    }

    #[test]
    fn picker_filters_by_substring_then_letters_in_order() {
        let symbols = scan(
            Language::Markdown,
            "# get_user\n# render\n# update_user\n".lines(),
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
            text.push_str(&format!("## Section {i}\n\nSome text about item {i}.\n\n"));
        }
        let t = std::time::Instant::now();
        let s = super::scan(guinea_syntax::Language::Markdown, text.lines());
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
