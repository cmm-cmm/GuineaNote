//! The formatted JSON view without building a `serde_json::Value`: the text
//! is checked once with `IgnoredAny` (no allocation per node), then
//! re-indented in one pass over its bytes. The output is the same text as
//! `serde_json::to_string_pretty` of the parsed value (numbers are kept as
//! written, as with `arbitrary_precision`; strings with escapes are
//! re-encoded the way serde_json writes them). Repeated keys stay as
//! written instead of keeping only the last one.
//!
//! Parsing a 4 MiB file into a `Value`, printing it and dropping it took
//! about two thirds of the review job; this pass takes a fraction of that.
use std::ops::Range;

/// The root value's kind and, for containers, its entry count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Root {
    Null,
    Bool,
    Number,
    String,
    Array(usize),
    Object(usize),
}

pub(super) struct Formatted {
    pub text: String,
    /// Values counted, at most `NODE_LIMIT` (as the tree view's metrics).
    pub nodes: usize,
    /// Deepest nesting among the counted values (root = 0).
    pub depth: usize,
    pub root: Root,
    /// For a root array: per item, the source range of its `name`, else
    /// `title`, else `id` value when the item is an object that has one.
    pub labels: Vec<Option<Range<usize>>>,
}

pub(super) const NODE_LIMIT: usize = 200_000;

/// `None` when `text` is not valid JSON; the caller then parses it the
/// usual way to report the error.
pub(super) fn format(text: &str) -> Option<Formatted> {
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    Some(Printer::new(text).run())
}

struct Frame {
    array: bool,
    /// Entries seen so far (keys for objects, items for arrays).
    count: usize,
    /// Best label found for the current root array item: priority (0 =
    /// name, 1 = title, 2 = id) and value range.
    label: Option<(u8, Range<usize>)>,
}

struct Printer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    at: usize,
    out: String,
    stack: Vec<Frame>,
    nodes: usize,
    depth: usize,
    root: Root,
    labels: Vec<Option<Range<usize>>>,
}

impl<'a> Printer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            at: 0,
            out: String::with_capacity(src.len() + src.len() / 2),
            stack: Vec::new(),
            nodes: 0,
            depth: 0,
            root: Root::Null,
            labels: Vec::new(),
        }
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.bytes.get(self.at) {
            if matches!(b, b' ' | b'\n' | b'\r' | b'\t') {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> u8 {
        self.bytes.get(self.at).copied().unwrap_or(0)
    }

    fn newline(&mut self) {
        self.out.push('\n');
        for _ in 0..self.stack.len() {
            self.out.push_str("  ");
        }
    }

    fn count_node(&mut self) {
        if self.nodes < NODE_LIMIT {
            self.nodes += 1;
            self.depth = self.depth.max(self.stack.len());
        }
    }

    /// The end of the string that starts at `self.at` (its opening quote).
    fn string_end(&self) -> (usize, bool) {
        let mut i = self.at + 1;
        let mut escaped = false;
        while i < self.bytes.len() {
            match self.bytes[i] {
                b'\\' => {
                    escaped = true;
                    i += 2;
                }
                b'"' => return (i + 1, escaped),
                _ => i += 1,
            }
        }
        (self.bytes.len(), escaped)
    }

    fn string(&mut self) -> Range<usize> {
        let start = self.at;
        let (end, escaped) = self.string_end();
        let raw = &self.src[start..end];
        if escaped {
            // Same escapes as serde_json writes: decode, then encode.
            match serde_json::from_str::<String>(raw).and_then(|s| serde_json::to_string(&s)) {
                Ok(encoded) => self.out.push_str(&encoded),
                Err(_) => self.out.push_str(raw),
            }
        } else {
            self.out.push_str(raw);
        }
        self.at = end;
        start..end
    }

    /// A number or literal: up to the next delimiter.
    fn scalar(&mut self) -> Range<usize> {
        let start = self.at;
        while let Some(b) = self.bytes.get(self.at) {
            if matches!(b, b',' | b']' | b'}' | b' ' | b'\n' | b'\r' | b'\t') {
                break;
            }
            self.at += 1;
        }
        let raw = &self.src[start..self.at];
        if raw.bytes().any(|b| matches!(b, b'e' | b'E')) {
            // serde_json writes exponents as `e+9` / `e-3`.
            match serde_json::from_str::<serde_json::Number>(raw) {
                Ok(number) => self.out.push_str(&number.to_string()),
                Err(_) => self.out.push_str(raw),
            }
        } else {
            self.out.push_str(raw);
        }
        start..self.at
    }

    /// One value at `self.at`; containers push a frame and return early.
    fn value(&mut self) -> Range<usize> {
        self.count_node();
        let start = self.at;
        match self.peek() {
            open @ (b'{' | b'[') => {
                let array = open == b'[';
                self.at += 1;
                self.skip_ws();
                let close = if array { b']' } else { b'}' };
                if self.peek() == close {
                    self.at += 1;
                    self.out.push_str(if array { "[]" } else { "{}" });
                    return start..self.at;
                }
                self.out.push(open as char);
                self.stack.push(Frame {
                    array,
                    count: 0,
                    label: None,
                });
                self.entry();
                start..start
            }
            b'"' => self.string(),
            _ => self.scalar(),
        }
    }

    /// Starts the next entry of the innermost container (after `[`, `{` or
    /// a comma): a new line, and for objects the key and ": ".
    fn entry(&mut self) {
        self.newline();
        self.skip_ws();
        let depth = self.stack.len();
        let frame = self.stack.last_mut().expect("inside a container");
        if frame.array {
            // A new root item: keep the previous item's label.
            if depth == 1 && frame.count > 0 {
                let label = frame.label.take().map(|(_, range)| range);
                self.labels.push(label);
            }
            frame.count += 1;
            return;
        }
        frame.count += 1;
        let key = self.string();
        self.skip_ws();
        self.at += 1; // ':'
        self.out.push_str(": ");
        self.skip_ws();
        // A root array item's label: `name`, else `title`, else `id`.
        if depth == 2 && self.stack[0].array {
            let rank = match &self.src[key] {
                "\"name\"" => Some(0),
                "\"title\"" => Some(1),
                "\"id\"" => Some(2),
                _ => None,
            };
            if let Some(rank) = rank {
                let start = self.at;
                let end = self.value_extent(start);
                let item = &mut self.stack[0];
                if item.label.as_ref().is_none_or(|(best, _)| rank < *best) {
                    item.label = Some((rank, start..end));
                }
            }
        }
    }

    /// Where the value starting at `start` ends (without printing it).
    fn value_extent(&self, start: usize) -> usize {
        let mut depth = 0usize;
        let mut i = start;
        while i < self.bytes.len() {
            match self.bytes[i] {
                b'"' => {
                    i += 1;
                    while i < self.bytes.len() && self.bytes[i] != b'"' {
                        i += if self.bytes[i] == b'\\' { 2 } else { 1 };
                    }
                    i += 1;
                    if depth == 0 {
                        return i;
                    }
                    continue;
                }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    if depth == 0 {
                        return i;
                    }
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                b',' | b' ' | b'\n' | b'\r' | b'\t' if depth == 0 => return i,
                _ => {}
            }
            i += 1;
        }
        i
    }

    fn run(mut self) -> Formatted {
        self.skip_ws();
        self.root = match self.peek() {
            b'{' => Root::Object(0),
            b'[' => Root::Array(0),
            b'"' => Root::String,
            b't' | b'f' => Root::Bool,
            b'n' => Root::Null,
            _ => Root::Number,
        };
        'values: loop {
            let depth = self.stack.len();
            self.value();
            if self.stack.len() > depth {
                // A container opened and its first entry started.
                continue;
            }
            // After a value: a comma starts the next entry, a bracket
            // closes containers until one has more entries.
            loop {
                if self.stack.is_empty() {
                    break 'values;
                }
                self.skip_ws();
                match self.peek() {
                    b',' => {
                        self.at += 1;
                        self.out.push(',');
                        self.entry();
                        continue 'values;
                    }
                    _ => {
                        self.at += 1;
                        let frame = self.stack.pop().expect("open container");
                        if self.stack.is_empty() {
                            match &mut self.root {
                                Root::Array(n) | Root::Object(n) => *n = frame.count,
                                _ => {}
                            }
                            if frame.array {
                                self.labels.push(frame.label.map(|(_, range)| range));
                            }
                        }
                        self.newline();
                        self.out.push(if frame.array { ']' } else { '}' });
                    }
                }
            }
        }
        Formatted {
            text: self.out,
            nodes: self.nodes,
            depth: self.depth,
            root: self.root,
            labels: self.labels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn serde_pretty(text: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        serde_json::to_string_pretty(&value).unwrap()
    }

    #[test]
    fn output_matches_serde_json_pretty_printing() {
        let cases = [
            "null",
            " true ",
            "-0",
            "1.50e+3",
            "123456789012345678901234567890",
            "\"tiếng Việt 漢字 👩‍💻\"",
            "\"a\\u00e9\\/b\\n\\t\\\"q\\\" \\ud83d\\ude00\"",
            "[]",
            "{}",
            "[ ]",
            "{ \n }",
            "[1,2,3]",
            "{\"a\":1,\"b\":[true,false,null],\"c\":{\"d\":\"e\",\"f\":[]},\"g\":{}}",
            "\r\n[ {\"name\" : \"An\", \"id\": 1}, {\"title\":\"T\"}, 5, [ [ ] , { } ], \"x\" ]\t",
            "{\"k\\\"ey\":\"v\",\"über\":{\"ß\":[1.0,-2,3e-7]}}",
            "[[[[[[[[[[1]]]]]]]]]]",
        ];
        for text in cases {
            let formatted = format(text).expect(text);
            assert_eq!(formatted.text, serde_pretty(text), "{text}");
        }
    }

    #[test]
    fn invalid_json_is_left_to_the_value_parser() {
        for text in ["", "{", "[1,]", "{\"a\" 1}", "tru", "[1] 2", "\"\\x\""] {
            assert!(format(text).is_none(), "{text}");
        }
    }

    #[test]
    fn metrics_and_root_match_the_value_tree() {
        let text = "[{\"id\":7,\"name\":\"An\"},{\"title\":\"Sổ\"},3,{\"x\":{\"id\":9}}]";
        let f = format(text).unwrap();
        assert_eq!(f.root, Root::Array(4));
        // 1 root + 2 + 1 + 1 + 1 + 1 (x's object) + 1 (inner id) + 1 + 1
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        fn count(v: &serde_json::Value, d: usize, n: &mut usize, m: &mut usize) {
            *n += 1;
            *m = (*m).max(d);
            match v {
                serde_json::Value::Array(a) => a.iter().for_each(|v| count(v, d + 1, n, m)),
                serde_json::Value::Object(o) => o.values().for_each(|v| count(v, d + 1, n, m)),
                _ => {}
            }
        }
        let (mut nodes, mut depth) = (0, 0);
        count(&value, 0, &mut nodes, &mut depth);
        assert_eq!((f.nodes, f.depth), (nodes, depth));
        let labels: Vec<Option<&str>> = f
            .labels
            .iter()
            .map(|r| r.clone().map(|r| &text[r]))
            .collect();
        // name beats id; a nested id is not the item's label.
        assert_eq!(labels, [Some("\"An\""), Some("\"Sổ\""), None, None]);
    }

    #[test]
    fn large_generated_document_matches_serde() {
        let mut text = String::from("{\"rows\":[");
        for i in 0..2000 {
            if i > 0 {
                text.push(',');
            }
            text.push_str(&format!(
                "{{\"id\":{i},\"name\":\"Nguyễn {i}\",\"tags\":[\"a\",\"b\\\\c\"],\"score\":{}.25,\"ok\":{}}}",
                i * 3,
                i % 2 == 0
            ));
        }
        text.push_str("],\"meta\":{\"count\":2000}}");
        let (ours, theirs) = (format(&text).unwrap().text, serde_pretty(&text));
        assert!(
            ours == theirs,
            "differs at byte {:?}",
            ours.bytes().zip(theirs.bytes()).position(|(a, b)| a != b)
        );
    }

    /// Random documents (a fixed-seed generator) with odd spacing, escapes,
    /// wide characters and deep nesting print exactly as serde_json does.
    #[test]
    fn random_documents_match_serde_json() {
        struct Rng(u64);
        impl Rng {
            fn next(&mut self, n: u64) -> u64 {
                self.0 = self
                    .0
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (self.0 >> 33) % n
            }
        }
        fn ws(r: &mut Rng, out: &mut String) {
            for _ in 0..r.next(3) {
                out.push([' ', '\n', '\t', '\r'][r.next(4) as usize]);
            }
        }
        fn string(r: &mut Rng, out: &mut String) {
            const PARTS: [&str; 10] = [
                "a",
                "Việt",
                "漢",
                "👩‍💻",
                "\\n",
                "\\\"",
                "\\u00e9",
                "\\/",
                "\\\\",
                " ",
            ];
            out.push('"');
            for _ in 0..r.next(5) {
                out.push_str(PARTS[r.next(10) as usize]);
            }
            out.push('"');
        }
        fn value(r: &mut Rng, depth: u32, out: &mut String) {
            ws(r, out);
            match if depth > 5 { r.next(4) } else { r.next(6) } {
                0 => out.push_str(["true", "false", "null"][r.next(3) as usize]),
                1 => out.push_str(
                    [
                        "0",
                        "-12",
                        "3.250",
                        "1e9",
                        "-0.5E-3",
                        "18446744073709551616",
                    ][r.next(6) as usize],
                ),
                2 | 3 => string(r, out),
                4 => {
                    out.push('[');
                    for i in 0..r.next(4) {
                        if i > 0 {
                            out.push(',');
                        }
                        value(r, depth + 1, out);
                    }
                    ws(r, out);
                    out.push(']');
                }
                _ => {
                    out.push('{');
                    for i in 0..r.next(4) {
                        if i > 0 {
                            out.push(',');
                        }
                        ws(r, out);
                        // Distinct keys: repeated keys are kept as written.
                        out.push_str(&format!("\"k{i}\""));
                        ws(r, out);
                        out.push(':');
                        value(r, depth + 1, out);
                    }
                    ws(r, out);
                    out.push('}');
                }
            }
            ws(r, out);
        }
        let mut rng = Rng(20261220);
        for _ in 0..3000 {
            let mut text = String::new();
            value(&mut rng, 0, &mut text);
            let formatted = format(&text).unwrap_or_else(|| panic!("valid: {text}"));
            assert_eq!(formatted.text, serde_pretty(&text), "{text}");
        }
    }
}
