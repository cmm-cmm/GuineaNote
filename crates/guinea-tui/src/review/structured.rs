//! Rich structured data review for JSON/JSONL, CSV/TSV and XML.
//!
//! Provides summary statistics, colorized formatted views, visual data trees,
//! smart auto-sized tables with column type inference, untruncated record
//! cards, and navigable outlines (`Alt+M` / `Tab`), while keeping source
//! documents strictly read-only and validating every record/element.
use super::{DataView, OutlineEntry, Writer, cell, code};
use crate::{i18n::Locale, render::safe, theme::Theme, workspace_render::clipped};
use guinea_syntax::Language;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use serde_json::Value;
use std::{borrow::Cow, collections::BTreeSet};

const MAX_OUTLINE: usize = 2000;
const MAX_TREE_DEPTH: usize = 48;
const MAX_TABLE_SAMPLE: usize = 256;
const MAX_JSON_TABLE_ROWS: usize = 10_000;
const MAX_JSON_TABLE_COLUMNS: usize = 128;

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
// JSON & JSONL / NDJSON
// ---------------------------------------------------------------------------

struct JsonMetrics {
    nodes: usize,
    max_depth: usize,
}

fn measure_json(value: &serde_json::Value, depth: usize, metrics: &mut JsonMetrics) {
    if metrics.nodes >= 200_000 {
        return;
    }
    metrics.nodes += 1;
    metrics.max_depth = metrics.max_depth.max(depth);
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                measure_json(item, depth + 1, metrics);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                measure_json(v, depth + 1, metrics);
            }
        }
        _ => {}
    }
}

fn json_type_name(value: &serde_json::Value, locale: Locale) -> String {
    match value {
        serde_json::Value::Null => "null".into(),
        serde_json::Value::Bool(_) => label(locale, "Boolean", "Logic").into(),
        serde_json::Value::Number(_) => label(locale, "Number", "Số").into(),
        serde_json::Value::String(_) => label(locale, "String", "Chuỗi").into(),
        serde_json::Value::Array(items) => format!(
            "{} ({} {})",
            label(locale, "Array", "Mảng"),
            items.len(),
            label(locale, "items", "phần tử")
        ),
        serde_json::Value::Object(map) => format!(
            "{} ({} {})",
            label(locale, "Object", "Đối tượng"),
            map.len(),
            label(locale, "keys", "khóa")
        ),
    }
}

fn json_value_summary(value: &serde_json::Value) -> (String, bool) {
    match value {
        serde_json::Value::Null => ("null".into(), true),
        serde_json::Value::Bool(b) => (b.to_string(), true),
        serde_json::Value::Number(n) => (n.to_string(), true),
        serde_json::Value::String(s) => (format!("\"{}\"", clipped(&safe(s), 64)), true),
        serde_json::Value::Array(a) => (format!("[{}]", a.len()), false),
        serde_json::Value::Object(m) => (format!("{{{}}}", m.len()), false),
    }
}

fn json_cell_text(value: Option<&Value>) -> Cow<'_, str> {
    match value {
        None | Some(serde_json::Value::Null) => "·".into(),
        Some(Value::Bool(true)) => "true".into(),
        Some(Value::Bool(false)) => "false".into(),
        Some(Value::Number(n)) => n.to_string().into(),
        Some(Value::String(s)) => s.as_str().into(),
        Some(Value::Array(a)) => format!("[{}]", a.len()).into(),
        Some(Value::Object(m)) => format!("{{{}}}", m.len()).into(),
    }
}

fn render_json_table(writer: &mut Writer, value: &Value, theme: Theme, column: usize) -> bool {
    let items = match value {
        Value::Array(items) => items,
        Value::Object(map) => {
            // Prefer the first array of objects. Other objects get key/type/value rows.
            if let Some(items) = map
                .values()
                .filter_map(Value::as_array)
                .find(|items| !items.is_empty() && items.iter().all(Value::is_object))
            {
                items
            } else {
                let entries: Vec<_> = map.iter().take(MAX_JSON_TABLE_ROWS).collect();
                render_boxed_table(
                    writer,
                    "JSON",
                    &["key", "type", "value"],
                    entries.len(),
                    |row, col| {
                        let (key, value) = entries[row];
                        match col {
                            0 => key.as_str().into(),
                            1 => match value {
                                Value::Null => "null",
                                Value::Bool(_) => "bool",
                                Value::Number(_) => "number",
                                Value::String(_) => "string",
                                Value::Array(_) => "array",
                                Value::Object(_) => "object",
                            }
                            .into(),
                            _ => json_cell_text(Some(value)),
                        }
                    },
                    theme,
                    column,
                );
                return true;
            }
        }
        _ => return false,
    };
    if !items.iter().all(Value::is_object) {
        return false;
    }
    render_json_records_table(
        writer,
        "JSON",
        items.len(),
        |row| &items[row],
        theme,
        column,
    )
}

fn render_json_records_table<'a>(
    writer: &mut Writer,
    format_name: &str,
    row_count: usize,
    record: impl Fn(usize) -> &'a Value,
    theme: Theme,
    column: usize,
) -> bool {
    let row_count = row_count.min(MAX_JSON_TABLE_ROWS);
    let mut columns = Vec::new();
    let mut seen = BTreeSet::new();
    'sample: for row in 0..row_count.min(MAX_TABLE_SAMPLE) {
        if let Some(map) = record(row).as_object() {
            for key in map.keys().map(String::as_str) {
                if seen.insert(key) {
                    columns.push(key);
                    if columns.len() == MAX_JSON_TABLE_COLUMNS {
                        break 'sample;
                    }
                }
            }
        }
    }
    if columns.is_empty() {
        return false;
    }
    render_boxed_table(
        writer,
        format_name,
        &columns,
        row_count,
        |row, col| json_cell_text(record(row).get(columns[col])),
        theme,
        column,
    );
    true
}

fn push_json_tree(
    writer: &mut Writer,
    value: &serde_json::Value,
    key_name: Option<&str>,
    prefix: &str,
    is_last: bool,
    depth: usize,
    theme: Theme,
) {
    if writer.full() {
        return;
    }
    let branch = if depth == 0 {
        ""
    } else if is_last {
        "└─ "
    } else {
        "├─ "
    };
    let mut spans: Vec<Span<'static>> = Vec::new();
    if !prefix.is_empty() {
        spans.push(Span::styled(prefix.to_string(), fg(theme.line)));
    }
    if !branch.is_empty() {
        spans.push(Span::styled(branch.to_string(), fg(theme.line)));
    }
    if let Some(k) = key_name {
        if depth == 1 && writer.outline.len() < MAX_OUTLINE {
            writer.outline.push(OutlineEntry {
                level: 1,
                title: clipped(&safe(k), 120),
                row: writer.lines.len(),
                column: None,
            });
        }
        spans.push(Span::styled(clipped(&safe(k), 48), bold(theme.accent)));
        spans.push(Span::styled(": ", fg(theme.muted)));
    }

    let (summary, leaf) = json_value_summary(value);
    let val_style = match value {
        serde_json::Value::Null => fg(theme.muted),
        serde_json::Value::Bool(_) => fg(theme.keyword),
        serde_json::Value::Number(_) => fg(theme.warm),
        serde_json::Value::String(_) => fg(theme.text),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => fg(theme.secondary),
    };
    spans.push(Span::styled(summary, val_style));
    writer.row(clip_line(Line::from(spans), writer.width));

    if leaf {
        return;
    }
    if depth >= MAX_TREE_DEPTH {
        writer.row(clip_line(
            Line::styled(format!("{prefix}   … (max depth)"), fg(theme.muted)),
            writer.width,
        ));
        return;
    }
    let child_prefix = if depth == 0 {
        String::new()
    } else if is_last {
        format!("{prefix}   ")
    } else {
        format!("{prefix}│  ")
    };
    match value {
        serde_json::Value::Object(map) => {
            let total = map.len();
            for (idx, (k, v)) in map.iter().enumerate() {
                if writer.full() {
                    break;
                }
                push_json_tree(
                    writer,
                    v,
                    Some(k),
                    &child_prefix,
                    idx + 1 == total,
                    depth + 1,
                    theme,
                );
            }
        }
        serde_json::Value::Array(items) => {
            let total = items.len();
            for (idx, item) in items.iter().enumerate() {
                if writer.full() {
                    break;
                }
                let tag = format!("[{idx}]");
                push_json_tree(
                    writer,
                    item,
                    Some(&tag),
                    &child_prefix,
                    idx + 1 == total,
                    depth + 1,
                    theme,
                );
            }
        }
        _ => {}
    }
}

pub(super) fn json(
    writer: &mut Writer,
    text: &str,
    jsonl: bool,
    theme: Theme,
    column: usize,
    view: DataView,
) -> Result<(), String> {
    let locale = writer.locale;
    let title = bold(theme.accent);

    if jsonl {
        let mut records = Vec::new();
        for (index, line) in text
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
        {
            let value: serde_json::Value = guinea_service::analysis::parse_json(line)
                .map_err(|e| format!("JSON record {}: {e}", index + 1))?;
            records.push((index + 1, value));
        }
        let header = if locale == Locale::Vi {
            format!(
                "JSONL · {} bản ghi · {}",
                records.len(),
                view_label_json(view, locale)
            )
        } else {
            format!(
                "JSONL · {} records · {}",
                records.len(),
                view_label_json(view, locale)
            )
        };
        writer.row(Line::styled(clipped(&header, writer.width), title));
        writer.blank();

        if view == DataView::Table
            && records
                .iter()
                .take(MAX_JSON_TABLE_ROWS)
                .all(|(_, value)| value.is_object())
            && render_json_records_table(
                writer,
                "JSONL",
                records.len(),
                |row| &records[row].1,
                theme,
                column,
            )
        {
            return Ok(());
        }

        for (record_no, value) in &records {
            if writer.full() {
                break;
            }
            if writer.outline.len() < MAX_OUTLINE {
                writer.outline.push(OutlineEntry {
                    level: 1,
                    title: format!("{} {record_no}", label(locale, "Record", "Bản ghi")),
                    row: writer.lines.len(),
                    column: None,
                });
            }
            writer.push(
                &format!("{} {record_no}\n", label(locale, "Record", "Bản ghi")),
                title,
            );
            if view == DataView::Tree {
                push_json_tree(writer, value, None, "", true, 0, theme);
                writer.blank();
            } else {
                let pretty = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
                code(writer, &pretty, Language::Json, theme);
                writer.blank();
            }
        }
        return Ok(());
    }

    let value: serde_json::Value =
        guinea_service::analysis::parse_json(text).map_err(|e| format!("JSON: {e}"))?;
    let mut metrics = JsonMetrics {
        nodes: 0,
        max_depth: 0,
    };
    measure_json(&value, 0, &mut metrics);

    let mode_tag = view_label_json(view, locale);
    let summary = format!(
        "{} · {} {} · {} {}",
        json_type_name(&value, locale),
        metrics.nodes,
        label(locale, "nodes", "nút"),
        label(locale, "depth", "độ sâu"),
        metrics.max_depth
    );

    if view == DataView::Tree {
        writer.row(Line::styled(
            clipped(&format!("JSON · {mode_tag}"), writer.width),
            title,
        ));
        writer.row(Line::styled(
            clipped(&summary, writer.width),
            fg(theme.secondary),
        ));
        writer.blank();
        push_json_tree(writer, &value, None, "", true, 0, theme);
        return Ok(());
    }

    if view == DataView::Table {
        writer.row(Line::styled(
            clipped(&format!("JSON · {mode_tag}"), writer.width),
            title,
        ));
        writer.row(Line::styled(
            clipped(&summary, writer.width),
            fg(theme.secondary),
        ));
        writer.blank();
        if render_json_table(writer, &value, theme, column) {
            return Ok(());
        }
        writer.row(Line::styled(
            label(
                locale,
                "Root value is a primitive; switch view (v) for tree or formatted view.",
                "Giá trị gốc là kiểu đơn; nhấn v để chuyển sang cây hoặc dạng định dạng.",
            ),
            fg(theme.warm),
        ));
        writer.blank();
    }

    // Primary: Formatted view (preserves exact serde_json pretty output & keys)
    writer.push(&locale.tr("JSON · formatted view\n"), title);
    writer.row(Line::styled(
        clipped(&summary, writer.width),
        fg(theme.secondary),
    ));
    writer.blank();

    let pretty = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    let start_row = writer.lines.len();
    // Collect top-level outline entries matching rendered lines
    match &value {
        serde_json::Value::Object(map) => {
            let mut cursor = start_row;
            let lines_vec: Vec<&str> = pretty.lines().collect();
            for key in map.keys() {
                if writer.outline.len() >= MAX_OUTLINE {
                    break;
                }
                let encoded = serde_json::to_string(key).unwrap_or_else(|_| format!("\"{key}\""));
                let needle = format!("  {encoded}:");
                if let Some(off) = lines_vec
                    .iter()
                    .skip(cursor.saturating_sub(start_row))
                    .position(|l| l.starts_with(&needle))
                {
                    let row = cursor + off;
                    writer.outline.push(OutlineEntry {
                        level: 1,
                        title: clipped(&safe(key), 120),
                        row,
                        column: None,
                    });
                    cursor = row + 1;
                }
            }
        }
        serde_json::Value::Array(items) => {
            let mut item_idx = 0usize;
            for (line_idx, raw) in pretty.lines().enumerate() {
                if writer.outline.len() >= MAX_OUTLINE || item_idx >= items.len() {
                    break;
                }
                if raw.starts_with("  ")
                    && !raw.starts_with("   ")
                    && !raw.starts_with("  }")
                    && !raw.starts_with("  ]")
                {
                    let preview = items
                        .get(item_idx)
                        .and_then(|v| v.as_object())
                        .and_then(|m| {
                            m.get("name")
                                .or_else(|| m.get("title"))
                                .or_else(|| m.get("id"))
                        })
                        .map(|v| format!("[{item_idx}] {}", json_cell_text(Some(v))))
                        .unwrap_or_else(|| format!("[{item_idx}]"));
                    writer.outline.push(OutlineEntry {
                        level: 1,
                        title: clipped(&safe(&preview), 120),
                        row: start_row + line_idx,
                        column: None,
                    });
                    item_idx += 1;
                }
            }
        }
        _ => {}
    }

    code(writer, &pretty, Language::Json, theme);
    Ok(())
}

fn view_label_json(view: DataView, locale: Locale) -> &'static str {
    match view {
        DataView::Primary => label(locale, "formatted view", "bản xem có định dạng"),
        DataView::Tree => label(locale, "tree view", "bản xem dạng cây"),
        DataView::Table => label(locale, "table view", "bản xem dạng bảng"),
    }
}

// ---------------------------------------------------------------------------
// CSV & TSV
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColumnKind {
    Empty,
    Integer,
    Number,
    Boolean,
    Date,
    Text,
}

impl ColumnKind {
    fn tag(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Integer => "int",
            Self::Number => "num",
            Self::Boolean => "bool",
            Self::Date => "date",
            Self::Text => "text",
        }
    }

    fn numeric(self) -> bool {
        matches!(self, Self::Integer | Self::Number)
    }
}

fn classify_cell(raw: &str) -> ColumnKind {
    let s = raw.trim();
    if s.is_empty() {
        return ColumnKind::Empty;
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        return ColumnKind::Boolean;
    }
    if s.parse::<i64>().is_ok() {
        return ColumnKind::Integer;
    }
    if s.parse::<f64>().is_ok_and(f64::is_finite) {
        return ColumnKind::Number;
    }
    if looks_like_date(s) {
        return ColumnKind::Date;
    }
    ColumnKind::Text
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

fn merge_kind(a: ColumnKind, b: ColumnKind) -> ColumnKind {
    if a == ColumnKind::Empty {
        return b;
    }
    if b == ColumnKind::Empty || a == b {
        return a;
    }
    match (a, b) {
        (ColumnKind::Integer, ColumnKind::Number) | (ColumnKind::Number, ColumnKind::Integer) => {
            ColumnKind::Number
        }
        _ => ColumnKind::Text,
    }
}

fn infer_columns<'a>(
    count: usize,
    row_count: usize,
    cell_at: impl Fn(usize, usize) -> Cow<'a, str>,
) -> Vec<ColumnKind> {
    (0..count)
        .map(|col| {
            (0..row_count.min(MAX_TABLE_SAMPLE)).fold(ColumnKind::Empty, |kind, row| {
                merge_kind(kind, classify_cell(&cell_at(row, col)))
            })
        })
        .collect()
}

fn cell_aligned(text: &str, width: usize, right: bool) -> String {
    let trimmed = text.trim();
    if right {
        let content = cell(trimmed, width);
        let core = content.trim_end();
        let used = Line::from(core).width();
        format!("{}{core}", " ".repeat(width.saturating_sub(used)))
    } else {
        cell(text, width)
    }
}

fn render_boxed_table<'a>(
    writer: &mut Writer,
    format_name: &str,
    headers: &[impl AsRef<str>],
    row_count: usize,
    cell_at: impl Fn(usize, usize) -> Cow<'a, str>,
    theme: Theme,
    column: usize,
) {
    let locale = writer.locale;
    let count = headers.len();
    if count == 0 {
        return;
    }
    let stats = infer_columns(count, row_count, &cell_at);
    // Populate column outline so Alt+M / Tab jumps horizontally to any column!
    for (idx, name) in headers.iter().enumerate().take(MAX_OUTLINE) {
        let kind = stats[idx].tag();
        writer.outline.push(OutlineEntry {
            level: 1,
            title: clipped(
                &format!("{}. {} ({kind})", idx + 1, safe(name.as_ref())),
                120,
            ),
            row: 0,
            column: Some(idx),
        });
    }

    let col_start = column.min(count.saturating_sub(1));
    let style = bold(theme.accent);
    let idx_w = row_count.max(1).to_string().len().max(3);
    // Compute optimal widths for visible columns starting at `col_start`
    let avail = writer.width.saturating_sub(idx_w + 5);
    let mut widths: Vec<usize> = Vec::new();
    let mut used = 0usize;
    for (col_idx, header) in headers.iter().enumerate().skip(col_start) {
        if widths.len() >= 12 {
            break;
        }
        let mut w = Line::from(safe(header.as_ref()).as_str())
            .width()
            .clamp(3, 36);
        for row in 0..row_count.min(MAX_TABLE_SAMPLE) {
            let vw = Line::from(safe(&cell_at(row, col_idx)).as_str()).width();
            w = w.max(vw.min(36));
        }
        let needed = w + 3; // " │ "
        if !widths.is_empty() && used + needed > avail {
            break;
        }
        let capped = if widths.is_empty() {
            w.min(avail.saturating_sub(3).max(3)).min(48)
        } else {
            w.min(48)
        };
        widths.push(capped);
        used += capped + 3;
    }
    let columns = widths.len().max(1);
    if widths.is_empty() {
        widths.push(3);
    }

    if columns < count || col_start > 0 {
        writer.row(Line::styled(
            clipped(
                &if locale == Locale::Vi {
                    format!(
                        "{format_name} · Cột {}–{}/{count} · ←→ duyệt cột · v thẻ · Alt+M danh sách cột",
                        col_start + 1,
                        col_start + columns
                    )
                } else {
                    format!(
                        "{format_name} · Columns {}–{}/{count} · ←→ browse · v cards · Alt+M columns",
                        col_start + 1,
                        col_start + columns
                    )
                },
                writer.width,
            ),
            fg(theme.warm),
        ));
    }

    let make_rule = |left: &str, mid: &str, right: &str| -> String {
        let mut s = format!("{left}{}", "─".repeat(idx_w + 2));
        for &w in &widths {
            s.push_str(mid);
            s.push_str(&"─".repeat(w + 2));
        }
        s.push_str(right);
        s
    };

    writer.row(clip_line(
        Line::styled(make_rule("╭", "┬", "╮"), fg(theme.line)),
        writer.width,
    ));

    // Header row
    let mut hspans = vec![
        Span::styled("│ ", fg(theme.line)),
        Span::styled(format!("{:>idx_w$}", "#"), style),
        Span::styled(" │", fg(theme.line)),
    ];
    for (off, &w) in widths.iter().enumerate() {
        let col_idx = col_start + off;
        let text = cell(headers[col_idx].as_ref(), w);
        hspans.push(Span::raw(" "));
        hspans.push(Span::styled(text, style));
        hspans.push(Span::styled(" │", fg(theme.line)));
    }
    writer.row(clip_line(
        Line::from(hspans).style(Style::default().bg(theme.raised)),
        writer.width,
    ));

    // Type sub-header row (subtle hints: int / num / bool / date / text)
    let mut tspans = vec![
        Span::styled("│ ", fg(theme.line)),
        Span::styled(" ".repeat(idx_w), fg(theme.faint)),
        Span::styled(" │", fg(theme.line)),
    ];
    for (off, &w) in widths.iter().enumerate() {
        let col_idx = col_start + off;
        let tag = stats[col_idx].tag();
        tspans.push(Span::raw(" "));
        tspans.push(Span::styled(cell(tag, w), fg(theme.faint)));
        tspans.push(Span::styled(" │", fg(theme.line)));
    }
    writer.row(clip_line(
        Line::from(tspans).style(Style::default().bg(theme.raised)),
        writer.width,
    ));

    writer.row(clip_line(
        Line::styled(make_rule("├", "┼", "┤"), fg(theme.line)),
        writer.width,
    ));

    // Data rows
    for row_idx in 0..row_count {
        if writer.full() {
            break;
        }
        let bg = if row_idx % 2 == 0 {
            theme.panel
        } else {
            theme.raised
        };
        let mut rspans = vec![
            Span::styled("│ ", fg(theme.line)),
            Span::styled(format!("{:>idx_w$}", row_idx + 1), fg(theme.muted)),
            Span::styled(" │", fg(theme.line)),
        ];
        for (off, &w) in widths.iter().enumerate() {
            let col_idx = col_start + off;
            let raw = cell_at(row_idx, col_idx);
            let kind = stats[col_idx];
            let (display, color) = if raw.trim().is_empty() {
                (cell("·", w), theme.faint)
            } else {
                let cell_kind = classify_cell(&raw);
                let color = match cell_kind {
                    ColumnKind::Integer | ColumnKind::Number => theme.warm,
                    ColumnKind::Boolean => theme.keyword,
                    ColumnKind::Date => theme.secondary,
                    _ => theme.text,
                };
                (cell_aligned(&raw, w, kind.numeric()), color)
            };
            rspans.push(Span::raw(" "));
            rspans.push(Span::styled(display, fg(color)));
            rspans.push(Span::styled(" │", fg(theme.line)));
        }
        writer.row(clip_line(
            Line::from(rspans).style(Style::default().bg(bg)),
            writer.width,
        ));
    }

    writer.row(clip_line(
        Line::styled(make_rule("╰", "┴", "╯"), fg(theme.line)),
        writer.width,
    ));
}

pub(super) fn table(
    writer: &mut Writer,
    text: &str,
    tsv: bool,
    theme: Theme,
    column: usize,
    view: DataView,
) -> Result<(), String> {
    let locale = writer.locale;
    let format_name = if tsv { "TSV" } else { "CSV" };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(if tsv { b'\t' } else { b',' })
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|e| format!("Table: {e}"))?
        .iter()
        .map(String::from)
        .collect();
    let count = headers.len();

    // Validate ALL records; keep up to MAX_ROWS for display.
    let mut display_rows: Vec<Vec<String>> = Vec::new();
    let mut total_rows = 0usize;
    for record in reader.records() {
        let record = record.map_err(|e| format!("Table: {e}"))?;
        total_rows += 1;
        if display_rows.len() < super::MAX_ROWS {
            display_rows.push(record.iter().map(String::from).collect());
        }
    }

    let style = bold(theme.accent);
    writer.row(Line::styled(
        clipped(
            &if locale == Locale::Vi {
                format!("{total_rows} dòng dữ liệu · {count} cột")
            } else {
                format!("{total_rows} data rows · {count} columns")
            },
            writer.width,
        ),
        style,
    ));
    writer.row(Line::styled(
        clipped(
            &format!(
                "{format_name} · {} · {count} {}",
                label(
                    locale,
                    "first record is the header",
                    "bản ghi đầu là tiêu đề"
                ),
                label(locale, "columns", "cột")
            ),
            writer.width,
        ),
        fg(theme.secondary),
    ));

    let cell_at = |row: usize, col: usize| {
        Cow::Borrowed(display_rows[row].get(col).map_or("", String::as_str))
    };
    if view == DataView::Tree {
        // Record Cards mode: full untruncated multiline fields per row!
        let stats = infer_columns(count, display_rows.len(), cell_at);
        let key_w = headers
            .iter()
            .map(|h| Line::from(safe(h).as_str()).width())
            .max()
            .unwrap_or(6)
            .clamp(4, 24);
        writer.blank();
        for (idx, row) in display_rows.iter().enumerate() {
            if writer.full() {
                break;
            }
            if writer.outline.len() < MAX_OUTLINE {
                let first = row.first().map(String::as_str).unwrap_or("");
                writer.outline.push(OutlineEntry {
                    level: 1,
                    title: clipped(
                        &format!("#{} {}", idx + 1, safe(first.lines().next().unwrap_or(""))),
                        120,
                    ),
                    row: writer.lines.len(),
                    column: None,
                });
            }
            let card_title = format!("╭─ {} #{} ─", label(locale, "Record", "Bản ghi"), idx + 1);
            writer.row(Line::styled(
                clipped(&card_title, writer.width),
                bold(theme.accent),
            ));
            for (c, col_name) in headers.iter().enumerate() {
                if writer.full() {
                    break;
                }
                let raw = row.get(c).map(String::as_str).unwrap_or("");
                let tag = stats[c].tag();
                let key_label = format!("{:>key_w$}", clipped(&safe(col_name), key_w));
                let mut first_line = true;
                for val_line in if raw.is_empty() {
                    vec!["·"]
                } else {
                    raw.lines().collect()
                } {
                    if writer.full() {
                        break;
                    }
                    let prefix_key = if first_line {
                        format!("│ {key_label} ({tag}): ")
                    } else {
                        format!("│ {}        ", " ".repeat(key_w))
                    };
                    first_line = false;
                    let val_budget = writer
                        .width
                        .saturating_sub(Line::from(prefix_key.as_str()).width())
                        .max(8);
                    writer.row(clip_line(
                        Line::from(vec![
                            Span::styled(prefix_key, fg(theme.secondary)),
                            Span::styled(
                                clipped(&safe(val_line), val_budget),
                                fg(if raw.is_empty() {
                                    theme.faint
                                } else {
                                    theme.text
                                }),
                            ),
                        ]),
                        writer.width,
                    ));
                }
            }
            writer.row(Line::styled(
                format!("╰{}", "─".repeat(writer.width.saturating_sub(1).min(48))),
                fg(theme.line),
            ));
            writer.blank();
        }
        return Ok(());
    }

    render_boxed_table(
        writer,
        format_name,
        &headers,
        display_rows.len(),
        cell_at,
        theme,
        column,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// XML
// ---------------------------------------------------------------------------

enum XmlItem {
    Decl(String),
    DocType,
    Start {
        depth: usize,
        name: String,
        attrs: Vec<(String, String)>,
        empty: bool,
    },
    End {
        depth: usize,
        name: String,
    },
    Text {
        depth: usize,
        value: String,
    },
    CData {
        depth: usize,
        value: String,
    },
    Comment {
        depth: usize,
        value: String,
    },
    GeneralRef {
        depth: usize,
        value: String,
    },
}

pub(super) fn xml(
    writer: &mut Writer,
    text: &str,
    theme: Theme,
    view: DataView,
) -> Result<(), String> {
    use quick_xml::events::Event as Xml;
    let locale = writer.locale;
    let mut reader = quick_xml::Reader::from_str(text);
    reader.config_mut().check_end_names = true;

    let mut depth: usize = 0;
    let mut roots = 0usize;
    let mut elements = 0usize;
    let mut attr_count = 0usize;
    let mut max_depth = 0usize;
    let mut root_name = String::new();
    let mut namespaces: BTreeSet<String> = BTreeSet::new();
    let mut items: Vec<XmlItem> = Vec::new();
    const MAX_ITEMS: usize = 120_000;

    loop {
        let event = reader
            .read_event()
            .map_err(|e| format!("XML at byte {}: {e}", reader.error_position()))?;
        match event {
            Xml::Eof => break,
            Xml::Decl(e) => {
                if items.len() < MAX_ITEMS {
                    items.push(XmlItem::Decl(e.as_ref().to_string()));
                }
            }
            Xml::Start(ref e) | Xml::Empty(ref e) => {
                let is_empty = matches!(event, Xml::Empty(_));
                if depth == 0 {
                    roots += 1;
                    root_name = e.name().as_ref().to_string();
                }
                elements += 1;
                max_depth = max_depth.max(depth + 1);
                let mut attrs = Vec::new();
                for attribute in e.attributes() {
                    let attr = attribute.map_err(|err| format!("XML attribute: {err}"))?;
                    attr_count += 1;
                    let k = attr.key.as_ref().to_string();
                    let v = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map(|s| s.into_owned())
                        .unwrap_or_else(|_| attr.value.to_string());
                    if k == "xmlns" || k.starts_with("xmlns:") {
                        namespaces.insert(k.clone());
                    }
                    attrs.push((k, v));
                }
                if items.len() < MAX_ITEMS {
                    let name = e.name().as_ref().to_string();
                    items.push(XmlItem::Start {
                        depth,
                        name,
                        attrs,
                        empty: is_empty,
                    });
                }
                if !is_empty {
                    depth += 1;
                }
            }
            Xml::End(e) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or("XML: unexpected closing element")?;
                if items.len() < MAX_ITEMS {
                    let name = e.name().as_ref().to_string();
                    items.push(XmlItem::End { depth, name });
                }
            }
            Xml::Text(e) => {
                if depth == 0 && !e.as_ref().trim_matches([' ', '\t', '\n', '\r']).is_empty() {
                    return Err("XML: text outside the root element".into());
                }
                let trimmed = e.as_ref().trim();
                if !trimmed.is_empty() && items.len() < MAX_ITEMS {
                    items.push(XmlItem::Text {
                        depth,
                        value: trimmed.to_string(),
                    });
                }
            }
            Xml::CData(e) => {
                if depth == 0 {
                    return Err("XML: CDATA outside the root element".into());
                }
                if items.len() < MAX_ITEMS {
                    items.push(XmlItem::CData {
                        depth,
                        value: e.as_ref().to_string(),
                    });
                }
            }
            Xml::Comment(e) => {
                if items.len() < MAX_ITEMS {
                    items.push(XmlItem::Comment {
                        depth,
                        value: e.as_ref().to_string(),
                    });
                }
            }
            Xml::DocType(_) => {
                if items.len() < MAX_ITEMS {
                    items.push(XmlItem::DocType);
                }
            }
            Xml::GeneralRef(e) => {
                if depth == 0 {
                    return Err("XML: entity reference outside the root element".into());
                }
                if items.len() < MAX_ITEMS {
                    items.push(XmlItem::GeneralRef {
                        depth,
                        value: e.as_ref().to_string(),
                    });
                }
            }
            _ => {}
        }
    }
    if depth != 0 || roots != 1 {
        return Err("XML: expected one complete root element".into());
    }

    let title = bold(theme.accent);
    writer.push(&locale.tr("XML · structure view\n"), title);
    let ns_part = if namespaces.is_empty() {
        String::new()
    } else {
        format!(" · {} ns", namespaces.len())
    };
    let summary = if locale == Locale::Vi {
        format!(
            "<{root_name}> · {elements} phần tử · {attr_count} thuộc tính · độ sâu {max_depth}{ns_part}"
        )
    } else {
        format!(
            "<{root_name}> · {elements} elements · {attr_count} attributes · depth {max_depth}{ns_part}"
        )
    };
    writer.row(Line::styled(
        clipped(&summary, writer.width),
        fg(theme.secondary),
    ));
    writer.blank();

    if view == DataView::Tree {
        render_xml_tree(writer, &items, theme);
        return Ok(());
    }

    // Primary: Colorized XML Structure View
    for item in &items {
        if writer.full() {
            break;
        }
        match item {
            XmlItem::Decl(raw) => {
                writer.push(&format!("<?{raw}?>"), fg(theme.muted));
                writer.newline();
            }
            XmlItem::DocType => {
                writer.push(
                    &locale.tr("[DOCTYPE retained in source; external entities are not loaded]"),
                    fg(theme.warm),
                );
                writer.newline();
            }
            XmlItem::Start {
                depth,
                name,
                attrs,
                empty,
            } => {
                if *depth <= 2 && writer.outline.len() < MAX_OUTLINE {
                    let hint = attrs
                        .iter()
                        .find(|(k, _)| matches!(k.as_str(), "id" | "name" | "key"))
                        .map(|(k, v)| format!("{name} {k}=\"{}\"", clipped(&safe(v), 24)))
                        .unwrap_or_else(|| name.clone());
                    writer.outline.push(OutlineEntry {
                        level: depth + 1,
                        title: clipped(&safe(&hint), 120),
                        row: writer.lines.len(),
                        column: None,
                    });
                }
                let indent = "  ".repeat((*depth).min(40));
                writer.push(&indent, fg(theme.line));
                writer.push("<", fg(theme.line));
                writer.push(name, bold(theme.secondary));
                for (k, v) in attrs {
                    writer.push(" ", fg(theme.text));
                    writer.push(k, fg(theme.accent));
                    writer.push("=", fg(theme.line));
                    writer.push(&format!("\"{v}\""), fg(theme.warm));
                }
                writer.push(if *empty { "/>" } else { ">" }, fg(theme.line));
                writer.newline();
            }
            XmlItem::End { depth, name } => {
                let indent = "  ".repeat((*depth).min(40));
                writer.push(&indent, fg(theme.line));
                writer.push("</", fg(theme.line));
                writer.push(name, fg(theme.secondary));
                writer.push(">", fg(theme.line));
                writer.newline();
            }
            XmlItem::Text { depth, value } => {
                let indent = "  ".repeat((*depth).min(40));
                writer.push(&indent, fg(theme.line));
                writer.push(value, fg(theme.text));
                writer.newline();
            }
            XmlItem::CData { depth, value } => {
                let indent = "  ".repeat((*depth).min(40));
                writer.push(&indent, fg(theme.line));
                writer.push("<![CDATA[", fg(theme.warm));
                writer.push(value, fg(theme.text));
                writer.push("]]>", fg(theme.warm));
                writer.newline();
            }
            XmlItem::Comment { depth, value } => {
                let indent = "  ".repeat((*depth).min(40));
                writer.push(&format!("{indent}<!--{value}-->"), fg(theme.muted));
                writer.newline();
            }
            XmlItem::GeneralRef { depth, value } => {
                let indent = "  ".repeat((*depth).min(40));
                writer.push(&format!("{indent}&{value};"), fg(theme.keyword));
                writer.newline();
            }
        }
    }
    Ok(())
}

fn render_xml_tree(writer: &mut Writer, items: &[XmlItem], theme: Theme) {
    let mut i = 0;
    while i < items.len() {
        if writer.full() {
            break;
        }
        match &items[i] {
            XmlItem::Start {
                depth,
                name,
                attrs,
                empty,
            } => {
                if *depth <= 2 && writer.outline.len() < MAX_OUTLINE {
                    let hint = attrs
                        .iter()
                        .find(|(k, _)| matches!(k.as_str(), "id" | "name" | "key"))
                        .map(|(k, v)| format!("{name} {k}=\"{}\"", clipped(&safe(v), 24)))
                        .unwrap_or_else(|| name.clone());
                    writer.outline.push(OutlineEntry {
                        level: depth + 1,
                        title: clipped(&safe(&hint), 120),
                        row: writer.lines.len(),
                        column: None,
                    });
                }
                // Collapse `<tag>leaf text</tag>` onto one crisp tree line!
                let inline_text = if !*empty
                    && i + 2 < items.len()
                    && let (
                        XmlItem::Text { value, .. },
                        XmlItem::End {
                            depth: end_depth, ..
                        },
                    ) = (&items[i + 1], &items[i + 2])
                    && *end_depth == *depth
                {
                    i += 2;
                    Some(value.as_str())
                } else {
                    None
                };

                let prefix = if *depth == 0 {
                    String::new()
                } else {
                    format!("{}├─ ", "│  ".repeat(depth.saturating_sub(1).min(24)))
                };
                let mut spans = vec![
                    Span::styled(prefix, fg(theme.line)),
                    Span::styled(safe(name), bold(theme.secondary)),
                ];
                if !attrs.is_empty() {
                    let rendered_attrs = attrs
                        .iter()
                        .take(4)
                        .map(|(k, v)| format!("{}={}", safe(k), clipped(&safe(v), 24)))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let suffix = if attrs.len() > 4 { " …" } else { "" };
                    spans.push(Span::styled(
                        format!(" [{rendered_attrs}{suffix}]"),
                        fg(theme.accent),
                    ));
                }
                if let Some(txt) = inline_text {
                    spans.push(Span::styled(": ", fg(theme.muted)));
                    spans.push(Span::styled(clipped(&safe(txt), 80), fg(theme.text)));
                } else if *empty {
                    spans.push(Span::styled(" (empty)", fg(theme.faint)));
                }
                writer.row(clip_line(Line::from(spans), writer.width));
            }
            XmlItem::Text { depth, value } => {
                let prefix = format!("{}│  ", "│  ".repeat(depth.saturating_sub(1).min(24)));
                writer.row(clip_line(
                    Line::from(vec![
                        Span::styled(prefix, fg(theme.line)),
                        Span::styled(clipped(&safe(value), 80), fg(theme.text)),
                    ]),
                    writer.width,
                ));
            }
            XmlItem::CData { depth, value } => {
                let prefix = format!("{}│  ", "│  ".repeat(depth.saturating_sub(1).min(24)));
                writer.row(clip_line(
                    Line::from(vec![
                        Span::styled(prefix, fg(theme.line)),
                        Span::styled("CDATA: ", fg(theme.warm)),
                        Span::styled(clipped(&safe(value), 72), fg(theme.text)),
                    ]),
                    writer.width,
                ));
            }
            XmlItem::Decl(raw) => {
                writer.row(clip_line(
                    Line::styled(format!("<?{}?>", clipped(&safe(raw), 72)), fg(theme.muted)),
                    writer.width,
                ));
            }
            XmlItem::Comment { depth, value } => {
                let prefix = format!("{}   ", "│  ".repeat(depth.saturating_sub(1).min(24)));
                writer.row(clip_line(
                    Line::styled(
                        format!("{prefix}# {}", clipped(&safe(value), 72)),
                        fg(theme.muted),
                    ),
                    writer.width,
                ));
            }
            XmlItem::DocType => {
                writer.row(Line::styled(
                    writer
                        .locale
                        .tr("[DOCTYPE retained in source; external entities are not loaded]")
                        .into_owned(),
                    fg(theme.warm),
                ));
            }
            _ => {}
        }
        i += 1;
    }
}

fn clip_line(line: Line<'static>, width: usize) -> Line<'static> {
    if line.width() <= width {
        return line;
    }
    let style = line.style;
    let mut out = Vec::new();
    let mut used = 0usize;
    for span in line.spans {
        if used >= width {
            break;
        }
        let sw = Line::from(span.content.as_ref()).width();
        if used + sw <= width {
            used += sw;
            out.push(span);
        } else {
            let rem = width - used;
            out.push(Span::styled(clipped(&span.content, rem), span.style));
            break;
        }
    }
    Line::from(out).style(style)
}
