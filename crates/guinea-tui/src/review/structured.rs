//! Rich structured data review for JSON/JSONL, CSV/TSV and XML.
//!
//! Provides summary statistics, colorized formatted views, visual data trees,
//! record cards, and the record sets behind the interactive grid (JSON
//! arrays, JSONL records, repeated XML elements), while keeping source
//! documents strictly read-only and validating every record/element.
use super::grid::{self, Grid};
use super::{DataView, OutlineEntry, Writer, code};
use crate::{i18n::Locale, render::safe, theme::Theme, workspace_render::clipped};
use guinea_syntax::Language;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

pub(super) const MAX_OUTLINE: usize = 2000;
const MAX_TREE_DEPTH: usize = 48;

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

fn label<'a>(locale: Locale, en: &'a str, vi: &'a str) -> &'a str {
    if locale == Locale::Vi { vi } else { en }
}

/// Visual bordered summary header card for structured data views.
pub(super) fn summary_card(
    writer: &mut Writer,
    badge: &str,
    detail: &str,
    accent: Color,
    theme: Theme,
) {
    let w = writer.width;
    if w < 30 {
        writer.row(Line::styled(clipped(badge, w), bold(accent)));
        if !detail.is_empty() {
            writer.row(Line::styled(clipped(detail, w), fg(theme.secondary)));
        }
        writer.blank();
        return;
    }
    let card_w = w.min(108);
    let badge_short = clipped(badge, card_w.saturating_sub(6));
    let badge_w = Line::from(badge_short.as_str()).width();
    let top_fill = card_w.saturating_sub(badge_w + 5);
    writer.row(Line::from(vec![
        Span::styled("╭─ ", fg(accent)),
        Span::styled(badge_short, bold(accent)),
        Span::styled(format!(" {}╮", "─".repeat(top_fill)), fg(accent)),
    ]));
    if !detail.is_empty() {
        let inner = card_w.saturating_sub(4);
        let detail_short = clipped(detail, inner);
        let dw = Line::from(detail_short.as_str()).width().min(inner);
        writer.row(
            Line::from(vec![
                Span::styled("│ ", fg(accent)),
                Span::styled(detail_short, fg(theme.secondary)),
                Span::raw(" ".repeat(inner - dw)),
                Span::styled(" │", fg(accent)),
            ])
            .style(Style::default().bg(theme.raised)),
        );
    }
    writer.row(Line::styled(
        format!("╰{}╯", "─".repeat(card_w.saturating_sub(2))),
        fg(accent),
    ));
    writer.blank();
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

fn json_cell_text(value: Option<&Value>) -> std::borrow::Cow<'_, str> {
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
        spans.push(Span::styled(clipped(&safe(k), 48), bold(theme.key)));
        spans.push(Span::styled(": ", fg(theme.muted)));
    }

    let (summary, leaf) = json_value_summary(value);
    let val_style = match value {
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            fg(theme.warm)
        }
        serde_json::Value::String(_) => fg(theme.accent),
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
    view: DataView,
) -> Result<Option<Grid>, String> {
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
        if view == DataView::Table {
            let refs: Vec<&Value> = records.iter().map(|(_, v)| v).collect();
            if let Some(grid) = grid::records("JSONL".into(), &refs) {
                return Ok(Some(grid));
            }
        }
        let header = format!("JSONL · {}", view_label_json(view, locale));
        let detail = if locale == Locale::Vi {
            format!("{} bản ghi · newline-delimited JSON", records.len())
        } else {
            format!("{} records · newline-delimited JSON", records.len())
        };
        summary_card(writer, &header, &detail, theme.accent, theme);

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
        return Ok(None);
    }

    if view == DataView::Primary
        && let Some(formatted) = super::json_pretty::format(text)
    {
        formatted_json(writer, text, formatted, theme);
        return Ok(None);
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
        summary_card(
            writer,
            &format!("JSON · {mode_tag}"),
            &summary,
            theme.accent,
            theme,
        );
        push_json_tree(writer, &value, None, "", true, 0, theme);
        return Ok(None);
    }

    if view == DataView::Table {
        if let Some(grid) = grid::from_value("JSON", &value) {
            return Ok(Some(grid));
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
    let badge = if locale == Locale::Vi {
        "JSON · bản xem có định dạng"
    } else {
        "JSON · formatted view"
    };
    summary_card(writer, badge, &summary, theme.accent, theme);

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
    Ok(None)
}

/// The formatted view from [`super::json_pretty`]: same card, outline and
/// highlighted text as the `Value` path, without building the tree.
fn formatted_json(
    writer: &mut Writer,
    source: &str,
    formatted: super::json_pretty::Formatted,
    theme: Theme,
) {
    use super::json_pretty::Root;
    let locale = writer.locale;
    let count = |n: usize, en: &str, vi: &str, kind_en: &str, kind_vi: &str| {
        format!(
            "{} ({n} {})",
            label(locale, kind_en, kind_vi),
            label(locale, en, vi)
        )
    };
    let kind = match formatted.root {
        Root::Null => "null".to_string(),
        Root::Bool => label(locale, "Boolean", "Logic").into(),
        Root::Number => label(locale, "Number", "Số").into(),
        Root::String => label(locale, "String", "Chuỗi").into(),
        Root::Array(n) => count(n, "items", "phần tử", "Array", "Mảng"),
        Root::Object(n) => count(n, "keys", "khóa", "Object", "Đối tượng"),
    };
    let summary = format!(
        "{kind} · {} {} · {} {}",
        formatted.nodes,
        label(locale, "nodes", "nút"),
        label(locale, "depth", "độ sâu"),
        formatted.depth
    );
    let badge = if locale == Locale::Vi {
        "JSON · bản xem có định dạng"
    } else {
        "JSON · formatted view"
    };
    summary_card(writer, badge, &summary, theme.accent, theme);
    let start_row = writer.lines.len();
    let pretty = &formatted.text;
    match formatted.root {
        Root::Object(_) => {
            for (index, line) in pretty.lines().enumerate() {
                if writer.outline.len() >= MAX_OUTLINE {
                    break;
                }
                // Top-level keys: two spaces, then the quoted key.
                if let Some(rest) = line.strip_prefix("  \"")
                    && let Some(key) = serde_json::from_str::<String>(
                        &line[2..2 + 1 + key_end(rest).unwrap_or(rest.len())],
                    )
                    .ok()
                {
                    writer.outline.push(OutlineEntry {
                        level: 1,
                        title: clipped(&safe(&key), 120),
                        row: start_row + index,
                        column: None,
                    });
                }
            }
        }
        Root::Array(_) => {
            let mut item = 0usize;
            for (index, raw) in pretty.lines().enumerate() {
                if writer.outline.len() >= MAX_OUTLINE || item >= formatted.labels.len() {
                    break;
                }
                if raw.starts_with("  ")
                    && !raw.starts_with("   ")
                    && !raw.starts_with("  }")
                    && !raw.starts_with("  ]")
                {
                    let preview = formatted.labels[item]
                        .clone()
                        .and_then(|range| serde_json::from_str::<Value>(&source[range]).ok())
                        .map(|v| format!("[{item}] {}", json_cell_text(Some(&v))))
                        .unwrap_or_else(|| format!("[{item}]"));
                    writer.outline.push(OutlineEntry {
                        level: 1,
                        title: clipped(&safe(&preview), 120),
                        row: start_row + index,
                        column: None,
                    });
                    item += 1;
                }
            }
        }
        _ => {}
    }
    code(writer, pretty, Language::Json, theme);
}

/// Byte length of a JSON string's body up to its closing quote.
fn key_end(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn view_label_json(view: DataView, locale: Locale) -> &'static str {
    match view {
        DataView::Primary => label(locale, "formatted view", "bản xem có định dạng"),
        DataView::Tree => label(locale, "tree view", "bản xem dạng cây"),
        DataView::Table => label(locale, "table view", "bản xem dạng bảng"),
    }
}

// ---------------------------------------------------------------------------
// Record cards (delimited data, `v`)
// ---------------------------------------------------------------------------

/// One card per row with every field untruncated (multi-line values kept).
pub(super) fn cards(writer: &mut Writer, grid: &Grid, theme: Theme) {
    let locale = writer.locale;
    let badge = format!(
        "{} · {}",
        grid.format,
        label(locale, "record cards", "thẻ bản ghi")
    );
    let detail = if locale == Locale::Vi {
        format!("{} dòng dữ liệu · {} cột", grid.total_rows, grid.cols())
    } else {
        format!("{} data rows · {} columns", grid.total_rows, grid.cols())
    };
    summary_card(writer, &badge, &detail, theme.accent, theme);
    let key_w = grid
        .headers
        .iter()
        .map(|h| grid::display_width(&safe(h)))
        .max()
        .unwrap_or(6)
        .clamp(4, 24);
    let card_w = writer.width.min(96);
    for row in 0..grid.rows() {
        if writer.full() {
            break;
        }
        if writer.outline.len() < MAX_OUTLINE {
            let first = grid.cell(row, 0);
            writer.outline.push(OutlineEntry {
                level: 1,
                title: clipped(
                    &format!("#{} {}", row + 1, safe(first.lines().next().unwrap_or(""))),
                    120,
                ),
                row: writer.lines.len(),
                column: None,
            });
        }
        let card_title = format!("{} #{}", label(locale, "Record", "Bản ghi"), row + 1);
        let title_w = Line::from(card_title.as_str()).width();
        let top_dash = card_w.saturating_sub(title_w + 5);
        writer.row(clip_line(
            Line::from(vec![
                Span::styled("╭─ ", fg(theme.accent)),
                Span::styled(card_title, bold(theme.accent)),
                Span::styled(format!(" {}╮", "─".repeat(top_dash)), fg(theme.line)),
            ]),
            writer.width,
        ));
        for (c, col_name) in grid.headers.iter().enumerate() {
            if writer.full() {
                break;
            }
            let raw = grid.cell(row, c);
            let kind = grid.columns[c].kind;
            let tag = kind.tag();
            let key_label = format!("{:>key_w$}", clipped(&safe(col_name), key_w));
            let val_color = if raw.trim().is_empty() {
                theme.faint
            } else {
                match kind {
                    grid::Kind::Integer | grid::Kind::Number | grid::Kind::Boolean => theme.warm,
                    grid::Kind::Date => theme.secondary,
                    grid::Kind::Empty => theme.faint,
                    grid::Kind::Text => theme.text,
                }
            };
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
                    .saturating_sub(grid::display_width(&prefix_key))
                    .max(8);
                writer.row(clip_line(
                    Line::from(vec![
                        Span::styled(prefix_key, fg(theme.key)),
                        Span::styled(clipped(&safe(val_line), val_budget), fg(val_color)),
                    ])
                    .style(Style::default().bg(if c % 2 == 0 {
                        theme.panel
                    } else {
                        theme.raised
                    })),
                    writer.width,
                ));
            }
        }
        writer.row(Line::styled(
            format!("╰{}╯", "─".repeat(card_w.saturating_sub(2))),
            fg(theme.line),
        ));
        writer.blank();
    }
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
        /// Whitespace was trimmed before / after the text (entity joins).
        lead: bool,
        trail: bool,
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
) -> Result<Option<Grid>, String> {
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
                // Attribute errors count from the tag content (after `<`).
                let content = reader
                    .buffer_position()
                    .saturating_sub(1 + u64::from(is_empty) + e.len() as u64);
                for attribute in e.attributes() {
                    let attr =
                        attribute.map_err(|err| attribute_error(&err.to_string(), content))?;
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
                let raw = e.as_ref();
                let trimmed = raw.trim();
                if !trimmed.is_empty() && items.len() < MAX_ITEMS {
                    items.push(XmlItem::Text {
                        depth,
                        value: trimmed.to_string(),
                        lead: raw.starts_with(char::is_whitespace),
                        trail: raw.ends_with(char::is_whitespace),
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

    if view == DataView::Table {
        if let Some(grid) = xml_grid(&items, items.len() >= MAX_ITEMS) {
            return Ok(Some(grid));
        }
        writer.row(Line::styled(
            label(
                locale,
                "No repeated elements to show as a table; showing the structure.",
                "Không có phần tử lặp lại để xem dạng bảng; hiển thị cấu trúc.",
            ),
            fg(theme.warm),
        ));
        writer.blank();
    }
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
    let xml_badge = if view == DataView::Tree {
        if locale == Locale::Vi {
            "XML · bản xem dạng cây"
        } else {
            "XML · tree view"
        }
    } else if locale == Locale::Vi {
        "XML · bản xem cấu trúc"
    } else {
        "XML · structure view"
    };
    summary_card(writer, xml_badge, &summary, theme.secondary, theme);

    if view == DataView::Tree {
        render_xml_tree(writer, &items, theme);
        return Ok(None);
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
                writer.push(name, bold(theme.keyword));
                for (k, v) in attrs {
                    writer.push(" ", fg(theme.text));
                    writer.push(k, fg(theme.key));
                    writer.push("=", fg(theme.line));
                    writer.push(&format!("\"{v}\""), fg(theme.accent));
                }
                writer.push(if *empty { "/>" } else { ">" }, fg(theme.line));
                writer.newline();
            }
            XmlItem::End { depth, name } => {
                let indent = "  ".repeat((*depth).min(40));
                writer.push(&indent, fg(theme.line));
                writer.push("</", fg(theme.line));
                writer.push(name, fg(theme.keyword));
                writer.push(">", fg(theme.line));
                writer.newline();
            }
            XmlItem::Text { depth, value, .. } => {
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
    Ok(None)
}

/// `XML at byte N: …` for an attribute error at `position N` of a tag whose
/// content starts at byte `content`.
fn attribute_error(message: &str, content: u64) -> String {
    let located = message.strip_prefix("position ").and_then(|rest| {
        let (digits, detail) = rest.split_once(": ")?;
        Some((digits.parse::<u64>().ok()?, detail))
    });
    match located {
        Some((position, detail)) => format!("XML at byte {}: {detail}", content + position),
        None => format!("XML attribute: {message}"),
    }
}

fn entity(name: &str) -> String {
    match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        _ => name
            .strip_prefix("#x")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .or_else(|| name.strip_prefix('#').and_then(|dec| dec.parse().ok()))
            .and_then(char::from_u32)
            .filter(|c| !c.is_control())
            .map_or_else(|| format!("&{name};"), String::from),
    }
}

/// Records of the most repeated element that has attributes or children:
/// attributes become `@name` columns, descendant text `child` or
/// `child/sub` columns (repeated children joined with `; `).
fn xml_grid(items: &[XmlItem], capped: bool) -> Option<Grid> {
    // Pass 1: how often each element path occurs and whether it has structure.
    let mut stack: Vec<&str> = Vec::new();
    let mut paths: HashMap<String, (usize, usize, bool)> = HashMap::new();
    for item in items {
        match item {
            XmlItem::Start {
                name, attrs, empty, ..
            } => {
                if !stack.is_empty()
                    && let Some(parent) = paths.get_mut(&stack.join("/"))
                {
                    parent.2 = true;
                }
                stack.push(name);
                let entry = paths
                    .entry(stack.join("/"))
                    .or_insert((0, stack.len(), false));
                entry.0 += 1;
                entry.2 |= !attrs.is_empty();
                if *empty {
                    stack.pop();
                }
            }
            XmlItem::End { .. } => {
                stack.pop();
            }
            _ => {}
        }
    }
    let pick = |structured: bool, min: usize| {
        paths
            .iter()
            .filter(|(_, (count, depth, s))| *depth >= 2 && *count >= min && (*s || !structured))
            .max_by(|a, b| {
                (a.1.0, std::cmp::Reverse(a.1.1), std::cmp::Reverse(a.0)).cmp(&(
                    b.1.0,
                    std::cmp::Reverse(b.1.1),
                    std::cmp::Reverse(b.0),
                ))
            })
            .map(|(path, (_, depth, _))| (path.clone(), *depth))
    };
    let (path, level) = pick(true, 2)
        .or_else(|| pick(false, 2))
        .or_else(|| pick(true, 1))?;
    // Pass 2: collect each record's fields.
    let mut names: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut capped_columns = false;
    let mut column = |name: String, names: &mut Vec<String>| -> Option<usize> {
        if let Some(&col) = index.get(&name) {
            return Some(col);
        }
        if names.len() == grid::MAX_GRID_COLUMNS {
            capped_columns = true;
            return None;
        }
        index.insert(name.clone(), names.len());
        names.push(name);
        Some(names.len() - 1)
    };
    let mut records: Vec<Vec<(usize, String)>> = Vec::new();
    let mut current: Option<Vec<(usize, String)>> = None;
    let mut last: Option<(usize, usize)> = None; // (column, element sequence)
    let mut sequence = 0usize;
    let mut stack: Vec<&str> = Vec::new();
    let mut trailing = false;
    let append = |record: &mut Vec<(usize, String)>,
                  col: usize,
                  value: &str,
                  sequence: usize,
                  last: &mut Option<(usize, usize)>,
                  space: bool| {
        let joined = *last == Some((col, sequence));
        if let Some((_, existing)) = record.iter_mut().find(|(c, _)| *c == col) {
            if !joined {
                existing.push_str("; ");
            } else if space {
                existing.push(' ');
            }
            existing.push_str(value);
        } else {
            record.push((col, value.to_string()));
        }
        *last = Some((col, sequence));
    };
    let relative = |stack: &[&str]| -> Option<String> {
        let rest = &stack[level..];
        (rest.len() <= 3).then(|| rest.join("/"))
    };
    for item in items {
        match item {
            XmlItem::Start {
                name, attrs, empty, ..
            } => {
                sequence += 1;
                stack.push(name);
                if current.is_none() && stack.len() == level && stack.join("/") == path {
                    current = Some(Vec::new());
                }
                if let Some(record) = current.as_mut()
                    && let Some(rel) = relative(&stack)
                {
                    for (key, value) in attrs {
                        let name = if rel.is_empty() {
                            format!("@{key}")
                        } else {
                            format!("{rel}/@{key}")
                        };
                        if let Some(col) = column(name, &mut names) {
                            append(record, col, value, sequence, &mut last, false);
                            last = None;
                        }
                    }
                }
                if *empty {
                    if stack.len() == level
                        && let Some(record) = current.take()
                    {
                        records.push(record);
                    }
                    stack.pop();
                }
            }
            XmlItem::End { .. } => {
                if stack.len() == level
                    && let Some(record) = current.take()
                {
                    records.push(record);
                }
                stack.pop();
                sequence += 1;
            }
            XmlItem::Text { value, .. }
            | XmlItem::CData { value, .. }
            | XmlItem::GeneralRef { value, .. } => {
                let Some(record) = current.as_mut() else {
                    continue;
                };
                let Some(rel) = relative(&stack) else {
                    continue;
                };
                let name = if rel.is_empty() { "#text".into() } else { rel };
                let (text, lead, trail) = match item {
                    XmlItem::GeneralRef { value, .. } => (entity(value), false, false),
                    XmlItem::Text {
                        value, lead, trail, ..
                    } => (value.clone(), *lead, *trail),
                    _ => (value.clone(), false, false),
                };
                if let Some(col) = column(name, &mut names) {
                    append(record, col, &text, sequence, &mut last, trailing || lead);
                    trailing = trail;
                }
            }
            _ => {}
        }
    }
    let leaf = path.rsplit('/').next().unwrap_or(&path).to_string();
    let mut builder = grid::Builder::new();
    let mut row: Vec<&str> = Vec::new();
    for record in &records {
        row.clear();
        row.resize(names.len(), "");
        for (col, value) in record {
            row[*col] = value;
        }
        let used = record.iter().map(|(c, _)| c + 1).max().unwrap_or(0);
        builder.row(row[..used].iter().copied());
    }
    let mut grid = builder.finish(format!("XML <{leaf}>"), None, grid::Headers::Given(names));
    grid.capped_columns |= capped_columns;
    grid.capped_cells |= capped;
    Some(grid)
}

fn xml_item_depth(item: &XmlItem) -> Option<usize> {
    match item {
        XmlItem::Start { depth, .. }
        | XmlItem::Text { depth, .. }
        | XmlItem::CData { depth, .. }
        | XmlItem::Comment { depth, .. }
        | XmlItem::GeneralRef { depth, .. } => Some(*depth),
        XmlItem::End { .. } | XmlItem::Decl(_) | XmlItem::DocType => None,
    }
}

fn xml_has_next_sibling(items: &[XmlItem], idx: usize, depth: usize) -> bool {
    if depth == 0 {
        return false;
    }
    let mut j = idx + 1;
    if let XmlItem::Start { empty: false, .. } = &items[idx] {
        while j < items.len() {
            if let XmlItem::End { depth: ed, .. } = &items[j]
                && *ed == depth
            {
                j += 1;
                break;
            }
            j += 1;
        }
    }
    while j < items.len() {
        match &items[j] {
            XmlItem::End { depth: ed, .. } if *ed < depth => return false,
            other => {
                if let Some(d) = xml_item_depth(other) {
                    if d < depth {
                        return false;
                    }
                    if d == depth {
                        return true;
                    }
                }
            }
        }
        j += 1;
    }
    false
}

fn xml_tree_prefix(active_guides: &[bool], depth: usize) -> String {
    let mut s = String::new();
    for &has_more in active_guides.iter().take(depth.saturating_sub(1).min(24)) {
        s.push_str(if has_more { "│  " } else { "   " });
    }
    s
}

fn render_xml_tree(writer: &mut Writer, items: &[XmlItem], theme: Theme) {
    let mut active_guides: Vec<bool> = Vec::new();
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
                let d = *depth;
                active_guides.truncate(d);
                let has_sibling = xml_has_next_sibling(items, i, d);
                if d > 0 {
                    while active_guides.len() < d {
                        active_guides.push(false);
                    }
                    active_guides[d - 1] = has_sibling;
                }
                if d <= 2 && writer.outline.len() < MAX_OUTLINE {
                    let hint = attrs
                        .iter()
                        .find(|(k, _)| matches!(k.as_str(), "id" | "name" | "key"))
                        .map(|(k, v)| format!("{name} {k}=\"{}\"", clipped(&safe(v), 24)))
                        .unwrap_or_else(|| name.clone());
                    writer.outline.push(OutlineEntry {
                        level: d + 1,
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
                    && *end_depth == d
                {
                    i += 2;
                    Some(value.as_str())
                } else {
                    None
                };

                let prefix = if d == 0 {
                    String::new()
                } else {
                    let branch = if has_sibling { "├─ " } else { "└─ " };
                    format!("{}{branch}", xml_tree_prefix(&active_guides, d))
                };
                let mut spans = vec![
                    Span::styled(prefix, fg(theme.line)),
                    Span::styled(safe(name), bold(theme.keyword)),
                ];
                if !attrs.is_empty() {
                    spans.push(Span::styled(" [", fg(theme.line)));
                    for (n, (k, v)) in attrs.iter().take(4).enumerate() {
                        if n > 0 {
                            spans.push(Span::raw(" "));
                        }
                        spans.push(Span::styled(safe(k), fg(theme.key)));
                        spans.push(Span::styled("=", fg(theme.line)));
                        spans.push(Span::styled(clipped(&safe(v), 24), fg(theme.accent)));
                    }
                    let suffix = if attrs.len() > 4 { " …]" } else { "]" };
                    spans.push(Span::styled(suffix, fg(theme.line)));
                }
                if let Some(txt) = inline_text {
                    spans.push(Span::styled(": ", fg(theme.muted)));
                    spans.push(Span::styled(clipped(&safe(txt), 80), fg(theme.text)));
                } else if *empty {
                    spans.push(Span::styled(" (empty)", fg(theme.faint)));
                }
                writer.row(clip_line(Line::from(spans), writer.width));
            }
            XmlItem::End { depth, .. } => {
                active_guides.truncate(*depth);
            }
            XmlItem::Text { depth, value, .. } => {
                let d = *depth;
                let has_sibling = xml_has_next_sibling(items, i, d);
                let branch = if has_sibling { "├─ " } else { "└─ " };
                let prefix = format!("{}{branch}", xml_tree_prefix(&active_guides, d));
                writer.row(clip_line(
                    Line::from(vec![
                        Span::styled(prefix, fg(theme.line)),
                        Span::styled(clipped(&safe(value), 80), fg(theme.text)),
                    ]),
                    writer.width,
                ));
            }
            XmlItem::CData { depth, value } => {
                let d = *depth;
                let has_sibling = xml_has_next_sibling(items, i, d);
                let branch = if has_sibling { "├─ " } else { "└─ " };
                let prefix = format!("{}{branch}", xml_tree_prefix(&active_guides, d));
                writer.row(clip_line(
                    Line::from(vec![
                        Span::styled(prefix, fg(theme.line)),
                        Span::styled("CDATA: ", fg(theme.warm)),
                        Span::styled(clipped(&safe(value), 72), fg(theme.text)),
                    ]),
                    writer.width,
                ));
            }
            XmlItem::GeneralRef { depth, value } => {
                let d = *depth;
                let has_sibling = xml_has_next_sibling(items, i, d);
                let branch = if has_sibling { "├─ " } else { "└─ " };
                let prefix = format!("{}{branch}", xml_tree_prefix(&active_guides, d));
                writer.row(clip_line(
                    Line::from(vec![
                        Span::styled(prefix, fg(theme.line)),
                        Span::styled(format!("&{};", safe(value)), fg(theme.keyword)),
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
                let prefix = xml_tree_prefix(&active_guides, *depth);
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
        }
        i += 1;
    }
}

pub(super) fn clip_line(line: Line<'static>, width: usize) -> Line<'static> {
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
