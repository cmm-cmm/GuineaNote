//! Table model behind the interactive data grid (CSV/TSV, delimited raw text,
//! and record sets found in JSON/JSONL, XML, YAML and TOML).
//!
//! The worker builds a [`Grid`] once per document revision: every cell is
//! stored in one text arena with `u32` offsets, and per-column statistics are
//! computed up front. Frames draw only the visible rows, so moving the cell
//! cursor, scrolling columns and toggling the record panel never re-render.
//! Sorting and filtering produce a row order on a worker ([`order`]).
//!
//! Bounds: at most 100,000 rows, 2,000,000 cells, 256 columns and 24 MiB of
//! cell text; anything beyond is counted and reported, never silently lost.
use serde_json::Value;
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_GRID_ROWS: usize = 100_000;
const MAX_GRID_CELLS: usize = 2_000_000;
const MAX_GRID_TEXT: usize = 24 * 1024 * 1024;
pub const MAX_GRID_COLUMNS: usize = 256;
const WIDTH_SAMPLE: usize = 2_000;
pub const MAX_CELL_WIDTH: usize = 40;
const MAX_DISTINCT: usize = 10_000;
const MAX_FLATTEN_DEPTH: usize = 2;
const SNIFF_LINES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Empty,
    Integer,
    Number,
    Boolean,
    Date,
    Text,
}

impl Kind {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Integer => "int",
            Self::Number => "num",
            Self::Boolean => "bool",
            Self::Date => "date",
            Self::Text => "text",
        }
    }

    pub fn numeric(self) -> bool {
        matches!(self, Self::Integer | Self::Number)
    }
}

pub fn classify(raw: &str) -> Kind {
    classify_in(raw, false)
}

/// Number in `raw`; with `comma`, `9,5` also reads as 9.5 (semicolon files
/// exported with a decimal comma, as in Vietnamese and European locales).
pub fn parse_number(raw: &str, comma: bool) -> Option<f64> {
    let s = raw.trim();
    if let Ok(v) = s.parse::<f64>() {
        return v.is_finite().then_some(v);
    }
    if comma && s.matches(',').count() == 1 && !s.contains('.') {
        return s
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite());
    }
    None
}

pub fn classify_in(raw: &str, comma: bool) -> Kind {
    classify_value(raw.trim(), comma).0
}

/// Kind of an already trimmed, non-empty `s`, with its number when it is
/// one. Column statistics need both, so a cell is parsed once.
fn classify_value(s: &str, comma: bool) -> (Kind, Option<f64>) {
    if s.is_empty() {
        return (Kind::Empty, None);
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        return (Kind::Boolean, None);
    }
    if let Ok(n) = s.parse::<i64>() {
        // An integer converts to the same f64 as parsing its text, apart
        // from the sign of zero.
        let v = if n == 0 && s.starts_with('-') {
            -0.0
        } else {
            n as f64
        };
        return (Kind::Integer, Some(v));
    }
    if let Some(v) = parse_number(s, comma) {
        return (Kind::Number, Some(v));
    }
    if looks_like_date(s) {
        return (Kind::Date, None);
    }
    (Kind::Text, None)
}

fn looks_like_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[0..4].iter().all(u8::is_ascii_digit)
        && matches!(b[4], b'-' | b'/')
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b[4]
        && b[8..10].iter().all(u8::is_ascii_digit)
}

pub fn merge(a: Kind, b: Kind) -> Kind {
    if a == Kind::Empty {
        return b;
    }
    if b == Kind::Empty || a == b {
        return a;
    }
    match (a, b) {
        (Kind::Integer, Kind::Number) | (Kind::Number, Kind::Integer) => Kind::Number,
        _ => Kind::Text,
    }
}

/// Terminal cells a cell value needs on one row (controls count as one).
pub fn display_width(text: &str) -> usize {
    text.graphemes(true)
        .map(|g| {
            if g.chars().any(char::is_control) {
                1
            } else {
                ratatui::text::Span::raw(g).width()
            }
        })
        .sum()
}

/// Field separator of delimited text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delim {
    Comma,
    Semicolon,
    Tab,
    Pipe,
    /// Columns aligned with two or more spaces (or tabs), as in reports.
    Aligned,
    /// Any run of whitespace; the last column keeps the rest of the line.
    Whitespace,
}

impl Delim {
    fn byte(self) -> Option<u8> {
        match self {
            Self::Comma => Some(b','),
            Self::Semicolon => Some(b';'),
            Self::Tab => Some(b'\t'),
            Self::Pipe => Some(b'|'),
            Self::Aligned | Self::Whitespace => None,
        }
    }

    /// The separator in words, for the grid's summary line.
    pub fn name(self, vi: bool) -> &'static str {
        match (self, vi) {
            (Self::Comma, false) => "separator ,",
            (Self::Comma, true) => "dấu tách ,",
            (Self::Semicolon, false) => "separator ;",
            (Self::Semicolon, true) => "dấu tách ;",
            (Self::Tab, false) => "separator Tab",
            (Self::Tab, true) => "dấu tách Tab",
            (Self::Pipe, false) => "separator |",
            (Self::Pipe, true) => "dấu tách |",
            (Self::Aligned, false) => "aligned columns",
            (Self::Aligned, true) => "cột thẳng hàng",
            (Self::Whitespace, false) => "separated by spaces",
            (Self::Whitespace, true) => "tách bằng khoảng trắng",
        }
    }
}

/// Separators considered for `.csv` files (comma wins ties).
pub const CSV_DELIMS: &[Delim] = &[Delim::Comma, Delim::Semicolon, Delim::Tab, Delim::Pipe];
/// Separators considered for raw text reviewed as a table.
pub const TEXT_DELIMS: &[Delim] = &[
    Delim::Tab,
    Delim::Comma,
    Delim::Semicolon,
    Delim::Pipe,
    Delim::Aligned,
    Delim::Whitespace,
];

fn split_aligned(line: &str) -> Vec<&str> {
    let line = line.trim();
    let mut fields = Vec::new();
    let bytes = line.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let gap = if bytes[i] == b'\t' {
            1
        } else if bytes[i] == b' ' && bytes.get(i + 1) == Some(&b' ') {
            2
        } else {
            0
        };
        if gap == 0 {
            i += 1;
            continue;
        }
        fields.push(&line[start..i]);
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        start = i;
    }
    if start < line.len() || fields.is_empty() {
        fields.push(&line[start..]);
    }
    fields
}

/// Splits on whitespace runs into at most `limit` fields (0 = no limit); the
/// last field keeps the remainder of the line verbatim.
fn split_whitespace(line: &str, limit: usize) -> Vec<&str> {
    let line = line.trim();
    let mut fields = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        if limit > 0 && fields.len() + 1 == limit {
            fields.push(rest);
            break;
        }
        match rest.find(char::is_whitespace) {
            Some(end) => {
                fields.push(&rest[..end]);
                rest = rest[end..].trim_start();
            }
            None => {
                fields.push(rest);
                break;
            }
        }
    }
    fields
}

fn field_count(line: &str, delim: Delim) -> usize {
    match delim.byte() {
        Some(byte) => {
            let mut quoted = false;
            let mut count = 1;
            for &b in line.as_bytes() {
                if b == b'"' {
                    quoted = !quoted;
                } else if b == byte && !quoted {
                    count += 1;
                }
            }
            count
        }
        None => split_aligned(line).len(),
    }
}

/// Picks the separator that splits the first lines into the most consistent
/// number of fields (at least two). Earlier entries win ties.
pub fn sniff(text: &str, allowed: &[Delim]) -> Delim {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(SNIFF_LINES)
        .collect();
    let mut best = (allowed[0], 0.0f64);
    if lines.is_empty() {
        return best.0;
    }
    let limit = split_whitespace(lines[0], 0).len();
    for (rank, &delim) in allowed.iter().enumerate() {
        let mut frequency: HashMap<usize, usize> = HashMap::new();
        for line in &lines {
            let count = if delim == Delim::Whitespace {
                split_whitespace(line, limit).len()
            } else {
                field_count(line, delim)
            };
            *frequency.entry(count).or_default() += 1;
        }
        let (mode, hits) = frequency
            .into_iter()
            .max_by_key(|&(count, hits)| (hits, count))
            .unwrap_or((1, 0));
        if mode < 2 {
            continue;
        }
        let consistency = hits as f64 / lines.len() as f64;
        let needed = if delim.byte().is_some() { 0.5 } else { 0.8 };
        if consistency < needed {
            continue;
        }
        // Whitespace splitting is the last resort: it fits most prose.
        let penalty = match delim {
            Delim::Aligned => 0.05,
            Delim::Whitespace => 0.15,
            _ => 0.0,
        };
        let score = consistency - penalty + (mode.min(64) as f64) * 0.001 - rank as f64 * 0.0001;
        if score > best.1 {
            best = (delim, score);
        }
    }
    best.0
}

/// Whether the first row names the columns: true unless it holds a number,
/// boolean or date (headers are words).
fn detect_header(first: &[String]) -> bool {
    !first.iter().any(|cell| {
        matches!(
            classify(cell),
            Kind::Integer | Kind::Number | Kind::Boolean | Kind::Date
        )
    })
}

/// Spreadsheet column names: A, B, …, Z, AA, AB, …
pub fn letters(mut index: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (index % 26) as u8);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub struct Column {
    pub kind: Kind,
    /// Natural display width (header included), at most [`MAX_CELL_WIDTH`].
    pub width: usize,
    pub filled: usize,
    pub empty: usize,
    pub distinct: usize,
    pub distinct_capped: bool,
    pub min: Option<String>,
    pub max: Option<String>,
    pub sum: f64,
    pub mean: Option<f64>,
    /// Most frequent values that occur more than once.
    pub top: Vec<(String, usize)>,
}

pub struct Grid {
    /// Source format, e.g. `CSV`, `JSON · items`, `XML <book>`.
    pub format: String,
    pub delimiter: Option<Delim>,
    /// For delimited text: whether the first row is used as the header.
    pub header_row: Option<bool>,
    /// `9,5` is a number (semicolon-separated text).
    pub decimal_comma: bool,
    pub headers: Vec<String>,
    pub columns: Vec<Column>,
    text: String,
    ends: Vec<u32>,
    starts: Vec<u32>,
    /// 1 when stored row 0 is the header row.
    skip: usize,
    /// Data records seen in the source (may exceed the stored rows).
    pub total_rows: usize,
    /// Data rows whose field count differs from the header.
    pub ragged: usize,
    /// More columns than [`MAX_GRID_COLUMNS`] were present.
    pub capped_columns: bool,
    /// Stored cell budget ran out before the last record.
    pub capped_cells: bool,
}

impl Grid {
    pub fn rows(&self) -> usize {
        self.starts.len() - 1 - self.skip
    }

    pub fn cols(&self) -> usize {
        self.headers.len()
    }

    fn stored(&self, row: usize, col: usize) -> &str {
        let start = self.starts[row] as usize;
        let end = self.starts[row + 1] as usize;
        if start + col >= end {
            return "";
        }
        let index = start + col;
        let from = if index == 0 {
            0
        } else {
            self.ends[index - 1] as usize
        };
        &self.text[from..self.ends[index] as usize]
    }

    pub fn cell(&self, row: usize, col: usize) -> &str {
        self.stored(row + self.skip, col)
    }

    pub fn number(&self, row: usize, col: usize) -> Option<f64> {
        parse_number(self.cell(row, col), self.decimal_comma)
    }

    pub fn kind_of(&self, raw: &str) -> Kind {
        classify_in(raw, self.decimal_comma)
    }

    fn fields(&self, row: usize) -> usize {
        let row = row + self.skip;
        (self.starts[row + 1] - self.starts[row]) as usize
    }

    /// Stored rows are fewer than the records in the source.
    pub fn truncated(&self) -> bool {
        self.total_rows > self.rows() || self.capped_cells
    }

    pub fn bytes(&self) -> usize {
        self.text.capacity()
            + (self.ends.capacity() + self.starts.capacity()) * 4
            + self
                .headers
                .iter()
                .map(|h| h.capacity() + 24)
                .sum::<usize>()
            + self.columns.len() * std::mem::size_of::<Column>()
            + 256
    }

    /// Row as tab-separated text (tabs/newlines inside cells become spaces).
    pub fn row_tsv(&self, row: usize) -> String {
        (0..self.cols())
            .map(|c| self.cell(row, c).replace(['\t', '\r', '\n'], " "))
            .collect::<Vec<_>>()
            .join("\t")
    }

    /// `rows` (grid rows, in view order) as text for an AI prompt or another
    /// program: a Markdown table, CSV (RFC 4180 quoting) or a JSON array of
    /// objects keyed by the headers, numbers and booleans typed.
    pub fn export(&self, rows: &[usize], format: Export) -> String {
        let cols = self.cols();
        let mut out = String::new();
        match format {
            Export::Markdown => {
                let cell = |text: &str| {
                    text.replace('\\', "\\\\")
                        .replace('|', "\\|")
                        .replace("\r\n", "<br>")
                        .replace(['\r', '\n'], "<br>")
                };
                out.push('|');
                for header in &self.headers {
                    out.push(' ');
                    out.push_str(&cell(header));
                    out.push_str(" |");
                }
                out.push_str("\n|");
                for c in 0..cols {
                    out.push_str(if self.columns.get(c).is_some_and(|k| k.kind.numeric()) {
                        " ---: |"
                    } else {
                        " --- |"
                    });
                }
                out.push('\n');
                for &row in rows {
                    out.push('|');
                    for c in 0..cols {
                        out.push(' ');
                        out.push_str(&cell(self.cell(row, c)));
                        out.push_str(" |");
                    }
                    out.push('\n');
                }
            }
            Export::Csv => {
                let field = |text: &str, out: &mut String| {
                    if text.contains([',', '"', '\n', '\r'])
                        || text.starts_with(' ')
                        || text.ends_with(' ')
                    {
                        out.push('"');
                        out.push_str(&text.replace('"', "\"\""));
                        out.push('"');
                    } else {
                        out.push_str(text);
                    }
                };
                for (c, header) in self.headers.iter().enumerate() {
                    if c > 0 {
                        out.push(',');
                    }
                    field(header, &mut out);
                }
                out.push('\n');
                for &row in rows {
                    for c in 0..cols {
                        if c > 0 {
                            out.push(',');
                        }
                        field(self.cell(row, c), &mut out);
                    }
                    out.push('\n');
                }
            }
            Export::Json => {
                let records: Vec<Value> = rows
                    .iter()
                    .map(|&row| {
                        let mut object = serde_json::Map::new();
                        for (c, header) in self.headers.iter().enumerate() {
                            let raw = self.cell(row, c);
                            let value = match self.kind_of(raw) {
                                Kind::Empty => Value::Null,
                                Kind::Integer if raw.trim().parse::<i64>().is_ok() => {
                                    Value::Number(raw.trim().parse::<i64>().unwrap_or(0).into())
                                }
                                Kind::Integer | Kind::Number => self
                                    .number(row, c)
                                    .and_then(serde_json::Number::from_f64)
                                    .map_or_else(|| Value::String(raw.to_string()), Value::Number),
                                Kind::Boolean => match raw.to_ascii_lowercase().as_str() {
                                    "true" | "yes" => Value::Bool(true),
                                    "false" | "no" => Value::Bool(false),
                                    _ => Value::String(raw.to_string()),
                                },
                                _ => Value::String(raw.to_string()),
                            };
                            let mut key = header.clone();
                            let mut n = 2;
                            while object.contains_key(&key) {
                                key = format!("{header}_{n}");
                                n += 1;
                            }
                            object.insert(key, value);
                        }
                        Value::Object(object)
                    })
                    .collect();
                out = serde_json::to_string_pretty(&Value::Array(records)).unwrap_or_default();
                out.push('\n');
            }
        }
        out
    }
}

/// Formats for [`Grid::export`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    Markdown,
    Csv,
    Json,
}

impl Export {
    pub const ALL: [Self; 3] = [Self::Markdown, Self::Csv, Self::Json];
    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Csv => "CSV",
            Self::Json => "JSON",
        }
    }
    /// The Markdown fence language for the exported text (none for a table).
    pub fn fence(self) -> Option<&'static str> {
        match self {
            Self::Markdown => None,
            Self::Csv => Some("csv"),
            Self::Json => Some("json"),
        }
    }
}

pub(super) enum Headers {
    /// Names supplied by the source (JSON keys, XML paths).
    Given(Vec<String>),
    /// Delimited text: decide from the first row (`None`) or force.
    FirstRow(Option<bool>),
}

pub(super) struct Builder {
    text: String,
    ends: Vec<u32>,
    starts: Vec<u32>,
    total: usize,
    max_fields: usize,
    capped_columns: bool,
    capped_cells: bool,
    full: bool,
    pub(super) decimal_comma: bool,
}

impl Builder {
    pub(super) fn new() -> Self {
        Self {
            text: String::new(),
            ends: Vec::new(),
            starts: vec![0],
            total: 0,
            max_fields: 0,
            capped_columns: false,
            capped_cells: false,
            full: false,
            decimal_comma: false,
        }
    }

    fn rows(&self) -> usize {
        self.starts.len() - 1
    }

    /// Appends one record; returns false once storage is full (records are
    /// still counted).
    pub(super) fn row<'a>(&mut self, cells: impl IntoIterator<Item = &'a str>) -> bool {
        self.total += 1;
        if self.full {
            return false;
        }
        // One extra row may be the header of delimited text.
        if self.rows() > MAX_GRID_ROWS {
            self.full = true;
            return false;
        }
        let mark_ends = self.ends.len();
        let mark_text = self.text.len();
        let mut count = 0;
        for cell in cells {
            if count == MAX_GRID_COLUMNS {
                self.capped_columns = true;
                break;
            }
            if self.ends.len() >= MAX_GRID_CELLS || self.text.len() + cell.len() > MAX_GRID_TEXT {
                self.ends.truncate(mark_ends);
                self.text.truncate(mark_text);
                self.full = true;
                self.capped_cells = true;
                return false;
            }
            self.text.push_str(cell);
            self.ends.push(self.text.len() as u32);
            count += 1;
        }
        self.starts.push(self.ends.len() as u32);
        self.max_fields = self.max_fields.max(count);
        true
    }

    pub(super) fn finish(self, format: String, delimiter: Option<Delim>, headers: Headers) -> Grid {
        let mut grid = Grid {
            format,
            delimiter,
            header_row: None,
            decimal_comma: self.decimal_comma,
            headers: Vec::new(),
            columns: Vec::new(),
            text: self.text,
            ends: self.ends,
            starts: self.starts,
            skip: 0,
            total_rows: self.total,
            ragged: 0,
            capped_columns: self.capped_columns,
            capped_cells: self.capped_cells,
        };
        let stored_rows = grid.starts.len() - 1;
        let mut expected = self.max_fields;
        match headers {
            Headers::Given(names) => {
                grid.headers = names;
            }
            Headers::FirstRow(force) => {
                let first: Vec<String> = if stored_rows > 0 {
                    (0..grid.fields_stored(0))
                        .map(|c| grid.stored(0, c).to_string())
                        .collect()
                } else {
                    Vec::new()
                };
                let header = stored_rows > 0 && force.unwrap_or_else(|| detect_header(&first));
                grid.header_row = Some(header);
                if header {
                    grid.skip = 1;
                    grid.total_rows = grid.total_rows.saturating_sub(1);
                    expected = first.len();
                    grid.headers = first
                        .iter()
                        .enumerate()
                        .map(|(i, h)| {
                            let name = h.trim();
                            if name.is_empty() {
                                letters(i)
                            } else {
                                name.to_string()
                            }
                        })
                        .collect();
                } else if stored_rows > MAX_GRID_ROWS {
                    // The row kept for a possible header is data after all.
                    grid.starts.truncate(MAX_GRID_ROWS + 1);
                }
                grid.ragged = (0..grid.rows())
                    .filter(|&r| grid.fields(r) != expected)
                    .count();
            }
        }
        let width = self.max_fields.max(grid.headers.len()).max(1);
        while grid.headers.len() < width {
            grid.headers.push(letters(grid.headers.len()));
        }
        grid.columns = (0..grid.cols()).map(|c| column_stats(&grid, c)).collect();
        grid
    }
}

impl Grid {
    fn fields_stored(&self, row: usize) -> usize {
        (self.starts[row + 1] - self.starts[row]) as usize
    }
}

fn format_number(value: f64, comma: bool) -> String {
    let text = if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        let text = format!("{value:.4}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    // Statistics follow the file's own notation, so `9,5` stays `9,5`.
    if comma { text.replace('.', ",") } else { text }
}

fn column_stats(grid: &Grid, col: usize) -> Column {
    let mut kind = Kind::Empty;
    let mut width = display_width(&grid.headers[col]).clamp(3, MAX_CELL_WIDTH);
    let mut filled = 0;
    let mut empty = 0;
    // Per-process seeded, several times cheaper than SipHash on short cells.
    let mut counts: foldhash::HashMap<&str, usize> = foldhash::HashMap::default();
    let mut capped = false;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0;
    let mut numbers = 0usize;
    for row in 0..grid.rows() {
        let raw = grid.cell(row, col);
        let value = raw.trim();
        if row < WIDTH_SAMPLE && width < MAX_CELL_WIDTH {
            width = width.max(display_width(raw).min(MAX_CELL_WIDTH));
        }
        if value.is_empty() {
            empty += 1;
            continue;
        }
        filled += 1;
        // Text absorbs every other kind, so a text column skips parsing.
        if kind != Kind::Text {
            let (cell, number) = classify_value(value, grid.decimal_comma);
            kind = merge(kind, cell);
            if let Some(v) = number {
                min = min.min(v);
                max = max.max(v);
                sum += v;
                numbers += 1;
            }
        }
        if let Some(count) = counts.get_mut(value) {
            *count += 1;
        } else if counts.len() < MAX_DISTINCT {
            counts.insert(value, 1);
        } else {
            capped = true;
        }
    }
    let mut column = Column {
        kind,
        width,
        filled,
        empty,
        distinct: counts.len(),
        distinct_capped: capped,
        min: None,
        max: None,
        sum: 0.0,
        mean: None,
        top: Vec::new(),
    };
    // A numeric column holds only numbers, so every filled cell was summed.
    if kind.numeric() && numbers > 0 {
        column.min = Some(format_number(min, grid.decimal_comma));
        column.max = Some(format_number(max, grid.decimal_comma));
        column.sum = sum;
        column.mean = Some(sum / numbers as f64);
    } else if matches!(kind, Kind::Date | Kind::Text) && filled > 0 {
        column.min = counts.keys().min().map(|s| s.to_string());
        column.max = counts.keys().max().map(|s| s.to_string());
    }
    let mut top: Vec<(&str, usize)> = counts.into_iter().filter(|&(_, n)| n > 1).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    column.top = top
        .into_iter()
        .take(3)
        .map(|(v, n)| (v.to_string(), n))
        .collect();
    column
}

pub fn format_stat(value: f64, comma: bool) -> String {
    format_number(value, comma)
}

// ---------------------------------------------------------------------------
// Delimited text
// ---------------------------------------------------------------------------

pub(super) fn delimited(
    text: &str,
    format: &str,
    delim: Delim,
    header: Option<bool>,
) -> Result<Grid, String> {
    let mut builder = Builder::new();
    builder.decimal_comma = delim == Delim::Semicolon;
    match delim.byte() {
        // Without a quote character every record is one line and every field
        // a slice of it, so the text is split in place: no copy into the CSV
        // reader and no second UTF-8 check. Records end at `\r`, `\n` or
        // both, blank lines are skipped and a leading byte order mark is
        // dropped, exactly as the CSV reader does.
        Some(byte) if !text.as_bytes().contains(&b'"') => {
            let body = text.strip_prefix('\u{feff}').unwrap_or(text);
            for line in split_bytes(body, |b| b == b'\n' || b == b'\r') {
                if !line.is_empty() {
                    builder.row(split_bytes(line, |b| b == byte));
                }
            }
        }
        Some(byte) => {
            let mut reader = csv::ReaderBuilder::new()
                .has_headers(false)
                .flexible(true)
                .delimiter(byte)
                .from_reader(text.as_bytes());
            let mut record = csv::StringRecord::new();
            loop {
                match reader.read_record(&mut record) {
                    Ok(true) => {
                        builder.row(record.iter());
                    }
                    Ok(false) => break,
                    Err(e) => return Err(format!("{format}: {e}")),
                }
            }
        }
        None => {
            let mut limit = 0;
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                let fields = if delim == Delim::Aligned {
                    split_aligned(line)
                } else {
                    split_whitespace(line, limit)
                };
                if limit == 0 {
                    limit = fields.len();
                }
                builder.row(fields);
            }
        }
    }
    Ok(builder.finish(format.to_string(), Some(delim), Headers::FirstRow(header)))
}

/// Pieces of `text` between bytes matching `at` (always ASCII here, so every
/// cut is a character boundary). Cells are short, so a plain byte scan beats
/// the setup of a substring search per cell.
fn split_bytes(text: &str, at: impl Fn(u8) -> bool) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let current = rest?;
        match current.bytes().position(&at) {
            Some(i) => {
                rest = Some(&current[i + 1..]);
                Some(&current[..i])
            }
            None => {
                rest = None;
                Some(current)
            }
        }
    })
}

// ---------------------------------------------------------------------------
// Record sets (JSON and values converted to JSON)
// ---------------------------------------------------------------------------

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(items) => {
            if items.len() <= 20 && items.iter().all(|v| !v.is_array() && !v.is_object()) {
                items.iter().map(scalar).collect::<Vec<_>>().join(", ")
            } else {
                format!("[{}]", items.len())
            }
        }
        Value::Object(map) => format!("{{{}}}", map.len()),
    }
}

fn flatten(prefix: &str, value: &Value, depth: usize, out: &mut Vec<(String, String)>) {
    match value {
        // An empty record contributes no fields.
        Value::Object(map) if map.is_empty() && prefix.is_empty() => {}
        Value::Object(map) if depth <= MAX_FLATTEN_DEPTH && !map.is_empty() => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&path, child, depth + 1, out);
            }
        }
        _ => out.push((
            if prefix.is_empty() {
                "value".into()
            } else {
                prefix.to_string()
            },
            scalar(value),
        )),
    }
}

/// Flattens records (nested objects become `a.b` columns) into a grid.
pub(super) fn records(format: String, items: &[&Value]) -> Option<Grid> {
    if items.is_empty() {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut capped = false;
    let mut fields = Vec::new();
    for item in items.iter().take(MAX_GRID_ROWS) {
        fields.clear();
        flatten("", item, 0, &mut fields);
        for (name, _) in fields.drain(..) {
            if index.contains_key(&name) {
                continue;
            }
            if names.len() == MAX_GRID_COLUMNS {
                capped = true;
                continue;
            }
            index.insert(name.clone(), names.len());
            names.push(name);
        }
    }
    let mut builder = Builder::new();
    let mut row: Vec<String> = vec![String::new(); names.len()];
    let mut used = 0;
    for item in items {
        fields.clear();
        flatten("", item, 0, &mut fields);
        for cell in row.iter_mut().take(used) {
            cell.clear();
        }
        used = 0;
        for (name, value) in fields.drain(..) {
            if let Some(&col) = index.get(&name) {
                row[col] = value;
                used = used.max(col + 1);
            }
        }
        if !builder.row(row[..used].iter().map(String::as_str)) && builder.full {
            builder.total = items.len();
            break;
        }
    }
    let mut grid = builder.finish(format, None, Headers::Given(names));
    grid.capped_columns |= capped;
    Some(grid)
}

/// Key/value/type rows for an object without a record array.
pub(super) fn properties(format: String, map: &serde_json::Map<String, Value>) -> Grid {
    let mut builder = Builder::new();
    for (key, value) in map {
        let kind = match value {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        let text = scalar(value);
        builder.row([key.as_str(), text.as_str(), kind]);
    }
    builder.finish(
        format,
        None,
        Headers::Given(vec!["key".into(), "value".into(), "type".into()]),
    )
}

/// The largest array of objects at depth ≤ 2, with its key path.
fn record_array(value: &Value) -> Option<(String, &Vec<Value>)> {
    fn visit<'a>(
        value: &'a Value,
        path: &str,
        depth: usize,
        best: &mut Option<(String, &'a Vec<Value>)>,
    ) {
        match value {
            Value::Array(items)
                if !items.is_empty() && items.iter().take(256).all(Value::is_object) =>
            {
                if best.as_ref().is_none_or(|(_, b)| items.len() > b.len()) {
                    *best = Some((path.to_string(), items));
                }
            }
            Value::Object(map) if depth < 2 => {
                for (key, child) in map {
                    let path = if path.is_empty() {
                        key.clone()
                    } else {
                        format!("{path}.{key}")
                    };
                    visit(child, &path, depth + 1, best);
                }
            }
            _ => {}
        }
    }
    let mut best = None;
    visit(value, "", 0, &mut best);
    best
}

/// Grid for one parsed document: a root array, the largest nested record
/// array, or the properties of an object. `None` for a primitive.
pub(super) fn from_value(format: &str, value: &Value) -> Option<Grid> {
    match value {
        Value::Array(items) => {
            let refs: Vec<&Value> = items.iter().collect();
            records(format.to_string(), &refs)
        }
        Value::Object(map) => match record_array(value) {
            Some((path, items)) => {
                let refs: Vec<&Value> = items.iter().collect();
                records(format!("{format} · {path}"), &refs)
            }
            None => Some(properties(format.to_string(), map)),
        },
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Sorting and filtering
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Query {
    /// Column and descending flag.
    pub sort: Option<(usize, bool)>,
    pub filter: String,
}

impl Query {
    pub fn identity(&self) -> bool {
        self.sort.is_none() && self.filter.trim().is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Contains,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

enum Filter {
    Any(String),
    Column {
        col: usize,
        op: Op,
        value: String,
        number: Option<f64>,
    },
}

const OPERATORS: &[(&str, Op)] = &[
    (">=", Op::GreaterEqual),
    ("<=", Op::LessEqual),
    ("!=", Op::NotEqual),
    (">", Op::Greater),
    ("<", Op::Less),
    ("=", Op::Equal),
    (":", Op::Contains),
];

fn parse_filter(grid: &Grid, text: &str) -> Option<Filter> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    for (index, _) in text.char_indices() {
        for &(symbol, op) in OPERATORS {
            if !text[index..].starts_with(symbol) {
                continue;
            }
            let name = text[..index].trim();
            if name.is_empty() {
                continue;
            }
            if let Some(col) = grid
                .headers
                .iter()
                .position(|h| h.trim().eq_ignore_ascii_case(name) || h.trim() == name)
            {
                let value = text[index + symbol.len()..].trim().to_lowercase();
                let number = parse_number(&value, grid.decimal_comma);
                return Some(Filter::Column {
                    col,
                    op,
                    value,
                    number,
                });
            }
            break;
        }
    }
    Some(Filter::Any(text.to_lowercase()))
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        let (h, n) = (haystack.as_bytes(), needle.as_bytes());
        return h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(needle)
}

fn matches(grid: &Grid, row: usize, filter: &Filter) -> bool {
    match filter {
        Filter::Any(needle) => (0..grid.cols()).any(|c| contains_ci(grid.cell(row, c), needle)),
        Filter::Column {
            col,
            op,
            value,
            number,
        } => {
            let cell = grid.cell(row, *col).trim();
            let parsed = parse_number(cell, grid.decimal_comma);
            match op {
                Op::Contains => contains_ci(cell, value),
                Op::Equal | Op::NotEqual => {
                    let equal = match (number, parsed) {
                        (Some(n), Some(v)) => v == *n,
                        _ => cell.to_lowercase() == *value,
                    };
                    equal == (*op == Op::Equal)
                }
                _ => {
                    let ordering = match (number, parsed) {
                        (Some(n), Some(v)) => v.partial_cmp(n),
                        _ if cell.is_empty() => None,
                        _ => Some(cell.to_lowercase().as_str().cmp(value.as_str())),
                    };
                    let Some(ordering) = ordering else {
                        return false;
                    };
                    match op {
                        Op::Less => ordering.is_lt(),
                        Op::LessEqual => ordering.is_le(),
                        Op::Greater => ordering.is_gt(),
                        _ => ordering.is_ge(),
                    }
                }
            }
        }
    }
}

/// Row indices to show, in order, for a filter and sort (worker only).
pub fn order(grid: &Grid, query: &Query) -> Vec<u32> {
    let filter = parse_filter(grid, &query.filter);
    let mut rows: Vec<u32> = (0..grid.rows())
        .filter(|&r| filter.as_ref().is_none_or(|f| matches(grid, r, f)))
        .map(|r| r as u32)
        .collect();
    if let Some((col, descending)) = query.sort
        && col < grid.cols()
    {
        if grid.columns[col].kind.numeric() {
            let keys: Vec<Option<f64>> = (0..grid.rows()).map(|r| grid.number(r, col)).collect();
            rows.sort_by(|&a, &b| match (keys[a as usize], keys[b as usize]) {
                (Some(x), Some(y)) => {
                    let o = x.total_cmp(&y);
                    if descending { o.reverse() } else { o }
                }
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            });
        } else {
            let keys: Vec<String> = (0..grid.rows())
                .map(|r| grid.cell(r, col).trim().to_lowercase())
                .collect();
            rows.sort_by(|&a, &b| {
                let (x, y) = (&keys[a as usize], &keys[b as usize]);
                match (x.is_empty(), y.is_empty()) {
                    (false, true) => std::cmp::Ordering::Less,
                    (true, false) => std::cmp::Ordering::Greater,
                    _ => {
                        let o = x.cmp(y);
                        if descending { o.reverse() } else { o }
                    }
                }
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv(text: &str) -> Grid {
        let delim = sniff(text, CSV_DELIMS);
        delimited(text, "CSV", delim, None).unwrap()
    }

    #[test]
    fn export_markdown_csv_and_json_escape_cells() {
        let grid =
            csv("name,score,note\n\"Việt, An\",10,\"a|b\"\nBình,9.5,\nChi,x,\"say \"\"hi\"\"\"\n");
        let rows = [1, 0];
        assert_eq!(
            grid.export(&rows, Export::Markdown),
            "| name | score | note |\n| --- | --- | --- |\n| Bình | 9.5 |  |\n| Việt, An | 10 | a\\|b |\n"
        );
        assert_eq!(
            grid.export(&[0, 2], Export::Csv),
            "name,score,note\n\"Việt, An\",10,a|b\nChi,x,\"say \"\"hi\"\"\"\n"
        );
        let json: serde_json::Value =
            serde_json::from_str(&grid.export(&[1], Export::Json)).unwrap();
        assert_eq!(
            json,
            serde_json::json!([{"name": "Bình", "score": 9.5, "note": null}])
        );
    }

    #[test]
    fn sniffs_semicolons_pipes_tabs_and_aligned_reports() {
        assert_eq!(
            sniff("a;b;c\n1;2,5;3\n4;5;6\n", CSV_DELIMS),
            Delim::Semicolon
        );
        assert_eq!(sniff("a,b\n\"x;y\",2\n", CSV_DELIMS), Delim::Comma);
        assert_eq!(sniff("a|b|c\n1|2|3\n", CSV_DELIMS), Delim::Pipe);
        assert_eq!(sniff("a\tb\n1\t2\n", TEXT_DELIMS), Delim::Tab);
        let report = "NAME        CITY        SCORE\nAn Nguyen   Ha Noi      10\nBinh Tran   Sai Gon     9\n";
        assert_eq!(sniff(report, TEXT_DELIMS), Delim::Aligned);
        let ps = "PID TTY TIME CMD\n1 pts/0 00:00 bash -l\n22 pts/0 00:01 vim a b\n";
        assert_eq!(sniff(ps, TEXT_DELIMS), Delim::Whitespace);
        let grid = delimited(ps, "Text", Delim::Whitespace, None).unwrap();
        assert_eq!(grid.headers, ["PID", "TTY", "TIME", "CMD"]);
        assert_eq!(grid.cell(1, 3), "vim a b");
        let grid = delimited(report, "Text", Delim::Aligned, None).unwrap();
        assert_eq!(grid.cell(0, 1), "Ha Noi");
    }

    #[test]
    fn header_detection_ragged_rows_and_forced_header() {
        let grid = csv("name,score\nViệt,10\nAn,\n");
        assert_eq!(grid.header_row, Some(true));
        assert_eq!(grid.rows(), 2);
        assert_eq!(grid.columns[1].kind, Kind::Integer);
        assert_eq!(grid.columns[1].empty, 1);
        let grid = csv("1,2,3\n4,5,6\n7,8\n");
        assert_eq!(grid.header_row, Some(false));
        assert_eq!(grid.headers, ["A", "B", "C"]);
        assert_eq!(grid.rows(), 3);
        assert_eq!(grid.ragged, 1);
        assert_eq!(grid.cell(2, 2), "");
        let forced = delimited("1,2\n3,4\n", "CSV", Delim::Comma, Some(true)).unwrap();
        assert_eq!(forced.headers, ["1", "2"]);
        assert_eq!(forced.rows(), 1);
        let wide = csv("a\n1,2,3\n");
        assert_eq!(wide.headers, ["a", "B", "C"]);
        assert_eq!(wide.ragged, 1);
        assert_eq!(letters(27), "AB");
    }

    #[test]
    fn column_statistics_cover_numbers_dates_and_top_values() {
        let grid = csv("n,d,t\n3,2026-01-02,x\n1.5,2025-12-31,x\n,2026-05-01,y\n");
        let n = &grid.columns[0];
        assert_eq!(n.kind, Kind::Number);
        assert_eq!((n.filled, n.empty), (2, 1));
        assert_eq!(n.min.as_deref(), Some("1.5"));
        assert_eq!(n.max.as_deref(), Some("3"));
        assert_eq!(n.mean, Some(2.25));
        assert_eq!(grid.columns[1].kind, Kind::Date);
        assert_eq!(grid.columns[1].min.as_deref(), Some("2025-12-31"));
        assert_eq!(grid.columns[2].top, [("x".to_string(), 2)]);
        assert_eq!(grid.columns[2].distinct, 2);
    }

    #[test]
    fn one_pass_statistics_match_parsing_every_cell_again() {
        let text = "id,amount,flag,mixed\n\
            -0, 9007199254740993 ,true,7\n\
            12,-2.5,false,x\n\
            ,1e3,TRUE,8\n\
            -40,+4,false,\n";
        let grid = csv(text);
        for col in 0..grid.headers.len() {
            let column = &grid.columns[col];
            let numbers: Vec<f64> = (0..grid.rows())
                .filter_map(|row| grid.number(row, col))
                .collect();
            if column.kind.numeric() {
                let sum: f64 = numbers.iter().sum();
                let min = numbers.iter().copied().fold(f64::INFINITY, f64::min);
                let max = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                assert_eq!(column.sum.to_bits(), sum.to_bits(), "column {col}");
                assert_eq!(column.mean, Some(sum / numbers.len() as f64));
                assert_eq!(column.min, Some(format_number(min, false)));
                assert_eq!(column.max, Some(format_number(max, false)));
            } else {
                assert_eq!(column.mean, None, "column {col}");
            }
        }
        assert_eq!(grid.columns[0].kind, Kind::Integer);
        assert_eq!(grid.columns[0].min.as_deref(), Some("-40"));
        assert_eq!(grid.columns[1].kind, Kind::Number);
        assert_eq!(grid.columns[2].kind, Kind::Boolean);
        assert_eq!(grid.columns[3].kind, Kind::Text);
        assert_eq!(grid.columns[3].distinct, 3);
        let comma = delimited("a;b\n9,5;-0\n1,25;3\n", "CSV", Delim::Semicolon, None).unwrap();
        assert_eq!(comma.columns[0].kind, Kind::Number);
        assert_eq!(comma.columns[0].min.as_deref(), Some("1,25"));
        assert_eq!(comma.columns[0].sum, 10.75);
        assert_eq!(comma.columns[1].kind, Kind::Integer);
        assert_eq!(comma.columns[1].sum, 3.0);
    }

    #[test]
    fn quote_free_text_splits_exactly_like_the_csv_reader() {
        fn reader(text: &str, byte: u8) -> Vec<Vec<String>> {
            let mut reader = csv::ReaderBuilder::new()
                .has_headers(false)
                .flexible(true)
                .delimiter(byte)
                .from_reader(text.as_bytes());
            reader
                .records()
                .map(|r| r.unwrap().iter().map(str::to_string).collect())
                .collect()
        }
        fn grid_rows(grid: &Grid) -> Vec<Vec<String>> {
            let mut rows = Vec::new();
            for row in 0..grid.rows() {
                rows.push(
                    (0..grid.fields(row))
                        .map(|col| grid.cell(row, col).to_string())
                        .collect(),
                );
            }
            rows
        }
        let pieces = [
            "a",
            "",
            " ",
            "1",
            "-2,5",
            "Hà Nội",
            "\u{feff}x",
            ",",
            ";",
            "\t",
            "|",
            "\n",
            "\r",
            "\r\n",
            "\n\n",
            "\r\r\n",
            "  \t ",
        ];
        let mut seed = 0x2545_f491_u64;
        for case in 0..400 {
            let mut text = String::new();
            for _ in 0..(case % 23) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                text.push_str(pieces[(seed % pieces.len() as u64) as usize]);
            }
            for delim in [Delim::Comma, Delim::Semicolon, Delim::Tab, Delim::Pipe] {
                let byte = delim.byte().unwrap();
                let grid = delimited(&text, "CSV", delim, Some(false)).unwrap();
                let mut expected = reader(&text, byte);
                // The grid pads ragged rows; compare only the stored fields.
                for row in &mut expected {
                    while row.len() > 1 && row.last().is_some_and(String::is_empty) {
                        row.pop();
                    }
                }
                let mut actual = grid_rows(&grid);
                for row in &mut actual {
                    while row.len() > 1 && row.last().is_some_and(String::is_empty) {
                        row.pop();
                    }
                }
                assert_eq!(actual, expected, "{text:?} split on {delim:?}");
                assert_eq!(grid.total_rows, expected.len(), "{text:?}");
            }
        }
    }

    #[test]
    fn sort_and_filter_keep_empties_last_and_understand_operators() {
        let grid = csv("name,score,city\nAn,10,Hà Nội\nBình,,Huế\nChi,2,hà nội\nDũng,30,Đà Nẵng\n");
        let q = |sort, filter: &str| Query {
            sort,
            filter: filter.into(),
        };
        assert_eq!(order(&grid, &q(Some((1, false)), "")), [2, 0, 3, 1]);
        assert_eq!(order(&grid, &q(Some((1, true)), "")), [3, 0, 2, 1]);
        assert_eq!(order(&grid, &q(Some((0, true)), "")), [3, 2, 1, 0]);
        assert_eq!(order(&grid, &q(None, "HÀ NỘI")), [0, 2]);
        assert_eq!(order(&grid, &q(None, "score>5")), [0, 3]);
        assert_eq!(order(&grid, &q(None, "score <= 10")), [0, 2]);
        assert_eq!(order(&grid, &q(None, "city=huế")), [1]);
        assert_eq!(order(&grid, &q(None, "city!=huế")), [0, 2, 3]);
        assert_eq!(order(&grid, &q(None, "name:ũ")), [3]);
        assert_eq!(order(&grid, &q(Some((1, true)), "city:nội")), [0, 2]);
        // An unknown column name is plain text search.
        assert!(order(&grid, &q(None, "price>1")).is_empty());
        assert!(q(None, "  ").identity());
    }

    #[test]
    fn json_records_flatten_nested_objects_and_find_record_arrays() {
        let value: Value = serde_json::from_str(
            r#"{"meta":{"v":1},"data":{"items":[{"id":1,"user":{"name":"An","geo":{"lat":1}},"tags":["a","b"]},{"id":2,"extra":true}]}}"#,
        )
        .unwrap();
        let grid = from_value("JSON", &value).unwrap();
        assert_eq!(grid.format, "JSON · data.items");
        assert_eq!(
            grid.headers,
            ["id", "user.name", "user.geo.lat", "tags", "extra"]
        );
        assert_eq!(grid.cell(0, 3), "a, b");
        assert_eq!(grid.cell(1, 4), "true");
        assert_eq!(grid.cell(1, 1), "");
        let flat: Value = serde_json::from_str(r#"{"a":1,"b":[1,2]}"#).unwrap();
        let grid = from_value("JSON", &flat).unwrap();
        assert_eq!(grid.headers, ["key", "value", "type"]);
        assert_eq!(grid.cell(1, 1), "1, 2");
        let mixed: Value = serde_json::from_str(r#"[1,{"x":2}]"#).unwrap();
        let grid = from_value("JSON", &mixed).unwrap();
        assert_eq!(grid.headers, ["value", "x"]);
        assert!(from_value("JSON", &Value::from(3)).is_none());
    }

    #[test]
    fn storage_is_bounded_and_counts_every_record() {
        let mut text = String::from("n\n");
        for i in 0..(MAX_GRID_ROWS + 50) {
            text.push_str(&format!("{i}\n"));
        }
        let grid = csv(&text);
        assert_eq!(grid.rows(), MAX_GRID_ROWS);
        assert_eq!(grid.total_rows, MAX_GRID_ROWS + 50);
        assert!(grid.truncated());
        assert_eq!(
            grid.cell(MAX_GRID_ROWS - 1, 0),
            (MAX_GRID_ROWS - 1).to_string()
        );
    }
}
