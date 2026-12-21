//! Frame-time drawing of the data grid: summary, sticky header and type
//! rows, the visible slice of rows with the cell cursor, and the record
//! panel (Enter) with the cursor row's fields and the column statistics.
//! Only visible cells are formatted, so cursor moves cost a few hundred
//! cells per frame whatever the table size.
use super::grid::{self, Grid, Kind};
use super::{GridHit, Review, cell};
use crate::{i18n::Locale, render::safe, theme::Theme, workspace_render::clipped};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

fn tr<'a>(locale: Locale, en: &'a str, vi: &'a str) -> &'a str {
    if locale == Locale::Vi { vi } else { en }
}

/// `1234567` → `1,234,567` (`1.234.567` in Vietnamese).
pub fn count(locale: Locale, n: usize) -> String {
    let digits = n.to_string();
    let sep = if locale == Locale::Vi { '.' } else { ',' };
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

fn line(frame: &mut Frame<'_>, x: u16, y: u16, width: u16, content: Line<'static>) {
    frame.render_widget(Paragraph::new(content), Rect::new(x, y, width, 1));
}

fn summary(review: &Review, grid: &Grid, locale: Locale, theme: Theme) -> Line<'static> {
    let mut spans = Vec::new();
    let format = match (grid.delimiter, grid.format.as_str()) {
        (Some(d), "CSV") if d != grid::Delim::Comma => {
            format!("CSV · {}", d.name(locale == Locale::Vi))
        }
        (Some(d), "Text") => format!(
            "{} · {}",
            tr(locale, "Text", "Văn bản"),
            d.name(locale == Locale::Vi)
        ),
        _ => grid.format.clone(),
    };
    spans.push(Span::styled(format, bold(theme.accent)));
    let rows = review.view_rows();
    let total = grid.rows();
    spans.push(Span::styled(
        if locale == Locale::Vi {
            format!(
                " · {} dòng × {} cột",
                count(locale, total),
                count(locale, grid.cols())
            )
        } else {
            format!(
                " · {} {} × {} {}",
                count(locale, total),
                if total == 1 { "row" } else { "rows" },
                count(locale, grid.cols()),
                if grid.cols() == 1 { "col" } else { "cols" }
            )
        },
        fg(theme.secondary),
    ));
    if rows > 0 {
        let col = review.cursor.col.min(grid.cols().saturating_sub(1));
        spans.push(Span::styled(
            if locale == Locale::Vi {
                format!(
                    " · Dòng {}/{} · Cột {}/{}",
                    count(locale, review.cursor.row + 1),
                    count(locale, rows),
                    col + 1,
                    grid.cols()
                )
            } else {
                format!(
                    " · Row {}/{} · Col {}/{}",
                    count(locale, review.cursor.row + 1),
                    count(locale, rows),
                    col + 1,
                    grid.cols()
                )
            },
            fg(theme.muted),
        ));
    }
    if let Some((col, descending)) = review.query.sort
        && let Some(name) = grid.headers.get(col)
    {
        spans.push(Span::styled(
            format!(
                " · {} {}",
                if descending { "▼" } else { "▲" },
                clipped(&safe(name), 20)
            ),
            fg(theme.keyword),
        ));
    }
    if !review.query.filter.is_empty() {
        spans.push(Span::styled(
            format!(
                " · {} “{}” {}/{}",
                tr(locale, "filter", "lọc"),
                clipped(&safe(&review.query.filter), 24),
                count(locale, rows),
                count(locale, total)
            ),
            fg(theme.keyword),
        ));
    }
    if review.ordering() {
        spans.push(Span::styled(
            format!(" · {}", tr(locale, "sorting…", "đang xử lý…")),
            fg(theme.warm),
        ));
    }
    if grid.header_row == Some(false) {
        spans.push(Span::styled(
            format!(" · {}", tr(locale, "no header (h)", "không tiêu đề (h)")),
            fg(theme.faint),
        ));
    }
    if grid.ragged > 0 {
        spans.push(Span::styled(
            if locale == Locale::Vi {
                format!(" · {} dòng lệch số cột", count(locale, grid.ragged))
            } else {
                format!(" · {} ragged rows", count(locale, grid.ragged))
            },
            fg(theme.warm),
        ));
    }
    if grid.truncated() {
        spans.push(Span::styled(
            if locale == Locale::Vi {
                format!(
                    " · chỉ hiện {}/{} bản ghi; nguồn đầy đủ",
                    count(locale, total),
                    count(locale, grid.total_rows.max(total))
                )
            } else {
                format!(
                    " · showing {} of {} records; source is complete",
                    count(locale, total),
                    count(locale, grid.total_rows.max(total))
                )
            },
            fg(theme.warm),
        ));
    }
    if grid.capped_columns {
        spans.push(Span::styled(
            format!(" · {}", tr(locale, "first 256 columns", "256 cột đầu")),
            fg(theme.warm),
        ));
    }
    // Last, so a narrow pane cuts the hint before any fact about the data.
    if rows > 0 {
        spans.push(Span::styled(" · p → prompt".to_string(), fg(theme.accent)));
    }
    Line::from(spans)
}

/// Visible columns from `left`: (column, width) with the last one clipped.
fn layout(grid: &Grid, left: usize, available: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut used = 0;
    for (col, column) in grid.columns.iter().enumerate().take(grid.cols()).skip(left) {
        let width = column.width.clamp(3, grid::MAX_CELL_WIDTH);
        let block = width + 3;
        if used + block <= available {
            out.push((col, width));
            used += block;
        } else {
            let rest = available.saturating_sub(used);
            if rest >= 6 || out.is_empty() {
                out.push((col, rest.saturating_sub(3).max(1)));
            }
            break;
        }
    }
    out
}

/// Leftmost column that keeps the cursor column fully visible, showing as
/// many columns before it as fit (after the record panel closes, say).
fn scroll_left(grid: &Grid, left: usize, cursor: usize, available: usize) -> usize {
    let needed = |from: usize| -> usize {
        (from..=cursor)
            .map(|c| grid.columns[c].width.clamp(3, grid::MAX_CELL_WIDTH) + 3)
            .sum()
    };
    let mut left = left.min(cursor);
    while left < cursor && needed(left) > available {
        left += 1;
    }
    while left > 0 && needed(left - 1) <= available {
        left -= 1;
    }
    left
}

fn cell_style(grid: &Grid, raw: &str, theme: Theme) -> (Color, bool) {
    match grid.kind_of(raw) {
        Kind::Empty => (theme.faint, false),
        Kind::Integer | Kind::Number => (theme.warm, true),
        Kind::Boolean => (theme.keyword, false),
        Kind::Date => (theme.secondary, false),
        Kind::Text => (theme.text, false),
    }
}

fn aligned(raw: &str, width: usize, right: bool) -> String {
    if raw.trim().is_empty() {
        return cell("·", width);
    }
    if !right {
        return cell(raw, width);
    }
    let core = cell(raw.trim(), width);
    let core = core.trim_end();
    let used = grid::display_width(core);
    format!("{}{core}", " ".repeat(width.saturating_sub(used)))
}

/// Draws the grid (and the record panel) into `area`; returns click regions.
pub fn draw(
    frame: &mut Frame<'_>,
    area: Rect,
    review: &mut Review,
    theme: Theme,
    locale: Locale,
) -> Option<GridHit> {
    if area.width < 8 || area.height < 2 {
        return None;
    }
    let (grid_area, panel) = if review.detail {
        if area.width >= 60 {
            let panel_w = (area.width * 2 / 5).clamp(26, 48);
            (
                Some(Rect::new(
                    area.x,
                    area.y,
                    area.width - panel_w - 1,
                    area.height,
                )),
                Some(Rect::new(
                    area.right() - panel_w,
                    area.y,
                    panel_w,
                    area.height,
                )),
            )
        } else {
            (None, Some(area))
        }
    } else {
        (Some(area), None)
    };
    let mut hit = None;
    if let Some(rect) = grid_area {
        hit = draw_table(frame, rect, review, theme, locale);
    } else {
        // The narrow record panel still pages with the grid's keys.
        review.grid_page = area.height.saturating_sub(4).max(1) as usize;
    }
    if let Some(rect) = panel {
        draw_record(frame, rect, review, theme, locale);
    }
    hit
}

fn draw_table(
    frame: &mut Frame<'_>,
    area: Rect,
    review: &mut Review,
    theme: Theme,
    locale: Locale,
) -> Option<GridHit> {
    let grid = review.cached.as_ref().and_then(|c| c.grid.clone())?;
    let width = area.width as usize;
    let type_row = area.height >= 10;
    // Under four rows (a 30×9 screen) only the column names and rows show:
    // no summary line and no rule.
    let compact = area.height < 4;
    let header_rows = if compact { 1 } else { 3 + u16::from(type_row) };
    let page = area.height.saturating_sub(header_rows).max(1) as usize;
    review.grid_page = page;
    review.clamp_cursor();

    if !compact {
        line(
            frame,
            area.x,
            area.y,
            area.width,
            clip(summary(review, &grid, locale, theme), width),
        );
    }
    let rows = review.view_rows();
    let digits = grid.rows().max(1).to_string().len().max(3);
    let gutter = digits + 3;
    let available = width.saturating_sub(gutter);
    if grid.cols() == 0 {
        return None;
    }
    let left = scroll_left(&grid, review.cursor.left, review.cursor.col, available);
    review.cursor.left = left;
    let columns = layout(&grid, left, available);
    let cursor_col = review.cursor.col;

    // Sticky header.
    let mut header = vec![
        Span::styled(" ".repeat(digits + 2), fg(theme.faint)),
        Span::styled("│", fg(theme.line)),
    ];
    let mut types = header.clone();
    let mut rule = format!("{}┼", "─".repeat(digits + 2));
    let mut hit_columns = Vec::new();
    let mut x = area.x + gutter as u16;
    for &(col, w) in &columns {
        let sort = match review.query.sort {
            Some((c, false)) if c == col => Some("▲"),
            Some((c, true)) if c == col => Some("▼"),
            _ => None,
        };
        let name = safe(&grid.headers[col]);
        let text = match sort {
            Some(mark) if w > 3 => format!("{}{mark}", cell(&name, w - 1)),
            _ => cell(&name, w),
        };
        let style = if col == cursor_col {
            bold(theme.canvas).bg(theme.accent)
        } else {
            bold(theme.accent)
        };
        header.push(Span::styled(format!(" {text} "), style));
        header.push(Span::styled("│", fg(theme.line)));
        let kind = grid.columns[col].kind;
        types.push(Span::styled(
            format!(" {} ", cell(kind.tag(), w)),
            fg(if col == cursor_col {
                theme.secondary
            } else {
                theme.faint
            }),
        ));
        types.push(Span::styled("│", fg(theme.line)));
        rule.push_str(&"─".repeat(w + 2));
        // The table's last column closes the rule; a column cut by the
        // width keeps the crossing (more columns to the right).
        rule.push(if col + 1 == grid.columns.len() {
            '┤'
        } else {
            '┼'
        });
        hit_columns.push((x, (w + 3) as u16, col));
        x += (w + 3) as u16;
    }
    let raised = Style::default().bg(theme.raised);
    let mut y = area.y + u16::from(!compact);
    let header_rect = Rect::new(area.x, y, area.width, 1);
    line(
        frame,
        area.x,
        y,
        area.width,
        clip(Line::from(header).style(raised), width),
    );
    y += 1;
    if type_row {
        line(
            frame,
            area.x,
            y,
            area.width,
            clip(Line::from(types).style(raised), width),
        );
        y += 1;
    }
    if !compact {
        line(
            frame,
            area.x,
            y,
            area.width,
            clip(Line::styled(rule, fg(theme.line)), width),
        );
        y += 1;
    }
    let rows_rect = Rect::new(area.x, y, area.width, page as u16);

    if rows == 0 {
        line(
            frame,
            area.x + 1,
            y,
            area.width.saturating_sub(1),
            Line::styled(
                if review.query.filter.is_empty() {
                    tr(locale, "No data rows.", "Không có dòng dữ liệu.")
                } else {
                    tr(
                        locale,
                        "No rows match the filter · / edits it · Esc clears it",
                        "Không có dòng khớp bộ lọc · / để sửa · Esc để xóa",
                    )
                }
                .to_string(),
                fg(theme.muted),
            ),
        );
    }
    for offset in 0..page {
        let view = review.top + offset;
        if view >= rows {
            break;
        }
        let source = review.view_row(view);
        let selected = view == review.cursor.row;
        let bg = if selected {
            theme.raised
        } else if view % 2 == 1 {
            theme.canvas
        } else {
            theme.panel
        };
        let mut spans = vec![
            Span::styled(
                format!("{:>width$} ", source + 1, width = digits + 1),
                if selected {
                    bold(theme.accent)
                } else {
                    fg(theme.faint)
                },
            ),
            Span::styled("│", fg(theme.line)),
        ];
        for &(col, w) in &columns {
            let raw = grid.cell(source, col);
            let (color, _) = cell_style(&grid, raw, theme);
            let right = grid.columns[col].kind.numeric();
            let text = format!(" {} ", aligned(raw, w, right));
            let style = if selected && col == cursor_col {
                bold(theme.canvas).bg(theme.accent)
            } else {
                fg(color)
            };
            spans.push(Span::styled(text, style));
            spans.push(Span::styled("│", fg(theme.line)));
        }
        line(
            frame,
            area.x,
            y + offset as u16,
            area.width,
            clip(Line::from(spans).style(Style::default().bg(bg)), width),
        );
    }
    Some(GridHit {
        header: header_rect,
        rows: rows_rect,
        columns: hit_columns
            .into_iter()
            .filter(|(x, _, _)| *x < area.right())
            .map(|(x, w, c)| (x, w.min(area.right() - x), c))
            .collect(),
    })
}

/// Wraps a cell value to `width` cells, at most `limit` rows (the last row
/// ends with `…` when more remains).
fn wrap(text: &str, width: usize, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut more = false;
    'lines: for raw in text.lines() {
        let mut current = String::new();
        let mut used = 0;
        for g in unicode_segmentation::UnicodeSegmentation::graphemes(raw, true) {
            let shown = if g.chars().any(char::is_control) {
                "↵".to_string()
            } else {
                safe(g)
            };
            let w = grid::display_width(&shown);
            if used + w > width && used > 0 {
                out.push(std::mem::take(&mut current));
                used = 0;
            }
            if out.len() == limit {
                more = true;
                break 'lines;
            }
            current.push_str(&shown);
            used += w;
        }
        if out.len() == limit {
            more = true;
            break;
        }
        out.push(current);
    }
    if more && let Some(last) = out.last_mut() {
        last.push('…');
    }
    out
}

fn draw_record(frame: &mut Frame<'_>, area: Rect, review: &Review, theme: Theme, locale: Locale) {
    let Some(grid) = review.grid() else {
        return;
    };
    let block = crate::workspace_render::panel(
        tr(locale, "RECORD · Enter closes", "BẢN GHI · Enter đóng"),
        theme,
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 6 || inner.height == 0 {
        return;
    }
    let width = inner.width as usize;
    let rows = review.view_rows();
    let mut lines: Vec<Line<'static>> = Vec::new();
    let col = review.cursor.col.min(grid.cols().saturating_sub(1));
    // Column statistics first: they stay visible however long the record.
    let stats = &grid.columns[col];
    lines.push(Line::styled(
        clipped(
            &format!(
                "{} {} · {}",
                tr(locale, "COLUMN", "CỘT"),
                safe(&grid.headers[col]),
                stats.kind.tag()
            ),
            width,
        ),
        bold(theme.secondary),
    ));
    lines.push(Line::styled(
        clipped(
            &if locale == Locale::Vi {
                format!(
                    "{} có giá trị · {} trống · {}{} khác nhau",
                    count(locale, stats.filled),
                    count(locale, stats.empty),
                    count(locale, stats.distinct),
                    if stats.distinct_capped { "+" } else { "" }
                )
            } else {
                format!(
                    "{} filled · {} empty · {}{} distinct",
                    count(locale, stats.filled),
                    count(locale, stats.empty),
                    count(locale, stats.distinct),
                    if stats.distinct_capped { "+" } else { "" }
                )
            },
            width,
        ),
        fg(theme.muted),
    ));
    if let (Some(min), Some(max)) = (&stats.min, &stats.max) {
        lines.push(Line::styled(
            clipped(&format!("min {} · max {}", safe(min), safe(max)), width),
            fg(theme.muted),
        ));
    }
    if let Some(mean) = stats.mean {
        lines.push(Line::styled(
            clipped(
                &format!(
                    "{} {} · {} {}",
                    tr(locale, "mean", "trung bình"),
                    grid::format_stat(mean, grid.decimal_comma),
                    tr(locale, "sum", "tổng"),
                    grid::format_stat(stats.sum, grid.decimal_comma)
                ),
                width,
            ),
            fg(theme.muted),
        ));
    }
    if !stats.top.is_empty() {
        let top = stats
            .top
            .iter()
            .map(|(v, n)| format!("{} ×{n}", clipped(&safe(v), 16)))
            .collect::<Vec<_>>()
            .join(" · ");
        lines.push(Line::styled(
            clipped(&format!("{} {top}", tr(locale, "top", "hay gặp")), width),
            fg(theme.muted),
        ));
    }
    lines.push(Line::styled("─".repeat(width), fg(theme.line)));
    let fixed = lines.len();
    if rows == 0 {
        lines.push(Line::styled(
            tr(locale, "No row selected.", "Chưa chọn dòng.").to_string(),
            fg(theme.muted),
        ));
    } else {
        let source = review.view_row(review.cursor.row);
        lines.push(Line::styled(
            clipped(
                &if locale == Locale::Vi {
                    format!(
                        "DÒNG {}/{} · dòng nguồn {}",
                        count(locale, review.cursor.row + 1),
                        count(locale, rows),
                        count(locale, source + 1)
                    )
                } else {
                    format!(
                        "ROW {}/{} · source row {}",
                        count(locale, review.cursor.row + 1),
                        count(locale, rows),
                        count(locale, source + 1)
                    )
                },
                width,
            ),
            bold(theme.accent),
        ));
        let mut focus = fixed;
        for (c, name) in grid.headers.iter().enumerate() {
            let current = c == col;
            if current {
                focus = lines.len();
            }
            lines.push(Line::styled(
                clipped(
                    &format!("{} {}", if current { "▌" } else { " " }, safe(name)),
                    width,
                ),
                if current {
                    bold(theme.canvas).bg(theme.accent)
                } else {
                    bold(theme.secondary)
                },
            ));
            let raw = grid.cell(source, c);
            if raw.trim().is_empty() {
                lines.push(Line::styled("   ·".to_string(), fg(theme.faint)));
            } else {
                let (color, _) = cell_style(grid, raw, theme);
                for part in wrap(raw, width.saturating_sub(3).max(1), 8) {
                    lines.push(Line::styled(format!("   {part}"), fg(color)));
                }
            }
        }
        // Keep the cursor field in view below the fixed statistics.
        let height = inner.height as usize;
        if lines.len() > height && height > fixed + 2 {
            let window = height - fixed;
            let start = focus.saturating_sub(window / 3).max(fixed);
            let start = start.min(lines.len().saturating_sub(window));
            let mut visible: Vec<Line<'static>> = lines[..fixed].to_vec();
            visible.extend(lines[start..].iter().take(window).cloned());
            lines = visible;
        }
    }
    for (i, l) in lines.into_iter().take(inner.height as usize).enumerate() {
        line(
            frame,
            inner.x,
            inner.y + i as u16,
            inner.width,
            clip(l, width),
        );
    }
}

fn clip(line: Line<'static>, width: usize) -> Line<'static> {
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
        let w = span.width();
        if used + w <= width {
            used += w;
            out.push(span);
        } else {
            out.push(Span::styled(
                clipped(&span.content, width - used),
                span.style,
            ));
            break;
        }
    }
    Line::from(out).style(style)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_group_digits_and_values_wrap_within_limits() {
        assert_eq!(count(Locale::En, 1_234_567), "1,234,567");
        assert_eq!(count(Locale::Vi, 100_000), "100.000");
        assert_eq!(count(Locale::En, 12), "12");
        assert_eq!(wrap("abcdef", 3, 8), ["abc", "def"]);
        assert_eq!(wrap("a\nb\nc", 5, 2), ["a", "b…"]);
        assert_eq!(wrap("abcdefgh", 3, 2), ["abc", "def…"]);
        assert_eq!(wrap("界界界", 4, 8), ["界界", "界"]);
    }
}
