use crate::{
    app::{Action, App, Choice, HitRegions, Modal},
    i18n::Locale,
    render::safe,
    theme::Theme,
    workspace_render::{clipped, fit_line, input_tail, panel},
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
};

fn tr<'a>(locale: Locale, en: &'a str, vi: &'a str) -> &'a str {
    if locale == Locale::Vi { vi } else { en }
}
fn fg(color: ratatui::style::Color) -> Style {
    Style::default().fg(color)
}
fn bold(color: ratatui::style::Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}
fn surface(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: &str,
    theme: Theme,
    hits: &mut HitRegions,
) -> Rect {
    let warning = title.contains("CONFIRM") || title.contains("XÁC NHẬN");
    surface_toned(frame, area, width, height, title, theme, hits, warning)
}
/// A dialog surface; `warning` draws its border and title in the warm tone.
#[allow(clippy::too_many_arguments)]
fn surface_toned(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: &str,
    theme: Theme,
    hits: &mut HitRegions,
    warning: bool,
) -> Rect {
    surface_with(
        frame,
        area,
        (width, height),
        title,
        theme,
        hits,
        warning,
        true,
    )
}
/// A dialog surface; `dim` fades the screen behind it (off for Settings,
/// whose theme preview is the screen behind).
#[allow(clippy::too_many_arguments)]
fn surface_with(
    frame: &mut Frame<'_>,
    area: Rect,
    (width, height): (u16, u16),
    title: &str,
    theme: Theme,
    hits: &mut HitRegions,
    warning: bool,
    dim: bool,
) -> Rect {
    let width = area.width.saturating_sub(4).min(width);
    let height = area.height.saturating_sub(2).min(height);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    set_apart(frame.buffer_mut(), area, rect, theme, dim);
    frame.render_widget(Clear, rect);
    // The title is a filled pill in the dialog's tone; wide dialogs also
    // name the key that closes them on the right of the top border.
    let tone = if warning { theme.warm } else { theme.accent };
    let esc = rect.width >= 40;
    let room = rect.width.saturating_sub(if esc { 14 } else { 6 }) as usize;
    let mut block = panel("", theme, true)
        .border_style(fg(if warning { theme.warm } else { theme.secondary }))
        .title(Line::styled(
            format!(" {} ", dialog_title(title, room)),
            bold(theme.canvas).bg(tone),
        ));
    if esc {
        block = block.title(
            Line::from(vec![
                Span::styled(" Esc ", bold(theme.muted).bg(theme.raised)),
                Span::raw(" "),
            ])
            .alignment(ratatui::layout::Alignment::Right),
        );
    }
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    // No mouse-only close mark in the corner: Esc closes every dialog, and
    // dialogs that need it show their own Cancel / Keep working button.
    hits.modal = rect;
    inner
}
/// A dialog title cut to `room` cells: trailing " · key" parts go whole
/// before the name itself is cut, so a key name is never shown half.
fn dialog_title(title: &str, room: usize) -> String {
    let mut title = title;
    while Line::from(title).width() > room {
        match title.rfind(" · ") {
            Some(cut) => title = &title[..cut],
            None => break,
        }
    }
    clipped(title, room)
}

/// Sets a dialog at `rect` apart from the screen behind it: everything else
/// in `area` is dimmed onto the plain background, and a one-cell blank ring
/// around the dialog keeps the screen's borders and text from touching the
/// dialog's frame (they used to run into it, which read as one jumbled box).
pub(crate) fn set_apart(
    buffer: &mut ratatui::buffer::Buffer,
    area: Rect,
    rect: Rect,
    theme: Theme,
    dim: bool,
) {
    let area = area.intersection(buffer.area);
    if dim {
        let faded = Style::default().fg(theme.faint).bg(theme.canvas);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &mut buffer[(x, y)];
                cell.set_style(faded);
                cell.modifier = Modifier::empty();
            }
        }
    }
    let ring = Rect::new(
        rect.x.saturating_sub(1).max(area.x),
        rect.y.saturating_sub(1).max(area.y),
        0,
        0,
    );
    let right = rect.right().saturating_add(1).min(area.right());
    let bottom = rect.bottom().saturating_add(1).min(area.bottom());
    // Strips of the screen too thin to read (a few cells beside the ring)
    // would show only fragments of borders and words: blank them too.
    let left = if ring.x.saturating_sub(area.x) <= 8 {
        area.x
    } else {
        ring.x
    };
    let right = if area.right().saturating_sub(right) <= 8 {
        area.right()
    } else {
        right
    };
    let top = if ring.y.saturating_sub(area.y) <= 3 {
        area.y
    } else {
        ring.y
    };
    let bottom = if area.bottom().saturating_sub(bottom) <= 3 {
        area.bottom()
    } else {
        bottom
    };
    let ring = Rect::new(left, top, 0, 0);
    for y in ring.y..bottom {
        // A wide character just left of the ring would spill into it.
        if ring.x > area.x
            && unicode_width::UnicodeWidthStr::width(buffer[(ring.x - 1, y)].symbol()) > 1
        {
            buffer[(ring.x - 1, y)].set_symbol(" ");
        }
        for x in ring.x..right {
            if !rect.contains(ratatui::layout::Position { x, y }) {
                buffer[(x, y)].set_symbol(" ");
            }
        }
    }
}
fn text(frame: &mut Frame<'_>, area: Rect, value: impl Into<Line<'static>>, style: Style) {
    // One row: a line too long ends in "…" instead of stopping mid-word.
    let line = if area.height == 1 {
        fit_line(value.into(), area.width as usize)
    } else {
        value.into()
    };
    frame.render_widget(Paragraph::new(line).style(style), area);
}
/// Draws the F10 fields from `info.top`, starting `first` rows into `body`,
/// and returns how many rows the list has (the page size for scrolling).
/// The label column fits the longest label (up to a third of the width, or
/// more while values keep 40 cells);
/// when that leaves too little room for values, each label sits above its
/// value. A blank row separates fields only when every field then fits.
fn file_info_fields(
    frame: &mut Frame<'_>,
    info: &crate::file_info::FileInfo,
    details: &crate::file_info::Details,
    body: Rect,
    first: u16,
    locale: Locale,
    theme: Theme,
) -> usize {
    let top = body.y + first;
    let end = body.bottom().saturating_sub(2);
    let rows = end.saturating_sub(top);
    let inner = body.width.saturating_sub(4);
    let label_width = details
        .fields
        .iter()
        .map(|f| Line::from(tr(locale, f.en, f.vi)).width() as u16)
        .max()
        .unwrap_or(0)
        .min((inner / 3).max(inner.saturating_sub(42)));
    let stacked = inner.saturating_sub(label_width + 2) < 24;
    let (label_width, value_x, value_width) = if stacked {
        (inner, 4, inner.saturating_sub(2).max(1))
    } else {
        (label_width, label_width + 4, inner - label_width - 2)
    };
    let value_rows = |field: &crate::file_info::Field| {
        wrap_value(&safe(&field.value), value_width as usize)
            .len()
            .clamp(1, 4) as u16
    };
    let field_rows = |field| value_rows(field) + u16::from(stacked);
    let needed: u16 = details.fields.iter().skip(info.top).map(field_rows).sum();
    let count = details.fields.len().saturating_sub(info.top) as u16;
    let gap = u16::from(needed + count.saturating_sub(1) <= rows);
    let mut y = top;
    for field in details.fields.iter().skip(info.top) {
        if y >= end {
            break;
        }
        text(
            frame,
            Rect::new(body.x + 2, y, label_width.min(inner), 1),
            Line::from(clipped(
                tr(locale, field.en, field.vi),
                label_width as usize,
            )),
            fg(theme.muted),
        );
        if stacked {
            y += 1;
            if y >= end {
                break;
            }
        }
        let height = value_rows(field).min(end - y);
        let lines: Vec<Line> = wrap_value(&safe(&field.value), value_width as usize)
            .into_iter()
            .map(Line::from)
            .collect();
        frame.render_widget(
            Paragraph::new(lines).style(fg(theme.text)),
            Rect::new(body.x + value_x, y, value_width, height),
        );
        y += height + gap;
    }
    rows.max(1) as usize
}

/// A value broken into rows of `width` cells: after a space or a path
/// separator (`\\`, `/`), so a path breaks between folder names instead of
/// mid-name; only a part longer than a row splits between graphemes.
fn wrap_value(value: &str, width: usize) -> Vec<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let width = width.max(1);
    let mut parts: Vec<String> = Vec::new();
    let mut part = String::new();
    for grapheme in value.graphemes(true) {
        part.push_str(grapheme);
        if matches!(grapheme, " " | "\\" | "/") {
            parts.push(std::mem::take(&mut part));
        }
    }
    if !part.is_empty() {
        parts.push(part);
    }
    let cells = |text: &str| Line::from(text).width();
    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    for part in parts {
        if !row.is_empty() && cells(&row) + cells(&part) > width {
            rows.push(std::mem::take(&mut row).trim_end().to_string());
        }
        if cells(&part) > width {
            for grapheme in part.graphemes(true) {
                if cells(&row) + cells(grapheme) > width && !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                row.push_str(grapheme);
            }
        } else {
            row.push_str(&part);
        }
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row.trim_end().to_string());
    }
    rows
}

fn row(area: Rect, offset: u16, height: u16) -> Rect {
    Rect::new(
        area.x + 2,
        area.y + offset,
        area.width.saturating_sub(4),
        height.min(area.height.saturating_sub(offset)),
    )
}
/// A Keyboard guide line: section titles (upper case) stand out as
/// headings, key names are drawn as keys, the rest as text.
fn help_line(line: String, theme: Theme) -> Line<'static> {
    let letters = line.chars().filter(|c| c.is_alphabetic());
    let heading = line.chars().any(char::is_alphabetic)
        && line.split(" — ").next().is_some_and(|title| {
            title
                .chars()
                .filter(|c| c.is_alphabetic())
                .all(char::is_uppercase)
        })
        && letters.take(3).count() == 3;
    if heading {
        return Line::styled(line, bold(theme.accent));
    }
    let mut spans = Vec::new();
    let mut plain = String::new();
    for (index, word) in line.split(' ').enumerate() {
        if index > 0 {
            plain.push(' ');
        }
        let bare = word.trim_end_matches([',', ';', '.', ':']);
        let is_key = matches!(
            bare,
            "Esc" | "Enter" | "Tab" | "Space" | "Home" | "End" | "PgUp" | "PgDn" | "Delete"
        ) || bare.split_once('+').is_some_and(|(modifier, rest)| {
            matches!(modifier, "Ctrl" | "Alt" | "Shift") && !rest.is_empty()
        }) || (bare.len() >= 2
            && bare.len() <= 3
            && bare.starts_with('F')
            && bare[1..].chars().all(|c| c.is_ascii_digit()));
        if is_key {
            if !plain.is_empty() {
                spans.push(Span::raw(std::mem::take(&mut plain)));
            }
            spans.push(Span::styled(bare.to_string(), bold(theme.key)));
            plain.push_str(&word[bare.len()..]);
        } else {
            plain.push_str(word);
        }
    }
    if !plain.is_empty() {
        spans.push(Span::raw(plain));
    }
    Line::from(spans)
}

/// Splits "Enter  Apply" into ("Enter", "Apply") when the label starts
/// with a key name, so buttons can draw the key as a cap.
fn key_split(label: &str) -> Option<(&str, &str)> {
    let trimmed = label.trim();
    let (key, rest) = trimmed.split_once(' ')?;
    let rest = rest.trim();
    let is_key = matches!(key, "Enter" | "Esc" | "Tab" | "Space" | "Del")
        || key
            .split_once('+')
            .is_some_and(|(modifier, _)| matches!(modifier, "Ctrl" | "Alt" | "Shift"))
        || (key.len() <= 3 && key.starts_with('F') && key[1..].parse::<u8>().is_ok())
        || (key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()));
    (is_key && !rest.is_empty()).then_some((key, rest))
}

/// A one-row button. A leading key name ("Enter  Apply") is drawn as a
/// cap in the button's tone, the action after it; primary buttons are
/// filled with the accent.
fn button(frame: &mut Frame<'_>, rect: Rect, label: &str, theme: Theme, primary: bool) {
    let (cap, body) = if primary {
        (
            bold(theme.canvas).bg(theme.text),
            bold(theme.canvas).bg(theme.accent),
        )
    } else {
        (
            bold(theme.canvas).bg(theme.muted),
            bold(theme.text).bg(theme.raised),
        )
    };
    // The text stays exactly the label; only the key part is drawn as a
    // cap (with the label's own padding before it and one space after).
    let line = match key_split(label) {
        Some((key, _)) => {
            let end = label.find(key).map_or(0, |at| at + key.len());
            let cap_end = (end + 1).min(label.len());
            Line::from(vec![
                Span::styled(label[..cap_end].to_owned(), cap),
                Span::styled(label[cap_end..].to_owned(), body),
            ])
        }
        None => Line::from(Span::styled(label.to_owned(), body)),
    };
    frame.render_widget(
        Paragraph::new(fit_line(line, rect.width as usize)).style(body),
        rect,
    );
}

#[derive(Clone, Copy)]
enum Tone {
    Primary,
    Danger,
    Neutral,
}

/// A confirmation button: rounded and three rows tall when there is room.
/// The focused one is filled; the others are outlined in their tone, so the
/// safe and the destructive choice read differently before focus moves.
fn choice_button(
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    focused: bool,
    tone: Tone,
    theme: Theme,
) {
    let color = match tone {
        Tone::Primary => theme.accent,
        Tone::Danger => theme.warm,
        Tone::Neutral => theme.secondary,
    };
    // Unfocused buttons are outlined on the dialog's own background.
    let (fill, ink) = if focused {
        (color, theme.canvas)
    } else {
        (theme.panel, color)
    };
    // "S  Save": the key is a cap inverted against the button's fill.
    let cap = if focused {
        bold(theme.canvas).bg(theme.text)
    } else {
        bold(theme.canvas).bg(color)
    };
    let label_line = |width: u16| {
        let line = match key_split(label) {
            Some((key, action))
                // " key " and " action" with one blank before the frame.
                if width as usize >= Line::from(key).width() + Line::from(action).width() + 5 =>
            {
                Line::from(vec![
                    Span::styled(format!(" {key} "), cap),
                    Span::styled(format!(" {action}"), bold(ink).bg(fill)),
                ])
            }
            // One blank cell on each side keeps a clipped label off the
            // button's frame.
            _ => Line::from(clipped(
                label,
                if width > 4 { width - 2 } else { width } as usize,
            )),
        };
        line.alignment(ratatui::layout::Alignment::Center)
    };
    if rect.height >= 3 {
        let block = Block::default()
            .borders(ratatui::widgets::Borders::ALL)
            .border_type(if focused {
                ratatui::widgets::BorderType::Thick
            } else {
                ratatui::widgets::BorderType::Rounded
            })
            .border_style(fg(if focused { color } else { theme.line }).bg(theme.panel))
            .style(Style::default().bg(fill));
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        text(frame, inner, label_line(inner.width), bold(ink).bg(fill));
    } else {
        text(frame, rect, label_line(rect.width), bold(ink).bg(fill));
    }
}

pub fn draw(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme) -> bool {
    let locale = app.config.language;
    let active = app.active;
    // F2 shows why an action is unavailable; computed before borrowing hits.
    let unavailable: Vec<(&'static str, &'static str)> = crate::commands::COMMANDS
        .iter()
        .filter_map(|c| app.unavailable(c.id).map(|reason| (c.id, reason)))
        .collect();
    // What closing several tabs is about, read before borrowing hits.
    let menu_rows = match &app.modal {
        Some(Modal::TabMenu(menu)) => app.tab_menu_rows(menu.tab),
        _ => None,
    };
    let closing_names = match &app.modal {
        Some(Modal::Confirm {
            action: Action::CloseMany(many),
            ..
        }) => app.unsaved_names(many),
        _ => Vec::new(),
    };
    let hits = &mut app.hits;
    match app.modal.as_mut() {
        Some(Modal::TabMenu(menu)) => {
            if let Some(rows) = menu_rows {
                let index = app.tabs.iter().position(|t| t.id == menu.tab);
                let title = index.map_or_else(String::new, |i| app.tabs[i].title(locale));
                let strip = hits
                    .tabs
                    .iter()
                    .find(|(_, i)| Some(*i) == index)
                    .map(|(rect, _)| (rect.x, rect.y));
                let at = menu.at.or(strip);
                tab_menu(frame, (*menu, at), &rows, &title, area, theme, locale, hits);
            }
        }
        Some(Modal::FindFiles(form)) => {
            find_files_dialog(frame, form, area, theme, locale, hits);
        }
        Some(Modal::Search(search)) => {
            let body = surface(
                frame,
                area,
                100,
                26,
                tr(
                    locale,
                    if area.width < 72 {
                        "FIND / REPLACE"
                    } else {
                        "FIND / REPLACE · Ctrl+F / Ctrl+H"
                    },
                    if area.width < 72 {
                        "TÌM / THAY THẾ"
                    } else {
                        "TÌM / THAY THẾ · Ctrl+F / Ctrl+H"
                    },
                ),
                theme,
                hits,
            );
            let compact = body.height < 18 || body.width < 72;
            let tight = body.height < 7;
            let query_y = if compact { 0 } else { 3 };
            if !compact {
                // Clickable option toggles; Alt+C / Alt+W / Alt+R are the
                // keyboard path.
                let toggles = [
                    (
                        !search.options.ignore_case,
                        tr(locale, "Match case · Alt+C", "Phân biệt hoa thường · Alt+C"),
                        "search-case",
                    ),
                    (
                        search.options.whole_word,
                        tr(locale, "Whole word · Alt+W", "Khớp cả từ · Alt+W"),
                        "search-word",
                    ),
                    (
                        search.options.regex,
                        tr(locale, "Regex · Alt+R", "Regex · Alt+R"),
                        "search-regex",
                    ),
                ];
                // Same left margin as the other panel rows.
                let line = row(body, 0, 1);
                let mut x = line.x;
                // The keys are in the hint row too: drop them before any
                // option name is cut.
                let with_keys: usize = toggles
                    .iter()
                    .map(|(_, label, _)| Line::from(*label).width() + 7)
                    .sum();
                let keys = with_keys <= line.width as usize + 3;
                for (on, label, action) in toggles {
                    let label = if keys {
                        label
                    } else {
                        label.split(" · ").next().unwrap_or(label)
                    };
                    let label = format!("{} {label}", if on { "[x]" } else { "[ ]" });
                    let width = (Line::from(label.as_str()).width() as u16)
                        .min(line.right().saturating_sub(x));
                    let rect = Rect::new(x, line.y, width, 1);
                    text(
                        frame,
                        rect,
                        Line::from(label),
                        if on {
                            fg(theme.accent)
                        } else {
                            fg(theme.muted)
                        },
                    );
                    hits.modal_actions.push((rect, action));
                    x = x.saturating_add(width + 3).min(line.right());
                }
                text(
                    frame,
                    row(body, 2, 1),
                    Line::from(tr(locale, "Find", "Tìm kiếm")),
                    bold(theme.accent),
                );
            }
            for (index, offset, action) in [
                (0, query_y, "search-query"),
                (
                    1,
                    if tight {
                        1
                    } else if compact {
                        2
                    } else {
                        6
                    },
                    "search-replacement",
                ),
            ] {
                if index == 1 && !compact {
                    text(
                        frame,
                        row(body, 5, 1),
                        Line::from(tr(
                            locale,
                            "Replace with · empty text deletes the match",
                            "Thay bằng · để trống để xóa kết quả khớp",
                        )),
                        bold(theme.warm),
                    );
                }
                let rect = row(body, offset, 1);
                let prefix = if compact {
                    if index == 0 { "F › " } else { "R › " }
                } else {
                    "› "
                };
                let prefix_width = Line::from(prefix).width() as u16;
                let (value, caret) =
                    search.field(index, rect.width.saturating_sub(prefix_width + 2) as usize);
                text(
                    frame,
                    rect,
                    Line::from(vec![
                        Span::raw(prefix),
                        Span::styled(
                            value,
                            fg(theme.text).bg(
                                if search.focus == index && search.field_selected(index) {
                                    theme.line
                                } else {
                                    theme.raised
                                },
                            ),
                        ),
                    ]),
                    fg(if search.focus == index {
                        theme.text
                    } else {
                        theme.muted
                    })
                    .bg(theme.raised),
                );
                if !search.replacing() {
                    hits.modal_actions.push((rect, action));
                }
                if search.focus == index && !search.replacing() && rect.height > 0 && rect.width > 3
                {
                    frame.set_cursor_position((
                        rect.x + (caret as u16 + prefix_width).min(rect.width - 1),
                        rect.y,
                    ));
                }
            }
            let status_y = if tight {
                2
            } else if compact {
                3
            } else {
                8
            };
            let status = if let Some(error) = &search.error {
                locale.message(error)
            } else if search.replacing() {
                tr(
                    locale,
                    "Replacing… Esc cancels before apply",
                    "Đang thay thế… Esc hủy trước khi áp dụng",
                )
                .into()
            } else if search.busy() {
                tr(locale, "Searching…", "Đang tìm kiếm…").into()
            } else if search.query.is_empty() {
                tr(locale, "Type the text to find", "Nhập nội dung cần tìm").into()
            } else if search.total == 0 {
                no_matches(locale, &search.query, search.options)
            } else if locale == Locale::Vi {
                format!(
                    "Kết quả {} / {}",
                    search.offset + search.selected + 1,
                    search.total
                )
            } else {
                format!(
                    "Match {} / {}",
                    search.offset + search.selected + 1,
                    search.total
                )
            };
            text(
                frame,
                row(body, status_y, 1),
                Line::from(clipped(&status, body.width.saturating_sub(4) as usize)),
                bold(if search.error.is_some() {
                    theme.warm
                } else {
                    theme.secondary
                }),
            );
            if !compact {
                let note = if app.tabs[active].document.readonly {
                    tr(
                        locale,
                        "Read-only document · replacement is disabled",
                        "Tài liệu chỉ đọc · không thể thay thế",
                    )
                    .into()
                } else if let Some(count) = search.replaced {
                    if locale == Locale::Vi {
                        format!("Đã thay {count} kết quả · Ctrl+Z hoàn tác sau khi đóng")
                    } else {
                        format!("Replaced {count} matches · Ctrl+Z undoes after closing")
                    }
                } else if search.query.is_empty() {
                    // Nothing to preview until there is a query.
                    String::new()
                } else {
                    format!(
                        "{} → {}",
                        clipped(&search.query, 30),
                        if search.replacement.is_empty() {
                            tr(locale, "(empty: delete)", "(trống: xóa)").to_owned()
                        } else {
                            clipped(&search.replacement, 42)
                        }
                    )
                };
                text(
                    frame,
                    row(body, status_y + 1, 1),
                    Line::from(clipped(&note, body.width.saturating_sub(4) as usize)),
                    fg(theme.warm),
                );
            }
            let list_y = status_y + if compact { 1 } else { 3 };
            let list = row(
                body,
                list_y,
                body.height
                    .saturating_sub(list_y + if compact { 3 } else { 4 }),
            );
            search.list = list;
            search.height = list.height.max(1) as usize;
            for (row_index, found) in search
                .entries
                .iter()
                .skip(search.top())
                .take(list.height as usize)
                .enumerate()
            {
                let chosen = search.top() + row_index == search.selected;
                let focused = chosen && search.focus == 2;
                let base = fg(if focused {
                    theme.canvas
                } else if chosen {
                    theme.text
                } else {
                    theme.muted
                })
                .bg(if focused {
                    theme.accent
                } else if chosen {
                    theme.raised
                } else {
                    theme.panel
                });
                // Line number, context, and the match itself in bold accent
                // (the brackets stay as a plain-text cue for NO_COLOR).
                let preview = &found.preview;
                let at = found.highlight.clone();
                let ok = at.end < preview.len()
                    && preview.is_char_boundary(at.start)
                    && preview.is_char_boundary(at.end);
                let mut spans = vec![
                    Span::raw(format!("{} ", if chosen { "›" } else { " " })),
                    Span::styled(
                        format!("{:>5}  ", found.line + 1),
                        if focused { base } else { base.fg(theme.faint) },
                    ),
                ];
                if ok {
                    let mark = if focused {
                        Style::default()
                            .fg(theme.text)
                            .bg(theme.line)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        base.fg(theme.warm).add_modifier(Modifier::BOLD)
                    };
                    // Room after "› 12345  ": the match stays in view with
                    // some text before it; cut ends show "…".
                    let room = (list.width as usize).saturating_sub(9);
                    let (before, matched, after) = fit_preview(
                        &preview[..at.start],
                        &preview[at.clone()],
                        &preview[at.end..],
                        room,
                    );
                    spans.push(Span::raw(before));
                    spans.push(Span::styled(matched, mark));
                    spans.push(Span::raw(after));
                } else {
                    spans.push(Span::raw(clipped(
                        &safe(preview),
                        (list.width as usize).saturating_sub(9),
                    )));
                }
                text(
                    frame,
                    Rect::new(list.x, list.y + row_index as u16, list.width, 1),
                    Line::from(spans),
                    base,
                );
            }
            let mut x = body.x + 2;
            let actions = [
                (" < Prev ", " < Trước ", "search-previous", search.ready()),
                (" Next > ", " Sau > ", "search-next", search.ready()),
                (" Go ", " Về kết quả ", "search-go", search.ready()),
                (
                    " Replace ",
                    " Thay ",
                    "search-replace",
                    search.ready() && !app.tabs[active].document.readonly,
                ),
                (
                    " Replace all ",
                    " Thay tất cả ",
                    "search-all",
                    search.ready() && !app.tabs[active].document.readonly,
                ),
            ];
            // Keep the focused button visible even when the row cannot fit
            // all actions. Tab/Shift+Tab can reach every action at 30x9.
            let first = if compact && search.focus >= 3 {
                search.focus - 3
            } else {
                0
            };
            for (index, (en, vi, action, enabled)) in actions.into_iter().enumerate().skip(first) {
                let label = tr(locale, en, vi);
                let width = Line::from(label).width() as u16;
                if x + width > body.right() {
                    break;
                }
                let rect = Rect::new(
                    x,
                    body.bottom().saturating_sub(if compact { 2 } else { 3 }),
                    width,
                    1,
                );
                button(
                    frame,
                    rect,
                    label,
                    theme,
                    enabled && search.focus == index + 3,
                );
                if !enabled {
                    text(
                        frame,
                        rect,
                        Line::from(label),
                        fg(theme.faint).bg(theme.panel).add_modifier(
                            if search.focus == index + 3 {
                                Modifier::UNDERLINED
                            } else {
                                Modifier::empty()
                            },
                        ),
                    );
                }
                if enabled {
                    hits.modal_actions.push((rect, action));
                }
                x += width + 1;
            }
            if !compact {
                // Drop "/ Shift+Tab" before the line would lose Esc at its end.
                let full = tr(
                    locale,
                    "Tab / Shift+Tab Focus · Enter Act · F3 Next · ^R Replace · Alt+A All · Esc Close",
                    "Tab / Shift+Tab Chọn · Enter Chạy · F3 Sau · ^R Thay · Alt+A Tất cả · Esc Đóng",
                );
                let hint = if Line::from(full).width() <= body.width.saturating_sub(4) as usize {
                    full
                } else {
                    tr(
                        locale,
                        "Tab Focus · Enter Act · F3 Next · ^R Replace · Alt+A All · Esc Close",
                        "Tab Chọn · Enter Chạy · F3 Sau · ^R Thay · Alt+A Tất cả · Esc Đóng",
                    )
                };
                text(
                    frame,
                    row(body, body.height - 1, 1),
                    Line::from(hint),
                    fg(theme.muted),
                );
            } else {
                text(
                    frame,
                    row(body, body.height.saturating_sub(1), 1),
                    Line::from("Tab Enter Alt+A Esc"),
                    fg(theme.muted),
                );
            }
        }
        Some(Modal::Confirm {
            action,
            message,
            selected,
            choices,
        }) => {
            let vi = locale == Locale::Vi;
            let target = match action {
                Action::CloseTab(index) => *index,
                _ => active,
            };
            let name = app
                .tabs
                .get(target)
                .map(|t| t.title(locale))
                .unwrap_or_default();
            let unsaved: Vec<String> = app
                .tabs
                .iter()
                .filter(|t| t.review_source.is_none() && t.document.is_dirty())
                .map(|t| t.title(locale))
                .collect();
            let can_save = choices.contains(&Choice::Save);
            let untitled = app
                .tabs
                .get(target)
                .is_some_and(|t| t.document.path.is_none());
            let answering = app.tabs.get(target).is_some_and(|t| t.ai_running());
            // Title, question, detail line and explanation for each action.
            let (title, question, detail, explain) = match action {
                Action::Close | Action::CloseTab(_) if answering => (
                    tr(locale, "AI IS ANSWERING", "AI ĐANG TRẢ LỜI"),
                    if vi {
                        format!("Đóng “{name}”?")
                    } else {
                        format!("Close “{name}”?")
                    },
                    String::new(),
                    tr(
                        locale,
                        "The answer stops and what has arrived is lost. To keep it, cancel, wait until it is done, then save it.",
                        "Câu trả lời sẽ dừng và phần đã nhận sẽ mất. Muốn giữ thì hủy, chờ AI trả lời xong rồi lưu.",
                    ),
                ),
                Action::Close | Action::CloseTab(_) => (
                    tr(locale, "UNSAVED CHANGES", "CHƯA LƯU THAY ĐỔI"),
                    if vi {
                        format!("Lưu thay đổi trong “{name}”?")
                    } else {
                        format!("Save changes to “{name}”?")
                    },
                    String::new(),
                    tr(
                        locale,
                        "If you don't save, your changes in this tab are lost. The file on disk stays as it was.",
                        "Nếu không lưu, thay đổi trong thẻ này sẽ mất. File trên đĩa giữ nguyên.",
                    ),
                ),
                Action::CloseMany(many) => (
                    tr(locale, "UNSAVED CHANGES", "CHƯA LƯU THAY ĐỔI"),
                    close_question(many, locale),
                    format!(
                        "{} {}:",
                        closing_names.len(),
                        tr(locale, "unsaved", "thẻ chưa lưu")
                    ),
                    match (choices.contains(&Choice::Keep), can_save) {
                        (true, _) => tr(
                            locale,
                            "“Keep open” closes only saved tabs. “Don't save” closes all and loses the changes.",
                            "“Giữ lại” chỉ đóng thẻ đã lưu. “Không lưu” đóng hết và mất thay đổi.",
                        ),
                        (false, true) => tr(
                            locale,
                            "“Don't save” closes them and loses the changes.",
                            "“Không lưu” đóng hết và mất thay đổi.",
                        ),
                        (false, false) => tr(
                            locale,
                            "“Don't save” closes them and loses the changes. To keep them, cancel and save each one.",
                            "“Không lưu” đóng hết và mất thay đổi. Muốn giữ thì hủy rồi lưu từng thẻ.",
                        ),
                    },
                ),
                Action::Quit => (
                    tr(locale, "QUIT", "THOÁT"),
                    tr(
                        locale,
                        "Save changes before quitting?",
                        "Lưu thay đổi trước khi thoát?",
                    )
                    .to_string(),
                    format!(
                        "{} {}: {}",
                        unsaved.len(),
                        tr(locale, "unsaved", "thẻ chưa lưu"),
                        unsaved.join(" · ")
                    ),
                    if can_save {
                        tr(
                            locale,
                            "“Save all & quit” writes each file in turn, then quits. Files on disk change only when saved.",
                            "“Lưu hết & thoát” ghi lần lượt từng file rồi thoát. File trên đĩa chỉ thay đổi khi được lưu.",
                        )
                    } else {
                        tr(
                            locale,
                            "Untitled tabs need Save As first: cancel, save them, then quit.",
                            "Thẻ chưa đặt tên cần Lưu thành trước: hủy, lưu rồi thoát.",
                        )
                    },
                ),
                Action::Reload => (
                    tr(locale, "RELOAD", "TẢI LẠI"),
                    if vi {
                        format!("Tải lại “{name}” từ đĩa?")
                    } else {
                        format!("Reload “{name}” from disk?")
                    },
                    String::new(),
                    tr(
                        locale,
                        "This tab's unsaved edits and Undo history are discarded.",
                        "Thay đổi chưa lưu và lịch sử hoàn tác của thẻ này sẽ bị bỏ.",
                    ),
                ),
                Action::ReopenWith(_) => (
                    tr(locale, "ENCODING", "MÃ HÓA"),
                    message.clone(),
                    name.to_string(),
                    tr(
                        locale,
                        "The file is read again from disk with the chosen encoding.",
                        "File được đọc lại từ đĩa bằng mã hóa đã chọn.",
                    ),
                ),
                Action::SaveUtf8 => (
                    tr(locale, "ENCODING", "MÃ HÓA"),
                    message.clone(),
                    name.to_string(),
                    tr(
                        locale,
                        "The file on disk is unchanged. UTF-8 holds every character; Esc keeps editing.",
                        "File trên đĩa chưa đổi. UTF-8 chứa được mọi ký tự; Esc để sửa tiếp.",
                    ),
                ),
                Action::OpenLarge { path, .. } => (
                    tr(locale, "LARGE FILE", "FILE LỚN"),
                    tr(
                        locale,
                        "Open this large file?",
                        "Mở file dung lượng lớn này?",
                    )
                    .to_string(),
                    crate::paths::text(path),
                    message.split(" V ").next().unwrap_or(message),
                ),
            };
            // Four buttons need a wider dialog; the answers about several
            // tabs take two rows where their labels do not fit in one.
            let dialog_width = if choices.len() > 3 { 90 } else { 72 };
            let labels: Vec<_> = choices
                .iter()
                .map(|choice| confirm_label(*choice, action, untitled, locale))
                .collect();
            let label_cells: usize = labels.iter().map(|l| Line::from(l.1).width() + 5).sum();
            let two_rows = matches!(action, Action::CloseMany(_))
                && labels.len() > 2
                && label_cells > area.width.saturating_sub(4).min(dialog_width) as usize - 5;
            // Tall enough for the text, the buttons and the hints, no more.
            let text_width = area
                .width
                .saturating_sub(4)
                .min(dialog_width)
                .saturating_sub(6)
                .max(1);
            // The unsaved tabs a bulk close asks about, named in full rows.
            let names = name_rows(&closing_names, text_width as usize, 3, locale);
            let wanted = 2 // borders
                + 1 // top padding
                + 2 // question and the gap below it
                + u16::from(!detail.is_empty())
                + names.len() as u16
                + u16::from(!names.is_empty())
                + word_rows(explain, text_width)
                + 1 // gap above the buttons
                + 3 // buttons
                + 1; // key hints
            let body = surface_toned(frame, area, dialog_width, wanted, title, theme, hits, true);
            // Bottom up: key hints, buttons, then the text in what is left,
            // so the text can never run under the buttons.
            let footer = u16::from(body.height >= 9);
            let button_height = if body.height >= 7 && !two_rows { 3 } else { 1 };
            let buttons_y = body
                .bottom()
                .saturating_sub(footer + button_height + u16::from(two_rows));
            let text_end = buttons_y.saturating_sub(u16::from(body.height >= 9));
            let width = body.width.saturating_sub(4);
            // A top padding row only when the dialog got its full height.
            let mut y = body.y + u16::from(body.height + 2 >= wanted);
            let line = |frame: &mut Frame<'_>, y: &mut u16, rows: u16, content: Paragraph<'_>| {
                let rows = rows.min(text_end.saturating_sub(*y));
                if rows > 0 {
                    frame.render_widget(content, Rect::new(body.x + 2, *y, width, rows));
                    *y += rows;
                }
            };
            line(
                frame,
                &mut y,
                1,
                Paragraph::new(Line::from(vec![
                    Span::styled(" ! ", bold(theme.canvas).bg(theme.warm)),
                    Span::raw("  "),
                    Span::styled(
                        clipped(&question, width.saturating_sub(5) as usize),
                        bold(theme.text),
                    ),
                ])),
            );
            if body.height >= 9 {
                y += 1;
            }
            if !detail.is_empty() {
                line(
                    frame,
                    &mut y,
                    1,
                    Paragraph::new(clipped(&safe(&detail), width as usize))
                        .style(fg(theme.secondary)),
                );
            }
            for names in &names {
                line(
                    frame,
                    &mut y,
                    1,
                    Paragraph::new(names.clone()).style(bold(theme.warm)),
                );
            }
            if !names.is_empty() && body.height >= 9 {
                y += 1;
            }
            let explain_rows = word_rows(explain, width);
            line(
                frame,
                &mut y,
                explain_rows,
                Paragraph::new(explain)
                    .style(fg(theme.muted))
                    .wrap(Wrap { trim: true }),
            );
            let count = choices.len().max(1) as u16;
            let gap = if width >= count * if count > 3 { 16 } else { 12 } {
                2
            } else {
                1
            };
            let widths = if two_rows {
                let (top, bottom) = labels.split_at(2);
                [top, bottom]
                    .iter()
                    .flat_map(|row| button_widths(row, width + 2, gap, false))
                    .collect()
            } else {
                button_widths(&labels, width, gap, button_height >= 3)
            };
            // Two rows of short buttons use the margin too.
            let left = body.x + if two_rows { 1 } else { 2 };
            let mut x = left;
            for (index, choice) in choices.iter().enumerate() {
                let w = widths[index];
                let second = two_rows && index >= 2;
                if second && index == 2 {
                    x = left;
                }
                let rect = Rect::new(x, buttons_y + u16::from(second), w, button_height);
                x += w + gap;
                let (key, label, id) = labels[index];
                let inner = w.saturating_sub(if button_height >= 3 { 2 } else { 0 }) as usize;
                let full = format!("{key}  {label}");
                let shown = if Line::from(full.as_str()).width() + 2 <= inner {
                    full
                } else {
                    label.to_string()
                };
                let tone = match choice {
                    Choice::Save | Choice::View | Choice::Keep => Tone::Primary,
                    Choice::Accept if matches!(action, Action::OpenLarge { .. }) => Tone::Neutral,
                    Choice::Accept if matches!(action, Action::SaveUtf8) => Tone::Primary,
                    Choice::Accept => Tone::Danger,
                    Choice::Cancel => Tone::Neutral,
                };
                choice_button(frame, rect, &shown, *selected == index, tone, theme);
                hits.modal_actions.push((rect, id));
            }
            if footer == 1 {
                // The same keys the buttons show.
                let accept = match action {
                    Action::Close | Action::CloseTab(_) => {
                        tr(locale, "D don't save", "D không lưu")
                    }
                    Action::CloseMany(_) if choices.contains(&Choice::Keep) => {
                        tr(locale, "K keep · D don't save", "K giữ lại · D không lưu")
                    }
                    Action::CloseMany(_) => tr(locale, "D don't save", "D không lưu"),
                    Action::Quit => tr(locale, "D discard", "D bỏ"),
                    Action::OpenLarge { .. } => tr(locale, "V view · Y open", "V xem · Y mở"),
                    Action::Reload | Action::ReopenWith(_) | Action::SaveUtf8 => {
                        tr(locale, "Y confirm", "Y xác nhận")
                    }
                };
                let keys = format!(
                    "{} · {}",
                    if can_save {
                        format!("{} · {accept}", tr(locale, "S save", "S lưu"))
                    } else {
                        accept.to_string()
                    },
                    tr(locale, "Esc cancel", "Esc hủy"),
                );
                let hint = format!(
                    "{}{keys}",
                    tr(
                        locale,
                        "Tab / ← → move · Enter choose · ",
                        "Tab / ← → chọn · Enter thực hiện · "
                    ),
                );
                // The keys of the answers come before how to move.
                let hint = if Line::from(hint.as_str()).width() <= width as usize {
                    hint
                } else {
                    keys
                };
                text(
                    frame,
                    row(body, body.height - 1, 1),
                    Line::from(clipped(&hint, width as usize)),
                    fg(theme.faint),
                );
            }
        }
        Some(Modal::Input { kind, value }) => {
            let command = matches!(kind, crate::app::InputKind::Command);
            let (en, vi) = kind.title();
            let body = surface(
                frame,
                area,
                88,
                if command { 24 } else { 12 },
                tr(locale, en, vi),
                theme,
                hits,
            );
            text(
                frame,
                row(body, 0, 1),
                Line::from(locale.tr(kind.label()).into_owned()),
                bold(theme.text),
            );
            let field = row(body, if body.height >= 8 { 2 } else { 1 }, 1);
            let tail = input_tail(value, field.width.saturating_sub(3) as usize);
            text(
                frame,
                field,
                Line::from(format!("› {tail}│")),
                fg(theme.text).bg(theme.raised),
            );
            if field.width > 3 {
                frame.set_cursor_position((
                    field.x + (Line::from(tail.as_str()).width() as u16 + 2).min(field.width - 1),
                    field.y,
                ));
            }
            if command && body.height >= 8 {
                let suggestions = crate::commands::suggestions(value, locale);
                let height = body.height.saturating_sub(8) as usize;
                let top = app.palette_index.saturating_sub(height.saturating_sub(1));
                // The name column fits the longest matching name (16 to 24
                // cells, at most half the row) so descriptions line up.
                let names = suggestions
                    .iter()
                    .map(|c| Line::from(c.id).width())
                    .max()
                    .unwrap_or(0)
                    .clamp(16, 24)
                    .min((body.width as usize / 2).max(16));
                for (index, command) in suggestions.iter().enumerate().skip(top).take(height) {
                    let rect = row(body, 5 + (index - top) as u16, 1);
                    let reason = unavailable
                        .iter()
                        .find(|(id, _)| *id == command.id)
                        .map(|(_, reason)| *reason);
                    // Name, description, then its keys right-aligned in their
                    // own colour so they do not run into the description.
                    let selected = index == app.palette_index;
                    let base = fg(if selected { theme.canvas } else { theme.text })
                        .bg(if selected { theme.accent } else { theme.panel });
                    let text_only = if locale == Locale::Vi {
                        command.vi
                    } else {
                        command.en
                    };
                    let width = rect.width as usize;
                    let described = format!(
                        "{:<names$} {text_only}{}",
                        command.id,
                        reason.map_or(String::new(), |r| format!(" — {}", locale.tr(r)))
                    );
                    // As many bindings as fit beside the description; the
                    // primary key always comes first.
                    let room = width.saturating_sub(Line::from(described.as_str()).width() + 3);
                    let mut keys = String::new();
                    for binding in crate::keymap::bindings(command) {
                        let next = if keys.is_empty() {
                            binding.label.to_string()
                        } else {
                            format!("{keys} / {}", binding.label)
                        };
                        let next_width = Line::from(next.as_str()).width();
                        // The primary key stays when the row can still show
                        // the name and some of the description beside it;
                        // the description is shortened to make room.
                        let primary = keys.is_empty() && names + next_width + 14 <= width;
                        if next_width > room && !primary {
                            break;
                        }
                        keys = next;
                    }
                    let key_width = Line::from(keys.as_str()).width();
                    let line = if key_width > 0 && key_width + 3 <= width {
                        let described = clipped(&described, width - key_width - 3);
                        let gap = width - Line::from(described.as_str()).width() - key_width;
                        Line::from(vec![
                            Span::raw(described),
                            Span::raw(" ".repeat(gap)),
                            Span::styled(
                                keys,
                                if selected {
                                    base.add_modifier(Modifier::BOLD)
                                } else {
                                    base.fg(theme.secondary).add_modifier(Modifier::BOLD)
                                },
                            ),
                        ])
                    } else {
                        // Narrow: keep the previous single line with keys.
                        let label = format!(
                            "{:<names$} {}{}",
                            command.id,
                            crate::commands::description(command, locale),
                            reason.map_or(String::new(), |r| format!(" — {}", locale.tr(r)))
                        );
                        Line::from(clipped(&label, width))
                    };
                    text(frame, rect, line, base);
                    hits.commands.push((rect, command.id));
                }
            } else if body.height >= 10 {
                let hint = row(body, 5, 1);
                text(
                    frame,
                    hint,
                    fit_line(
                        Line::from(
                            if matches!(
                                kind,
                                crate::app::InputKind::SaveAs
                                    | crate::app::InputKind::SaveAsThenClose(_)
                            ) {
                                tr(
                                    locale,
                                    "Enter Save · Ctrl+W last part · Ctrl+U clear · Esc keep working",
                                    "Enter Lưu · Ctrl+W xóa phần cuối · Ctrl+U xóa hết · Esc tiếp tục",
                                )
                            } else {
                                tr(
                                    locale,
                                    "Enter to submit · Esc to keep working",
                                    "Enter để thực hiện · Esc để tiếp tục làm việc",
                                )
                            },
                        ),
                        hint.width as usize,
                    ),
                    fg(theme.muted),
                );
            }
            // Primary action first, as in every dialog.
            let y = body.bottom().saturating_sub(2);
            let submit = Rect::new(body.x + 2, y, 20.min(body.width / 2), 1);
            let cancel = Rect::new(
                submit.right() + 2,
                y,
                body.width.saturating_sub(submit.width + 6).min(14),
                1,
            );
            button(
                frame,
                submit,
                tr(locale, " Enter Submit ", " Enter Thực hiện "),
                theme,
                true,
            );
            button(
                frame,
                cancel,
                tr(locale, " Esc Cancel ", " Esc Hủy "),
                theme,
                false,
            );
            hits.modal_actions.push((cancel, "cancel"));
            hits.modal_actions.push((submit, "input-submit"));
        }
        Some(Modal::Help) => {
            let body = surface(
                frame,
                area,
                92,
                34,
                tr(locale, "KEYBOARD GUIDE", "HƯỚNG DẪN PHÍM TẮT"),
                theme,
                hits,
            );
            let content = if locale == Locale::Vi {
                crate::i18n::HELP_VI
            } else {
                crate::app::HELP
            };
            let view = row(body, 0, body.height.saturating_sub(1));
            let lines = crate::keyboard::help_lines(content, view.width as usize);
            app.help_rows = lines.len();
            app.help_height = view.height.max(1) as usize;
            app.help_scroll = app
                .help_scroll
                .min(app.help_rows.saturating_sub(app.help_height));
            frame.render_widget(
                Paragraph::new(
                    lines
                        .into_iter()
                        .skip(app.help_scroll)
                        .take(app.help_height)
                        .map(|line| help_line(line, theme))
                        .collect::<Vec<_>>(),
                )
                .style(fg(theme.text)),
                view,
            );
            text(
                frame,
                row(body, body.height.saturating_sub(1), 1),
                Line::from(tr(
                    locale,
                    "↑↓ PgUp/PgDn · Esc Close",
                    "↑↓ PgUp/PgDn · Esc Đóng",
                )),
                fg(theme.muted),
            );
        }
        Some(Modal::Symbols(picker)) => {
            let rows = picker.symbols.len().clamp(6, 16) as u16;
            let body = surface(
                frame,
                area,
                90,
                8 + rows,
                tr(locale, "GO TO SECTION · Ctrl+R", "ĐI TỚI MỤC · Ctrl+R"),
                theme,
                hits,
            );
            let summary = format!(
                "{} {} · {} {}{}",
                picker.symbols.len(),
                tr(locale, "in this file", "trong file"),
                picker.filtered.len(),
                tr(locale, "matching", "kết quả"),
                if picker.truncated {
                    tr(locale, " · first 2,000,000 lines", " · 2.000.000 dòng đầu")
                } else {
                    ""
                }
            );
            text(
                frame,
                row(body, 0, 1),
                Line::from(summary),
                bold(theme.accent),
            );
            text(
                frame,
                row(body, 1, 1),
                Line::from(format!(
                    "› {}│",
                    input_tail(&picker.query, body.width.saturating_sub(7) as usize)
                )),
                fg(theme.text),
            );
            let list = row(body, 3, body.height.saturating_sub(5));
            picker.list = list;
            picker.height = list.height.max(1) as usize;
            if picker.selected < picker.top {
                picker.top = picker.selected;
            }
            if picker.selected >= picker.top + picker.height {
                picker.top = picker.selected + 1 - picker.height;
            }
            picker.top = picker
                .top
                .min(picker.filtered.len().saturating_sub(picker.height));
            for (offset, &index) in picker
                .filtered
                .iter()
                .skip(picker.top)
                .take(list.height as usize)
                .enumerate()
            {
                let symbol = &picker.symbols[index];
                let chosen = picker.top + offset == picker.selected;
                let style = Style::default()
                    .bg(if chosen { theme.raised } else { theme.panel })
                    .fg(if chosen { theme.text } else { theme.muted });
                let number = format!(" {} ", symbol.line + 1);
                let number_width = (number.len() as u16).min(list.width / 3);
                let y = list.y + offset as u16;
                let indent = "  ".repeat(symbol.level);
                let kind = format!("{:<width$}", symbol.kind, width = picker.kind_width);
                let kind_width = (Line::from(kind.as_str()).width() as u16)
                    .min(list.width.saturating_sub(number_width) / 2);
                text(
                    frame,
                    Rect::new(list.x, y, kind_width, 1),
                    Line::from(clipped(&kind, kind_width as usize)),
                    style.fg(theme.secondary),
                );
                let name_width = list.width.saturating_sub(kind_width + number_width);
                text(
                    frame,
                    Rect::new(list.x + kind_width, y, name_width, 1),
                    Line::from(clipped(
                        &format!("{indent}{}", symbol.name),
                        name_width as usize,
                    )),
                    if chosen {
                        style.add_modifier(Modifier::BOLD)
                    } else {
                        style.fg(theme.text)
                    },
                );
                text(
                    frame,
                    Rect::new(list.x + kind_width + name_width, y, number_width, 1),
                    Line::from(number).alignment(ratatui::layout::Alignment::Right),
                    style.fg(theme.warm),
                );
            }
            if picker.filtered.is_empty() {
                text(
                    frame,
                    list,
                    Line::from(tr(
                        locale,
                        "No matching sections",
                        "Không có kết quả phù hợp",
                    )),
                    fg(theme.muted),
                );
            }
            text(
                frame,
                row(body, body.height.saturating_sub(1), 1),
                Line::from(tr(
                    locale,
                    "Type to filter · ↑↓ choose · Enter go · Esc close",
                    "Gõ để lọc · ↑↓ chọn · Enter đi tới · Esc đóng",
                )),
                fg(theme.muted),
            );
        }
        Some(Modal::PromptVars(vars)) => {
            prompt_vars_dialog(frame, vars, area, theme, locale, hits);
        }
        Some(Modal::PromptInsert(insert)) => {
            prompt_insert_dialog(frame, insert, area, theme, locale, hits);
        }
        Some(Modal::McpSetup(setup)) => {
            mcp_setup_dialog(frame, setup, area, theme, locale, hits);
        }
        Some(Modal::Update(dialog)) => {
            let keeps = app.session_enabled;
            update_dialog(
                frame,
                dialog,
                &app.updates,
                keeps,
                area,
                theme,
                locale,
                hits,
            );
        }
        Some(Modal::PromptTemplates(list)) => {
            prompt_templates_dialog(frame, list, area, theme, locale, hits);
        }
        Some(Modal::SendRows(send)) => {
            send_rows_dialog(frame, send, area, theme, locale, hits);
        }
        Some(Modal::Tabs(manager)) => {
            // Tall enough for every open tab (13 rows at most), not a fixed
            // full-screen box: with a few tabs the list no longer sits above
            // a large empty gap. Sized by all tabs, not the filtered ones, so
            // the dialog keeps its height while the filter is typed.
            let rows = manager.entries.len().clamp(6, 13) as u16;
            let body = surface(
                frame,
                area,
                100,
                16 + rows,
                tr(
                    locale,
                    "OPEN TABS · Ctrl+P / F12",
                    "QUẢN LÝ THẺ · Ctrl+P / F12",
                ),
                theme,
                hits,
            );
            let compact = body.height < 17;
            let dirty = manager
                .entries
                .iter()
                .filter(|e| !e.review && e.dirty)
                .count();
            let summary = format!(
                "{} {} · {} {} · {} {}",
                manager.entries.len(),
                tr(locale, "open", "thẻ mở"),
                dirty,
                tr(locale, "unsaved", "chưa lưu"),
                manager.filtered.len(),
                tr(locale, "matching", "kết quả")
            );
            text(
                frame,
                row(body, 0, 1),
                Line::from(summary),
                bold(theme.accent),
            );
            if !compact {
                text(
                    frame,
                    row(body, 2, 1),
                    Line::from(tr(
                        locale,
                        "Filter by name or path · Ctrl+U clear",
                        "Lọc theo tên hoặc đường dẫn · Ctrl+U xóa lọc",
                    )),
                    fg(theme.muted),
                );
            }
            text(
                frame,
                row(body, if compact { 1 } else { 3 }, 1),
                Line::from(format!(
                    "› {}│",
                    input_tail(&manager.query, body.width.saturating_sub(7) as usize)
                )),
                fg(theme.text),
            );
            let list = row(
                body,
                if compact { 2 } else { 5 },
                body.height.saturating_sub(if compact { 4 } else { 14 }),
            );
            manager.list = list;
            manager.height = list.height.max(1) as usize;
            if manager.selected < manager.top {
                manager.top = manager.selected;
            }
            if manager.selected >= manager.top + manager.height {
                manager.top = manager.selected + 1 - manager.height;
            }
            manager.top = manager
                .top
                .min(manager.filtered.len().saturating_sub(manager.height));
            for (offset, &index) in manager
                .filtered
                .iter()
                .skip(manager.top)
                .take(list.height as usize)
                .enumerate()
            {
                let entry = &manager.entries[index];
                let chosen = manager.top + offset == manager.selected;
                let state = if entry.ai {
                    tr(locale, "AI · READ ONLY", "AI · CHỈ ĐỌC")
                } else if entry.review {
                    "REVIEW"
                } else if entry.readonly {
                    tr(locale, "READ ONLY", "CHỈ ĐỌC")
                } else if entry.dirty {
                    tr(locale, "UNSAVED", "CHƯA LƯU")
                } else if entry.path.is_empty() {
                    tr(locale, "NEW BUFFER", "THẺ TRỐNG")
                } else {
                    tr(locale, "SAVED", "ĐÃ LƯU")
                };
                let title = format!(
                    "{} {:>3} {} {}",
                    if entry.index == active { "●" } else { " " },
                    entry.index + 1,
                    if entry.dirty { "*" } else { " " },
                    entry.title
                );
                let state_width = (Line::from(state).width() as u16 + 2).min(list.width / 3);
                let title_width = list.width.saturating_sub(state_width);
                let style = Style::default()
                    .bg(if chosen { theme.raised } else { theme.panel })
                    .fg(if chosen { theme.text } else { theme.muted });
                let y = list.y + offset as u16;
                text(
                    frame,
                    Rect::new(list.x, y, title_width, 1),
                    // Two blank cells keep a clipped name off the state.
                    Line::from(clipped(&title, title_width.saturating_sub(2) as usize)),
                    style,
                );
                text(
                    frame,
                    Rect::new(list.x + title_width, y, state_width, 1),
                    Line::from(clipped(state, state_width as usize)),
                    style.fg(if entry.dirty {
                        theme.warm
                    } else {
                        theme.secondary
                    }),
                );
            }
            if manager.filtered.is_empty() {
                text(
                    frame,
                    list,
                    Line::from(tr(locale, "No matching tabs", "Không có thẻ phù hợp")),
                    fg(theme.muted),
                );
            }
            if !compact && let Some(index) = manager.filtered.get(manager.selected) {
                let entry = &manager.entries[*index];
                text(
                    frame,
                    row(body, body.height.saturating_sub(8), 1),
                    Line::from(format!(
                        "{} · {} · {} {}",
                        entry.format,
                        crate::file_info::bytes(entry.bytes),
                        entry.lines,
                        tr(
                            locale,
                            if entry.lines == 1 { "line" } else { "lines" },
                            "dòng"
                        )
                    ))
                    .alignment(ratatui::layout::Alignment::Right),
                    bold(theme.warm),
                );
                if let Some(action) = &entry.ai_action {
                    text(
                        frame,
                        row(body, body.height.saturating_sub(7), 1),
                        Line::from(format!(
                            "AI · {} · {}",
                            locale.ai_action(action),
                            tr(
                                locale,
                                "Other tabs remain editable",
                                "Các thẻ khác vẫn chỉnh sửa được"
                            )
                        )),
                        fg(theme.accent),
                    );
                }
                let path = if entry.path.is_empty() {
                    tr(
                        locale,
                        "Blank document · choose Save to create a file",
                        "Thẻ trống · chọn Lưu để tạo file",
                    )
                } else {
                    &entry.path
                };
                frame.render_widget(
                    Paragraph::new(safe(path))
                        .style(fg(theme.secondary))
                        .wrap(Wrap { trim: false }),
                    row(body, body.height.saturating_sub(6), 3),
                );
            }
            let mut x = body.x + 2;
            for (en, vi, action) in [
                ("Switch", "Chuyển", "tabs-switch"),
                ("Save", "Lưu", "tabs-save"),
                ("Close", "Đóng", "tabs-close"),
                ("Close more…", "Đóng nhiều…", "tabs-more"),
                ("Compare", "So sánh", "tabs-compare"),
                ("New", "Mới", "tabs-new"),
                ("Cancel", "Hủy", "cancel"),
            ] {
                let label = format!(" {} ", tr(locale, en, vi));
                let width = Line::from(label.as_str()).width() as u16;
                if x + width > body.right() {
                    break;
                }
                let rect = Rect::new(x, body.bottom().saturating_sub(2), width, 1);
                button(frame, rect, &label, theme, action == "tabs-switch");
                hits.modal_actions.push((rect, action));
                x += width + 2;
            }
            text(
                frame,
                row(body, body.height.saturating_sub(1), 1),
                Line::from(tr(
                    locale,
                    "↑↓ / Tab Select · Enter Switch · ^S Save · ^W Close · ^D Compare · ^N New · Esc Cancel",
                    "↑↓ / Tab Chọn · Enter Chuyển · ^S Lưu · ^W Đóng · ^D So sánh · ^N Mới · Esc Hủy",
                )),
                fg(theme.muted),
            );
        }
        Some(Modal::Settings(form)) => {
            settings_dialog(frame, form, &app.updates, area, locale, theme, hits);
        }
        Some(Modal::AiQuick(quick)) => {
            quick_actions_dialog(frame, quick, area, locale, theme, hits);
        }
        Some(Modal::Encoding(form)) => {
            let current = (
                app.tabs[active].document.encoding,
                app.tabs[active].document.bom,
            );
            encoding_dialog(frame, *form, current, area, locale, theme, hits);
        }
        Some(Modal::ReviewOptions { selected }) => {
            let can_close = app.tabs[active].review.mode != crate::review::ViewMode::Source;
            let body = surface(
                frame,
                area,
                90,
                if can_close { 20 } else { 18 },
                tr(locale, "REVIEW OPTIONS · F8", "CHẾ ĐỘ XEM · F8"),
                theme,
                hits,
            );
            if body.height < if can_close { 15 } else { 14 } {
                text(
                    frame,
                    row(body, 0, 1),
                    Line::from(tr(locale, "Choose a view", "Chọn chế độ xem")),
                    bold(theme.text),
                );
                let mut compact_items = vec![
                    (0, "1 Split view", "1 Xem song song", "review-split"),
                    (1, "2 Review tab", "2 Tab review", "review-tab"),
                ];
                if can_close {
                    compact_items.push((
                        2,
                        "3 Close view (Shift+F8)",
                        "3 Đóng xem (Shift+F8)",
                        "review-close",
                    ));
                }
                for (index, en, vi, action) in compact_items {
                    let y = index as u16 + 2;
                    if y >= body.height {
                        break;
                    }
                    let rect = row(body, y, 1);
                    button(frame, rect, tr(locale, en, vi), theme, *selected == index);
                    hits.modal_actions.push((rect, action));
                }
                return true;
            }
            text(
                frame,
                row(body, 0, 1),
                Line::from(tr(
                    locale,
                    "Choose your reading space.",
                    "Chọn không gian đọc của bạn.",
                )),
                bold(theme.text),
            );
            text(
                frame,
                row(body, 2, 1),
                Line::from(tr(
                    locale,
                    "Split and review tab stay synced with changes in the source document.",
                    "Chế độ song song và tab review luôn đồng bộ theo nội dung nguồn.",
                )),
                fg(theme.muted),
            );
            let mut options = vec![
                (
                    0,
                    tr(locale, "1  Split view", "1  Xem song song"),
                    tr(
                        locale,
                        "Source + review, side by side with synced scrolling.",
                        "Nguồn + bản xem trong hai khung, cuộn đồng bộ.",
                    ),
                    "review-split",
                ),
                (
                    1,
                    tr(locale, "2  Review tab", "2  Tab review riêng"),
                    tr(
                        locale,
                        "A dedicated read-only reading tab.",
                        "Tab đọc riêng, liên kết với nguồn.",
                    ),
                    "review-tab",
                ),
            ];
            if can_close {
                options.push((
                    2,
                    tr(
                        locale,
                        "3  × Close view · Shift+F8",
                        "3  × Đóng chế độ xem · Shift+F8",
                    ),
                    tr(
                        locale,
                        "Close split/review and return to the full-width editor.",
                        "Đóng khung xem trước và quay lại trình soạn thảo toàn màn hình.",
                    ),
                    "review-close",
                ));
            }
            let card_h = if can_close { 3u16 } else { 4u16 };
            let start_y = if can_close { 4u16 } else { 5u16 };
            for (index, title, description, action) in options {
                let rect = row(body, start_y + index as u16 * card_h, card_h);
                let block = panel(title, theme, *selected == index);
                let inner = block.inner(rect);
                frame.render_widget(block, rect);
                // One cell of padding, aligned with the card title.
                let padded = Rect::new(
                    inner.x + 1,
                    inner.y,
                    inner.width.saturating_sub(2),
                    inner.height,
                );
                text(frame, padded, Line::from(description), fg(theme.muted));
                hits.modal_actions.push((rect, action));
            }
            text(
                frame,
                row(body, body.height.saturating_sub(1), 1),
                Line::from(if can_close {
                    tr(
                        locale,
                        "↑↓ Choose · Enter Apply · 1 / 2 / 3 Quick select · Esc Cancel",
                        "↑↓ Chọn · Enter Áp dụng · 1 / 2 / 3 Chọn nhanh · Esc Hủy",
                    )
                } else {
                    tr(
                        locale,
                        "↑↓ Choose · Enter Open · 1 / 2 Quick select · Esc Cancel",
                        "↑↓ Chọn · Enter Mở · 1 / 2 Chọn nhanh · Esc Hủy",
                    )
                }),
                fg(theme.secondary),
            );
        }
        Some(Modal::FilePicker(picker)) => {
            let body = surface(
                frame,
                area,
                106,
                28,
                if picker.save.is_some() {
                    tr(locale, "SAVE AS", "LƯU THÀNH")
                } else if picker.recent_mode {
                    tr(locale, "RECENT FILES", "FILE GẦN ĐÂY")
                } else {
                    tr(locale, "OPEN FILE", "MỞ FILE")
                },
                theme,
                hits,
            );
            picker.hits = crate::file_picker::Hits::default();
            let compact = body.height < 12;
            let path_width = body.width.saturating_sub(14);
            let parent = Rect::new(
                body.x + 2,
                body.y + u16::from(!compact),
                8.min(body.width),
                1,
            );
            button(frame, parent, " ↑ .. ", theme, false);
            picker.hits.parent = parent;
            text(
                frame,
                Rect::new(body.x + 12, parent.y, path_width, 1),
                breadcrumb(
                    &picker.root,
                    picker.recent_mode,
                    path_width as usize,
                    locale,
                    theme,
                ),
                fg(theme.muted),
            );
            if !compact {
                text(
                    frame,
                    row(body, 3, 1),
                    Line::from(match (picker.save.is_some(), picker.recent_mode) {
                        (true, true) => tr(
                            locale,
                            "Recent folders · Enter opens one · Ctrl+R back",
                            "Thư mục gần đây · Enter để vào · Ctrl+R quay lại",
                        ),
                        (true, false) => tr(
                            locale,
                            "Choose a folder, type the file name · ↑↓ Enter opens a folder · Ctrl+R recent folders",
                            "Chọn thư mục, gõ tên file · ↑↓ Enter vào thư mục · Ctrl+R thư mục gần đây",
                        ),
                        (false, true) => tr(
                            locale,
                            "Recently opened files · Ctrl+R folder · Delete forgets one",
                            "File mở gần đây · Ctrl+R thư mục · Delete bỏ một mục",
                        ),
                        (false, false) => tr(
                            locale,
                            "Type to filter (marks optional) · Ctrl+R recent files",
                            "Gõ để lọc, không cần dấu · Ctrl+R file gần đây",
                        ),
                    }),
                    bold(theme.text),
                );
            }
            let query = if picker.save.is_some() {
                let label = tr(locale, "File name", "Tên file");
                let room = body.width.saturating_sub(12) as usize;
                let room = room.saturating_sub(Line::from(label).width());
                let cursor = if picker.list_focus { " " } else { "│" };
                format!(" {label} › {}{cursor}", input_tail(&picker.query, room))
            } else {
                format!(
                    " › {}│",
                    input_tail(&picker.query, body.width.saturating_sub(9) as usize)
                )
            };
            text(
                frame,
                row(body, if compact { 1 } else { 4 }, 1),
                Line::from(query),
                Style::default().bg(theme.raised).fg(theme.accent),
            );
            let list = Rect::new(
                body.x + 2,
                body.y + if compact { 2 } else { 6 },
                body.width.saturating_sub(4),
                body.height.saturating_sub(if compact { 4 } else { 10 }),
            );
            picker.hits.list = list;
            picker.height = list.height.max(1) as usize;
            if picker.selected < picker.top {
                picker.top = picker.selected;
            }
            if picker.selected >= picker.top + picker.height {
                picker.top = picker.selected + 1 - picker.height;
            }
            // Columns from the right as the width allows: kind, size, time.
            let show_kind_column = list.width >= 38;
            let show_size = list.width >= 60;
            let show_time = list.width >= 78;
            let right_width = u16::from(show_kind_column) * 15
                + u16::from(show_size) * 11
                + u16::from(show_time) * 14;
            let vi = locale == Locale::Vi;
            let now = std::time::SystemTime::now();
            for (offset, &entry_index) in picker
                .filtered
                .iter()
                .skip(picker.top)
                .take(picker.height)
                .enumerate()
            {
                let entry = &picker.entries[entry_index];
                // Saving: the list shows a choice only once the arrows move
                // onto it (until then Enter saves the typed name).
                let selected = picker.top + offset == picker.selected
                    && (picker.save.is_none() || picker.list_focus);
                let y = list.y + offset as u16;
                let bg = if selected { theme.raised } else { theme.panel };
                frame.render_widget(
                    Block::default().style(Style::default().bg(bg)),
                    Rect::new(list.x, y, list.width, 1),
                );
                let state = match (show_kind_column, entry.missing, entry.symlink) {
                    (false, true, _) => tr(locale, "Missing · ", "Không còn · "),
                    (false, false, true) => tr(locale, "Link · ", "Liên kết · "),
                    _ => "",
                };
                let name_style = if selected {
                    bold(theme.text)
                } else if entry.missing {
                    fg(theme.faint)
                } else if entry.directory {
                    bold(theme.secondary)
                } else {
                    fg(theme.text)
                };
                let room = list.width.saturating_sub(right_width + 2) as usize;
                let name_line = match_line(
                    &format!("{}{state}", if selected { "▌" } else { " " }),
                    &entry.name,
                    if entry.directory { "/" } else { "" },
                    picker.highlight(entry).map(|r| (r.start, r.end)),
                    room,
                    name_style,
                    bold(theme.accent).bg(bg),
                );
                text(
                    frame,
                    Rect::new(list.x, y, room as u16, 1),
                    name_line,
                    name_style.bg(bg),
                );
                let mut x = list.right().saturating_sub(right_width);
                if show_time {
                    let when = entry.modified.map_or_else(String::new, |t| ago(t, now, vi));
                    text(
                        frame,
                        Rect::new(x, y, 13, 1),
                        Line::from(clipped(&when, 13)),
                        fg(theme.faint).bg(bg),
                    );
                    x += 14;
                }
                if show_size {
                    let size = entry
                        .size
                        .map_or_else(String::new, |b| crate::file_info::bytes(b as usize));
                    let w = Line::from(size.as_str()).width().min(10) as u16;
                    text(
                        frame,
                        Rect::new(x + 10 - w, y, w, 1),
                        Line::from(clipped(&size, 10)),
                        fg(theme.muted).bg(bg),
                    );
                    x += 11;
                }
                if show_kind_column {
                    let kind = if entry.directory {
                        tr(locale, "Folder", "Thư mục")
                    } else if entry.missing {
                        tr(locale, "Missing", "Không còn")
                    } else if entry.symlink {
                        tr(locale, "Link", "Liên kết")
                    } else {
                        crate::app::kind_label(
                            Some(&entry.path),
                            guinea_syntax::Language::detect(Some(&entry.path)),
                        )
                    };
                    text(
                        frame,
                        Rect::new(x, y, 14, 1),
                        Line::from(clipped(kind, 14)),
                        fg(if entry.directory {
                            theme.accent
                        } else {
                            theme.faint
                        })
                        .bg(bg),
                    );
                }
            }
            if picker.filtered.is_empty() && !picker.recent_mode {
                text(
                    frame,
                    list,
                    Line::from(if picker.save.is_some() {
                        tr(
                            locale,
                            "Empty folder · type the file name and Enter",
                            "Thư mục trống · gõ tên file rồi Enter",
                        )
                    } else {
                        tr(
                            locale,
                            "No matching files · enter a path to open or create a buffer",
                            "Không có file khớp · nhập đường dẫn để mở hoặc tạo bộ đệm",
                        )
                    }),
                    fg(theme.muted),
                );
            }
            // The status row: a problem in red, else the chosen entry's
            // details, else what the folder holds.
            let vi = locale == Locale::Vi;
            let (status, problem) = if picker.status.starts_with("Cannot") {
                (locale.message(&picker.status), true)
            } else if picker.name_taken() {
                (
                    tr(
                        locale,
                        "A file with this name is already here; Save As never overwrites another file, so change the name",
                        "Đã có file trùng tên ở đây; Lưu thành không ghi đè file khác, hãy đổi tên",
                    )
                    .to_string(),
                    true,
                )
            } else if picker.names_current_file() {
                (
                    tr(
                        locale,
                        "This is the file the tab already has: type a new name or choose another folder",
                        "Đây là file của tab này: gõ tên mới hoặc chọn thư mục khác",
                    )
                    .to_string(),
                    false,
                )
            } else if !picker.status.is_empty() {
                (locale.message(&picker.status), false)
            } else if let Some(entry) = picker
                .selected_entry()
                .filter(|_| picker.save.is_none() || picker.list_focus)
            {
                (entry_details(entry, vi), false)
            } else {
                let (folders, files) = picker.counts();
                (
                    if vi {
                        format!(
                            "{folders} thư mục · {files} file{}",
                            if picker.capped {
                                " · giới hạn 10.000 mục"
                            } else {
                                ""
                            }
                        )
                    } else {
                        format!(
                            "{folders} folder(s) · {files} file(s){}",
                            if picker.capped {
                                " · 10,000-entry cap"
                            } else {
                                ""
                            }
                        )
                    },
                    false,
                )
            };
            if !compact {
                text(
                    frame,
                    row(body, body.height - 4, 1),
                    Line::from(clipped(
                        &format!("{}{status}", if problem { "! " } else { "" }),
                        body.width.saturating_sub(4) as usize,
                    )),
                    if problem {
                        bold(theme.danger)
                    } else {
                        fg(theme.secondary)
                    },
                );
            }
            let button_width = (body.width.saturating_sub(6) / 2).min(20);
            let open = Rect::new(body.x + 2, body.bottom() - 2, button_width, 1);
            let cancel = Rect::new(open.right() + 2, body.bottom() - 2, button_width, 1);
            button(
                frame,
                open,
                if picker.save.is_some() {
                    tr(locale, " Enter  Save ", " Enter  Lưu ")
                } else {
                    tr(locale, " Enter  Open ", " Enter  Mở ")
                },
                theme,
                true,
            );
            button(
                frame,
                cancel,
                tr(locale, " Esc  Cancel ", " Esc  Hủy "),
                theme,
                false,
            );
            picker.hits.open = open;
            picker.hits.cancel = cancel;
            text(
                frame,
                row(body, body.height - 1, 1),
                Line::from(if picker.save.is_some() {
                    tr(
                        locale,
                        "Enter Save · ↑↓ Choose · Tab Open folder / take name · Alt+Up Parent",
                        "Enter Lưu · ↑↓ Chọn · Tab Vào thư mục / lấy tên · Alt+Up Thư mục cha",
                    )
                } else {
                    tr(
                        locale,
                        "Double-click / Enter Open · Wheel Browse · Tab Complete · Alt+Up Parent",
                        "Nhấp đúp / Enter Mở · Cuộn Duyệt · Tab Hoàn tất · Alt+Up Thư mục cha",
                    )
                }),
                fg(theme.muted),
            );
        }
        Some(Modal::FileInfo(info)) => {
            let body = surface(
                frame,
                area,
                100,
                30,
                tr(locale, "FILE DETAILS · F10", "THÔNG TIN FILE · F10"),
                theme,
                hits,
            );
            if body.height < 3 {
                return true;
            }
            // Small terminals drop the name/summary header and list the
            // fields from the top, so F10 still shows its content at 30×9.
            let header = body.height >= 16;
            if let Some(details) = &info.details
                && !header
            {
                info.height = file_info_fields(frame, info, details, body, 1, locale, theme);
            } else if let Some(details) = &info.details {
                text(
                    frame,
                    row(body, 1, 1),
                    Line::from(clipped(
                        &details.name,
                        body.width.saturating_sub(4) as usize,
                    )),
                    bold(theme.text),
                );
                text(
                    frame,
                    row(body, 2, 1),
                    Line::from(format!("{} · {}", details.language, details.encoding)),
                    fg(theme.secondary),
                );
                let summary = |gap: &str| {
                    format!(
                        " {} {}{gap}│{gap}{} {}{gap}│{gap}{} ",
                        tr(locale, "SIZE", "DUNG LƯỢNG"),
                        crate::file_info::bytes(details.size),
                        details.lines,
                        tr(locale, "lines", "dòng"),
                        if details.dirty {
                            tr(locale, "MODIFIED", "ĐÃ SỬA")
                        } else {
                            tr(locale, "SAVED / UNCHANGED", "ĐÃ LƯU / CHƯA SỬA")
                        }
                    )
                };
                // Narrower gaps first, then "…", when the row is short.
                let room = body.width.saturating_sub(4) as usize;
                let mut summary = summary("    ");
                if Line::from(summary.as_str()).width() > room {
                    summary = summary.replace("    │    ", " │ ");
                }
                text(
                    frame,
                    row(body, 4, 2),
                    fit_line(Line::from(summary), room),
                    Style::default()
                        .bg(theme.raised)
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                );
                info.height = file_info_fields(frame, info, details, body, 7, locale, theme);
            } else {
                text(
                    frame,
                    row(body, 2, 3),
                    Line::from(info.error.as_ref().map(|e| safe(e)).unwrap_or_else(|| {
                        tr(
                            locale,
                            "Reading metadata and counting text…",
                            "Đang đọc metadata và thống kê nội dung…",
                        )
                        .into()
                    })),
                    fg(theme.muted),
                );
            }
            text(
                frame,
                row(body, body.height - 1, 1),
                Line::from(tr(
                    locale,
                    "↑↓ / PgUp PgDn Scroll · Snapshot at open · Esc Close",
                    "↑↓ / PgUp PgDn Cuộn · Thống kê lúc mở hộp thoại · Esc Đóng",
                )),
                fg(theme.secondary),
            );
        }
        _ => return false,
    }
    true
}

/// Find in Files: query, folder and filters, with the same option toggles as
/// Find / Replace. Every field and toggle is clickable; Tab moves between
/// them and Enter searches from any field.
/// The key, label and action id of a confirmation button.
fn confirm_label(
    choice: Choice,
    action: &Action,
    untitled: bool,
    locale: Locale,
) -> (&'static str, &'static str, &'static str) {
    match choice {
        Choice::Save => (
            "S",
            match action {
                Action::Quit => tr(locale, "Save all & quit", "Lưu hết & thoát"),
                Action::CloseMany(_) => tr(locale, "Save all", "Lưu & đóng"),
                _ if untitled => tr(locale, "Save as…", "Lưu thành…"),
                _ => tr(locale, "Save", "Lưu"),
            },
            "confirm-save",
        ),
        Choice::Accept => match action {
            Action::Close | Action::CloseTab(_) | Action::CloseMany(_) => {
                ("D", tr(locale, "Don't save", "Không lưu"), "confirm-accept")
            }
            Action::Quit => (
                "D",
                tr(locale, "Discard & quit", "Bỏ & thoát"),
                "confirm-accept",
            ),
            Action::Reload => ("Y", tr(locale, "Reload", "Tải lại"), "confirm-accept"),
            Action::OpenLarge { .. } => {
                ("Y", tr(locale, "Open anyway", "Vẫn mở"), "confirm-accept")
            }
            Action::ReopenWith(_) => ("Y", tr(locale, "Reopen", "Mở lại"), "confirm-accept"),
            Action::SaveUtf8 => (
                "Y",
                tr(locale, "Save as UTF-8", "Lưu bằng UTF-8"),
                "confirm-accept",
            ),
        },
        Choice::Keep => ("K", tr(locale, "Keep open", "Giữ lại"), "confirm-keep"),
        Choice::Cancel => ("Esc", tr(locale, "Cancel", "Hủy"), "cancel"),
        Choice::View => (
            "V",
            tr(locale, "View read-only", "Xem chỉ đọc"),
            "confirm-view",
        ),
    }
}

/// Rows `text` takes in `width` cells when lines break between words.
fn word_rows(text: &str, width: u16) -> u16 {
    let (mut rows, mut used) = (1, 0);
    for word in text.split_whitespace() {
        let cells = Line::from(word).width() as u16;
        if used > 0 && used + 1 + cells > width {
            rows += 1;
            used = cells;
        } else {
            used += cells + u16::from(used > 0);
        }
    }
    rows
}

/// The question before closing several tabs.
fn close_question(many: &crate::app::close_tabs::CloseMany, locale: Locale) -> String {
    use crate::app::close_tabs::CloseSet;
    let n = many.tabs.len();
    let tabs = crate::app::plural(n, "tab");
    match (many.set, locale == Locale::Vi) {
        (CloseSet::Others, true) => format!("Đóng {n} thẻ khác?"),
        (CloseSet::Others, false) => format!("Close {}?", crate::app::plural(n, "other tab")),
        (CloseSet::Left, true) => format!("Đóng {n} thẻ bên trái?"),
        (CloseSet::Left, false) => format!("Close {tabs} to the left?"),
        (CloseSet::Right, true) => format!("Đóng {n} thẻ bên phải?"),
        (CloseSet::Right, false) => format!("Close {tabs} to the right?"),
        (CloseSet::All, true) => format!("Đóng tất cả {n} thẻ?"),
        (CloseSet::All, false) => format!("Close all {tabs}?"),
        (CloseSet::Saved, true) => format!("Đóng {n} thẻ đã lưu?"),
        (CloseSet::Saved, false) => format!("Close {}?", crate::app::plural(n, "saved tab")),
    }
}

/// `names` joined with " · " into at most `rows` rows of `width` cells; the
/// last row ends with how many more there are when they do not all fit.
fn name_rows(names: &[String], width: usize, rows: usize, locale: Locale) -> Vec<String> {
    let cells = |text: &str| Line::from(text).width();
    let more = |left: usize| match locale {
        Locale::Vi => format!("… và {left} thẻ nữa"),
        Locale::En => format!("… and {left} more"),
    };
    let mut out: Vec<String> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let name = clipped(&safe(name), width);
        let left = names.len() - index;
        // Room for the note that ends the list, on the last row.
        let note = if left > 1 && out.len() == rows {
            cells(&more(left - 1)) + 3
        } else {
            0
        };
        let full = out.len() >= rows;
        match out.last_mut() {
            Some(row) if cells(row) + 3 + cells(&name) + note <= width => {
                row.push_str(" · ");
                row.push_str(&name);
            }
            Some(row) if full => {
                let note = more(left);
                let room = width.saturating_sub(cells(&note) + 1);
                *row = format!("{} {note}", clipped(row, room));
                break;
            }
            _ => out.push(name),
        }
    }
    out
}

/// The menu of a tab: what it closes, how many tabs that is and how many of
/// them are unsaved. It drops down from `at` (the pointer or the tab), or
/// sits in the middle when the tab is not on screen.
#[allow(clippy::too_many_arguments)]
fn tab_menu(
    frame: &mut Frame<'_>,
    (menu, at): (crate::app::close_tabs::TabMenu, Option<(u16, u16)>),
    rows: &[crate::app::close_tabs::MenuRow],
    title: &str,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    let vi = locale == Locale::Vi;
    let notes: Vec<(String, String)> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            // The first row is this one tab: only its state matters.
            let count = match (index, row.count) {
                (0, _) => String::new(),
                (_, n) if vi => format!("{n} thẻ"),
                (_, n) => crate::app::plural(n, "tab"),
            };
            let unsaved = match (index, row.unsaved) {
                (_, 0) => String::new(),
                (0, _) => tr(locale, "unsaved", "chưa lưu").to_string(),
                (_, n) => format!(" · {n} {}", tr(locale, "unsaved", "chưa lưu")),
            };
            (count, unsaved)
        })
        .collect();
    let cells = |text: &str| Line::from(text).width();
    let names: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| format!("{}  {}", index + 1, tr(locale, row.en, row.vi)))
        .collect();
    let name_width = names.iter().map(|n| cells(n)).max().unwrap_or(0);
    let note_width = notes
        .iter()
        .map(|(count, unsaved)| cells(count) + cells(unsaved))
        .max()
        .unwrap_or(0);
    let width = ((name_width + note_width + 3 + 4) as u16).min(area.width);
    let height = (rows.len() as u16 + 2).min(area.height);
    let (x, y) = match at {
        Some((x, y)) => (x, y + 1),
        None => (
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
        ),
    };
    let rect = Rect::new(
        x.min(area.right() - width).max(area.x),
        y.min(area.bottom() - height).max(area.y),
        width,
        height,
    );
    // A blank column on each side keeps the text behind off the frame.
    let around = Rect::new(rect.x.saturating_sub(1).max(area.x), rect.y, 0, rect.height);
    let right = rect.right().saturating_add(1).min(area.right());
    for y in around.top()..around.bottom() {
        let buffer = frame.buffer_mut();
        if around.x > area.x
            && unicode_width::UnicodeWidthStr::width(buffer[(around.x - 1, y)].symbol()) > 1
        {
            buffer[(around.x - 1, y)].set_symbol(" ");
        }
        for x in (around.x..rect.x).chain(rect.right()..right) {
            buffer[(x, y)].set_symbol(" ");
        }
    }
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(ratatui::widgets::Borders::ALL)
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(fg(theme.accent))
        .style(Style::default().bg(theme.raised).fg(theme.text))
        .title(Line::styled(
            format!(
                " {} ",
                clipped(&safe(title), width.saturating_sub(6) as usize)
            ),
            bold(theme.accent),
        ));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    hits.modal = rect;
    for (index, row) in rows.iter().enumerate().take(inner.height as usize) {
        let line = Rect::new(inner.x, inner.y + index as u16, inner.width, 1);
        let chosen = index == menu.selected && row.count > 0;
        let base = if chosen {
            bold(theme.canvas).bg(theme.accent)
        } else if row.count == 0 {
            fg(theme.faint).bg(theme.raised)
        } else {
            fg(theme.text).bg(theme.raised)
        };
        let room = line.width.saturating_sub(2) as usize;
        let (count, unsaved) = &notes[index];
        let note = cells(count) + cells(unsaved);
        // A narrow screen drops the counts before it cuts the action.
        let shown = note > 0 && cells(&names[index]) + 1 + note <= room;
        let name = clipped(&names[index], room);
        let gap = room - cells(&name) - if shown { note } else { 0 };
        let mut spans = vec![Span::raw(format!(" {name}{}", " ".repeat(gap)))];
        if shown {
            let tone = |color| if chosen { base } else { base.fg(color) };
            let faint = if row.count == 0 {
                theme.faint
            } else {
                theme.muted
            };
            spans.push(Span::styled(count.clone(), tone(faint)));
            spans.push(Span::styled(unsaved.clone(), tone(theme.warm)));
        }
        frame.render_widget(Paragraph::new(Line::from(spans)).style(base), line);
        hits.modal_actions
            .push((line, crate::app::close_tabs::MENU_CLICKS[index]));
    }
}

/// Widths of a row of confirmation buttons in `width` cells: each as wide as
/// its "key  label" text plus padding when they all fit, else as wide as its
/// label alone, else equal shares. Spare cells go evenly to every button, so
/// labels never touch their frame or the next button.
/// A result row's text before the match, the match and the text after it,
/// cut to `room` cells: the start is cut ("…") when the match would not
/// show, and the end is cut with "…".
fn fit_preview(before: &str, matched: &str, after: &str, room: usize) -> (String, String, String) {
    use unicode_segmentation::UnicodeSegmentation;
    let width = |s: &str| Line::from(s).width();
    let matched = clipped(&safe(matched), room.saturating_sub(2).max(1));
    let mut before = safe(before);
    // Keep up to a third of the row before the match.
    let keep = (room.saturating_sub(width(&matched)) / 3).max(4);
    if width(&before) + width(&matched) + 4 > room && width(&before) > keep {
        let mut cells = 0;
        let mut start = before.len();
        for (index, grapheme) in before.grapheme_indices(true).rev() {
            let size = width(grapheme);
            if cells + size + 1 > keep {
                break;
            }
            cells += size;
            start = index;
        }
        before = format!("…{}", &before[start..]);
    }
    let left = room.saturating_sub(width(&before) + width(&matched));
    let after = clipped(&safe(after), left);
    (before, matched, after)
}

fn button_widths(labels: &[(&str, &str, &str)], width: u16, gap: u16, framed: bool) -> Vec<u16> {
    let count = labels.len().max(1) as u16;
    let room = width.saturating_sub(gap * (count - 1));
    let frame = if framed { 2 } else { 0 };
    let natural = |with_key: bool| -> Vec<u16> {
        labels
            .iter()
            .map(|(key, label, _)| {
                let text = if with_key {
                    format!("{key}  {label}")
                } else {
                    (*label).to_string()
                };
                // Two blank cells around "key  label", one around a label.
                Line::from(text.as_str()).width() as u16 + if with_key { 4 } else { 2 } + frame
            })
            .collect()
    };
    for with_key in [true, false] {
        let wanted = natural(with_key);
        let total: u16 = wanted.iter().sum();
        if total <= room {
            let spare = room - total;
            let each = spare / count;
            let mut widths: Vec<u16> = wanted.iter().map(|w| w + each).collect();
            if let Some(last) = widths.last_mut() {
                *last += spare - each * count;
            }
            return widths;
        }
    }
    let each = room / count;
    let mut widths = vec![each; count as usize];
    if let Some(last) = widths.last_mut() {
        *last += room - each * count;
    }
    widths
}
/// What each encoding is used for, in the interface language.
fn encoding_note(encoding: guinea_core::TextEncoding, bom: bool, locale: Locale) -> &'static str {
    use guinea_core::TextEncoding as E;
    match encoding {
        E::Utf8 if bom => tr(
            locale,
            "UTF-8 with a BOM (Windows tools)",
            "UTF-8 có BOM (công cụ Windows)",
        ),
        E::Utf8 => tr(locale, "Unicode, the default", "Unicode, mặc định"),
        E::Utf16Le => tr(
            locale,
            "Unicode, Windows exports",
            "Unicode, file xuất từ Windows",
        ),
        E::Utf16Be => tr(locale, "Unicode, big-endian", "Unicode, big-endian"),
        E::Windows1252 => tr(locale, "Western European (ANSI)", "Tây Âu (ANSI)"),
        E::Windows1258 => tr(locale, "Vietnamese", "Tiếng Việt"),
        E::Windows1250 => tr(locale, "Central European", "Trung Âu"),
        E::Windows1251 => tr(locale, "Cyrillic", "Kirin"),
        E::ShiftJis => tr(locale, "Japanese", "Tiếng Nhật"),
        E::Gb18030 => tr(locale, "Chinese (Simplified)", "Tiếng Trung giản thể"),
        E::Big5 => tr(locale, "Chinese (Traditional)", "Tiếng Trung phồn thể"),
        E::EucKr => tr(locale, "Korean", "Tiếng Hàn"),
    }
}

/// F2 Encoding: the encodings in a list, the current one marked, and two
/// actions: reopen the file with the chosen encoding, or save with it.
fn encoding_dialog(
    frame: &mut Frame<'_>,
    form: crate::app::EncodingForm,
    current: (guinea_core::TextEncoding, bool),
    area: Rect,
    locale: Locale,
    theme: Theme,
    hits: &mut HitRegions,
) {
    use crate::app::ENCODING_CHOICES;
    const ROWS: [&str; 12] = [
        "encoding-row-0",
        "encoding-row-1",
        "encoding-row-2",
        "encoding-row-3",
        "encoding-row-4",
        "encoding-row-5",
        "encoding-row-6",
        "encoding-row-7",
        "encoding-row-8",
        "encoding-row-9",
        "encoding-row-10",
        "encoding-row-11",
    ];
    let body = surface(
        frame,
        area,
        70,
        ENCODING_CHOICES.len() as u16 + 8,
        tr(locale, "ENCODING · F2", "MÃ HÓA · F2"),
        theme,
        hits,
    );
    let width = body.width.saturating_sub(4);
    // Rows above the list: the question; below: actions and keys.
    let reserve_top = u16::from(body.height >= 10) * 2;
    let reserve_bottom = if body.height >= 6 { 3 } else { 1 };
    let room = body.height.saturating_sub(reserve_top + reserve_bottom) as usize;
    if reserve_top > 0 {
        text(
            frame,
            row(body, 0, 1),
            Line::from(clipped(
                tr(
                    locale,
                    "Read the file with another encoding, or save it in one.",
                    "Đọc file bằng mã hóa khác, hoặc lưu file bằng mã hóa đã chọn.",
                ),
                width as usize,
            )),
            bold(theme.text),
        );
    }
    // Keep the selected row in view on short screens.
    let first = form.selected.saturating_sub(room.saturating_sub(1));
    let current_index = ENCODING_CHOICES.iter().position(|choice| {
        *choice
            == (
                current.0,
                current.1 && current.0 == guinea_core::TextEncoding::Utf8,
            )
    });
    for (offset, index) in (first..ENCODING_CHOICES.len()).take(room).enumerate() {
        let (encoding, bom) = ENCODING_CHOICES[index];
        let rect = row(body, reserve_top + offset as u16, 1);
        let focused = index == form.selected;
        let name = if bom { "UTF-8 BOM" } else { encoding.label() };
        let mark = if Some(index) == current_index {
            "●"
        } else {
            " "
        };
        let label = format!("{mark} {name:<13} {}", encoding_note(encoding, bom, locale));
        let style = if focused {
            bold(theme.canvas).bg(theme.accent)
        } else {
            fg(theme.text).bg(theme.panel)
        };
        frame.render_widget(Block::default().style(style), rect);
        text(
            frame,
            rect,
            Line::from(clipped(&format!(" {label}"), rect.width as usize)),
            style,
        );
        hits.modal_actions.push((rect, ROWS[index]));
    }
    if body.height < 6 {
        return;
    }
    let y = body.bottom().saturating_sub(2);
    let mut x = body.x + 2;
    for (label, action, chosen) in [
        (
            tr(locale, "R Reopen with", "R Mở lại bằng"),
            "encoding-reopen",
            form.reopen,
        ),
        (
            tr(locale, "S Save with", "S Lưu bằng"),
            "encoding-save",
            !form.reopen,
        ),
    ] {
        let w = (Line::from(label).width() as u16 + 4).min(body.right().saturating_sub(x + 1));
        if w < 4 {
            break;
        }
        let rect = Rect::new(x, y, w, 1);
        button(frame, rect, label, theme, chosen);
        hits.modal_actions.push((rect, action));
        x += w + 2;
    }
    text(
        frame,
        Rect::new(body.x + 2, body.bottom().saturating_sub(1), width, 1),
        Line::from(clipped(
            tr(
                locale,
                "↑↓ Encoding · Tab Reopen / Save · Enter Apply · Esc Cancel",
                "↑↓ Mã hóa · Tab Mở lại / Lưu · Enter Áp dụng · Esc Hủy",
            ),
            width as usize,
        )),
        fg(theme.faint),
    );
}

/// One row of choice chips from `x` to `right`, whole chips only: when they
/// do not all fit, a window that holds the chosen one, with ‹ › for the
/// choices left out (a cut "Cu…" chip read as a broken word).
#[allow(clippy::too_many_arguments)]
fn chip_row(
    frame: &mut Frame<'_>,
    mut x: u16,
    y: u16,
    right: u16,
    choices: &[(String, &'static str, bool)],
    focused: bool,
    theme: Theme,
    hits: &mut HitRegions,
) -> u16 {
    let chips: Vec<String> = choices
        .iter()
        .map(|(label, _, chosen)| {
            if *chosen {
                format!(" ● {label} ")
            } else {
                format!(" {label} ")
            }
        })
        .collect();
    let widths: Vec<usize> = chips
        .iter()
        .map(|c| Line::from(c.as_str()).width() + 1)
        .collect();
    let room = right.saturating_sub(x) as usize;
    let (first, last) = if widths.iter().sum::<usize>() <= room {
        (0, chips.len())
    } else {
        let chosen = choices.iter().position(|c| c.2).unwrap_or(0);
        let fits = |a: usize, b: usize| {
            widths[a..b].iter().sum::<usize>()
                + if a > 0 { 2 } else { 0 }
                + if b < chips.len() { 2 } else { 0 }
                <= room
        };
        let mut first = 0;
        while first < chosen && !fits(first, chosen + 1) {
            first += 1;
        }
        let mut last = chosen + 1;
        while last < chips.len() && fits(first, last + 1) {
            last += 1;
        }
        (first, last)
    };
    let back = if focused { theme.raised } else { theme.panel };
    let marker = fg(theme.muted).bg(back);
    if first > 0 && room >= 2 {
        text(frame, Rect::new(x, y, 1, 1), Line::from("‹"), marker);
        x += 2;
    }
    for ((_, action, chosen), shown) in choices.iter().zip(chips).take(last).skip(first) {
        let w = (Line::from(shown.as_str()).width() as u16).min(right.saturating_sub(x));
        if w == 0 {
            break;
        }
        let rect = Rect::new(x, y, w, 1);
        let style = if *chosen {
            bold(theme.canvas).bg(if focused {
                theme.accent
            } else {
                theme.secondary
            })
        } else {
            fg(theme.text).bg(theme.raised)
        };
        text(frame, rect, Line::from(shown), style);
        hits.modal_actions.push((rect, action));
        x += w + 1;
    }
    if last < choices.len() && x < right {
        text(frame, Rect::new(x, y, 1, 1), Line::from("›"), marker);
        x += 2;
    }
    x
}

/// F9 Settings: sections on the left (Appearance, Editor, Files & session,
/// Local AI, AI apps, About), the focused section's options on the right,
/// a live theme preview and Apply / Defaults / Cancel. Small screens get
/// one line per option of the section, cycling on click.
#[allow(clippy::too_many_arguments)]
fn settings_dialog(
    frame: &mut Frame<'_>,
    form: &crate::app::SettingsForm,
    updates: &crate::app::update_ui::Updates,
    area: Rect,
    locale: Locale,
    theme: Theme,
    hits: &mut HitRegions,
) {
    use crate::settings_form::{ROW_ACTIONS, SECTION_ACTIONS};
    type F = crate::app::SettingsForm;
    let body = surface_with(
        frame,
        area,
        (104, 22),
        tr(locale, "SETTINGS · F9", "THIẾT LẬP · F9"),
        theme,
        hits,
        false,
        false,
    );
    let names = F::section_names(locale);
    let section = form.section();
    let (start, end) = F::SECTIONS[section];
    let full = body.width >= 64 && body.height >= 18;
    let width = body.width.saturating_sub(4);
    if !full {
        // Section switcher, then one line per row of the section.
        let head = row(body, 0, 1);
        let label = format!("‹ {}/{} {} ›", section + 1, names.len(), names[section]);
        button(
            frame,
            head,
            &clipped(&label, head.width as usize),
            theme,
            false,
        );
        hits.modal_actions
            .push((head, SECTION_ACTIONS[(section + 1) % SECTION_ACTIONS.len()]));
        let rows: Vec<u8> = (start..end).collect();
        let room = body.height.saturating_sub(3) as usize;
        let first = rows
            .iter()
            .position(|r| *r == form.focus)
            .unwrap_or(0)
            .saturating_sub(room.saturating_sub(1));
        for (offset, &index) in rows.iter().skip(first).take(room).enumerate() {
            let focused = form.focus == index;
            let value = match index {
                F::MCP => "M ›".to_string(),
                F::ABOUT => match updates.newer() {
                    Some(newer) => format!("{} → {newer} ›", form.info.version),
                    None => format!("{} ›", form.info.version),
                },
                _ => form
                    .choices(index, locale)
                    .into_iter()
                    .find(|(_, _, chosen)| *chosen)
                    .map_or_else(|| "—".to_string(), |(text, _, _)| text),
            };
            let marker = if focused { "›" } else { " " };
            let rect = row(body, 1 + offset as u16, 1);
            let label = format!("{marker} {}: {value}", F::row_text(index, locale).label);
            button(
                frame,
                rect,
                &clipped(&label, rect.width as usize),
                theme,
                focused,
            );
            hits.modal_actions.push((rect, ROW_ACTIONS[index as usize]));
        }
        let footer = row(body, body.height.saturating_sub(1), 1);
        let each = (footer.width.saturating_sub(1) / 2).min(18);
        let apply = Rect::new(footer.x, footer.y, each, 1);
        let cancel = Rect::new(apply.right() + 1, footer.y, each, 1);
        button(frame, apply, tr(locale, "Apply", "Áp dụng"), theme, true);
        button(frame, cancel, tr(locale, "Cancel", "Hủy"), theme, false);
        hits.modal_actions.push((apply, "settings-apply"));
        hits.modal_actions.push((cancel, "cancel"));
        return;
    }

    // Left: the sections.
    let side = 22u16.min(body.width / 4);
    for (index, name) in names.iter().enumerate() {
        let y = body.y + 1 + index as u16 * 2;
        if y + 1 >= body.bottom().saturating_sub(4) {
            break;
        }
        let rect = Rect::new(body.x + 1, y, side, 1);
        let chosen = index == section;
        let style = if chosen {
            bold(theme.canvas).bg(theme.accent)
        } else {
            fg(theme.text).bg(theme.panel)
        };
        frame.render_widget(Block::default().style(style), rect);
        text(
            frame,
            rect,
            Line::from(clipped(&format!(" {} {name}", index + 1), side as usize)),
            style,
        );
        hits.modal_actions.push((rect, SECTION_ACTIONS[index]));
    }
    let rule_x = body.x + side + 2;
    for y in body.y..body.bottom().saturating_sub(4) {
        text(
            frame,
            Rect::new(rule_x, y, 1, 1),
            Line::from("│"),
            fg(theme.line),
        );
    }

    // Right: the section's options.
    let x0 = rule_x + 2;
    let right = body.right().saturating_sub(2);
    let pane = right.saturating_sub(x0);
    let label_width = 22u16.min(pane * 2 / 5);
    let mut y = body.y + 1;
    let title = format!("{} ", names[section].to_uppercase());
    let rule = (pane as usize).saturating_sub(Line::from(title.as_str()).width());
    text(
        frame,
        Rect::new(x0, y, pane, 1),
        Line::from(vec![
            Span::styled(title, bold(theme.secondary)),
            Span::styled("─".repeat(rule), fg(theme.line)),
        ]),
        Style::default(),
    );
    y += 2;
    let vi = locale == Locale::Vi;
    let bottom = body.bottom().saturating_sub(5);
    let info_line = |frame: &mut Frame<'_>, y: u16, label: &str, value: &str| {
        text(
            frame,
            Rect::new(x0, y, label_width, 1),
            Line::from(clipped(label, label_width as usize)),
            fg(theme.muted),
        );
        let room = right.saturating_sub(x0 + label_width + 1);
        text(
            frame,
            Rect::new(x0 + label_width + 1, y, room, 1),
            Line::from(clipped(value, room as usize)),
            fg(theme.text),
        );
    };
    for index in start..end {
        if y >= bottom {
            break;
        }
        let focused = form.focus == index;
        let line = Rect::new(x0.saturating_sub(1), y, pane + 2, 1);
        let back = if focused { theme.raised } else { theme.panel };
        if focused {
            frame.render_widget(Block::default().style(Style::default().bg(back)), line);
        }
        text(
            frame,
            Rect::new(x0.saturating_sub(1), y, 1, 1),
            Line::from(if focused { "▌" } else { " " }),
            fg(theme.accent).bg(back),
        );
        let texts = F::row_text(index, locale);
        text(
            frame,
            Rect::new(x0, y, label_width, 1),
            Line::from(clipped(texts.label, label_width as usize)),
            bold(if focused { theme.accent } else { theme.text }).bg(back),
        );
        let cx = x0 + label_width + 1;
        let mut after = cx;
        match index {
            F::MCP => {
                let chip = tr(
                    locale,
                    " M  Show how to connect › ",
                    " M  Xem cách kết nối › ",
                );
                let w = (Line::from(chip).width() as u16).min(right.saturating_sub(cx));
                let rect = Rect::new(cx, y, w, 1);
                text(
                    frame,
                    rect,
                    Line::from(chip),
                    fg(theme.accent).bg(theme.raised),
                );
                hits.modal_actions.push((rect, "settings-mcp"));
            }
            F::ABOUT => {
                let version = format!("{} ", form.info.version);
                let w = (Line::from(version.as_str()).width() as u16).min(right.saturating_sub(cx));
                text(
                    frame,
                    Rect::new(cx, y, w, 1),
                    Line::from(version),
                    fg(theme.text).bg(back),
                );
                let newer = updates.newer();
                let chip = match newer {
                    Some(newer) => {
                        format!(" U  {} {newer} ", tr(locale, "Update to", "Cập nhật lên"))
                    }
                    None => tr(locale, " U  Check now ", " U  Kiểm tra ngay ").to_string(),
                };
                let x = cx + w + 1;
                let room = right.saturating_sub(x);
                let rect = Rect::new(
                    x,
                    y,
                    (Line::from(chip.as_str()).width() as u16).min(room),
                    1,
                );
                text(
                    frame,
                    rect,
                    Line::from(chip),
                    if newer.is_some() {
                        bold(theme.canvas).bg(theme.accent)
                    } else {
                        fg(theme.accent).bg(theme.raised)
                    },
                );
                hits.modal_actions.push((rect, "settings-update"));
            }
            F::AI_SERVER if form.editing.is_some() => {
                let value = form.editing.as_deref().unwrap_or("");
                let room = right.saturating_sub(cx) as usize;
                let shown = input_tail(&format!("{value}▏"), room.saturating_sub(2));
                text(
                    frame,
                    Rect::new(cx, y, room as u16, 1),
                    Line::from(format!(" {shown} ")),
                    fg(theme.text).bg(theme.canvas),
                );
            }
            F::AI_MODEL if form.models().is_empty() => {
                let note = if form.probing {
                    tr(locale, "looking for models…", "đang tìm model…")
                } else {
                    tr(
                        locale,
                        "none found: start the server and load a model, then R",
                        "chưa thấy: mở server và nạp model rồi bấm R",
                    )
                };
                text(
                    frame,
                    Rect::new(cx, y, right.saturating_sub(cx), 1),
                    Line::from(clipped(note, right.saturating_sub(cx) as usize)),
                    fg(theme.muted).bg(back),
                );
            }
            _ => {
                let choices = form.choices(index, locale);
                after = chip_row(frame, cx, y, right, &choices, focused, theme, hits);
            }
        }
        // Why a value may not apply at once.
        let tag = if form.locked(index) {
            Some(tr(
                locale,
                "· set in config file",
                "· đặt trong file cấu hình",
            ))
        } else if F::next_start(index) {
            Some(tr(locale, "· next start", "· khi mở lại"))
        } else {
            None
        };
        if let Some(tag) = tag {
            let room = right.saturating_sub(after);
            if room as usize > Line::from(tag).width() {
                text(
                    frame,
                    Rect::new(after, y, room, 1),
                    Line::from(tag),
                    fg(theme.faint).bg(back),
                );
            }
        }
        y += 1;
        if index == F::THEME && y < bottom {
            // Live preview of the palette being chosen.
            let swatches = [
                theme.accent,
                theme.secondary,
                theme.warm,
                theme.keyword,
                theme.key,
                theme.text,
                theme.muted,
            ];
            let mut spans = vec![Span::styled(
                clipped(tr(locale, "Preview", "Xem trước"), label_width as usize),
                fg(theme.muted),
            )];
            spans.push(Span::raw(" ".repeat(
                (label_width as usize + 1).saturating_sub(spans[0].width()),
            )));
            for color in swatches {
                spans.push(Span::styled("██", fg(color)));
                spans.push(Span::raw(" "));
            }
            text(
                frame,
                Rect::new(x0, y, pane, 1),
                Line::from(spans),
                Style::default(),
            );
            y += 1;
        }
    }
    y += 1;
    match section {
        3 if y < bottom => {
            // Local AI: the probe or test result, then its keys.
            let elsewhere = guinea_llm::Endpoint::parse(&form.ai.endpoint)
                .ok()
                .filter(|e| !e.is_this_computer());
            let (note, ok) = match (&form.ai_note, form.probing) {
                (_, true) => (
                    match &elsewhere {
                        Some(endpoint) => tr(
                            locale,
                            &format!("Looking for AI servers on this computer and at {endpoint}…"),
                            &format!("Đang dò server AI trên máy này và ở {endpoint}…"),
                        )
                        .to_string(),
                        None => tr(
                            locale,
                            "Looking for AI servers on this computer…",
                            "Đang dò server AI trên máy này…",
                        )
                        .to_string(),
                    },
                    true,
                ),
                (Some((note, ok)), false) => (note.clone(), *ok),
                (None, false) => match &elsewhere {
                    Some(endpoint) => (
                        tr(
                            locale,
                            &format!("Sent over your local network to {endpoint} as plain http (not encrypted): use a network you trust."),
                            &format!("Gửi qua mạng nội bộ tới {endpoint} bằng http thường (không mã hóa): chỉ dùng trong mạng tin cậy."),
                        )
                        .to_string(),
                        true,
                    ),
                    None => (
                        tr(
                            locale,
                            "Only this computer (127.0.0.1) is called; press A for a server on your local network.",
                            "Chỉ gọi tới máy này (127.0.0.1); bấm A nếu server ở máy khác trong mạng nội bộ.",
                        )
                        .to_string(),
                        true,
                    ),
                },
            };
            text(
                frame,
                Rect::new(x0, y, pane, 1),
                Line::from(clipped(&note, pane as usize)),
                fg(if ok { theme.secondary } else { theme.warm }),
            );
            y += 2;
            if y < bottom {
                let mut x = x0;
                let keys: [(&str, &'static str); 3] = if form.editing.is_some() {
                    [
                        (
                            tr(locale, "Enter Save address", "Enter Lưu địa chỉ"),
                            "settings-ai-edit",
                        ),
                        (tr(locale, "Esc Back", "Esc Quay lại"), "settings-ai-edit"),
                        ("", "settings-ai-edit"),
                    ]
                } else {
                    [
                        (
                            tr(locale, "R Search again", "R Dò lại"),
                            "settings-ai-probe",
                        ),
                        (tr(locale, "T Send a test", "T Gửi thử"), "settings-ai-test"),
                        (
                            tr(locale, "A Type an address", "A Nhập địa chỉ"),
                            "settings-ai-edit",
                        ),
                    ]
                };
                for (label, action) in keys {
                    if label.is_empty() {
                        continue;
                    }
                    let w = (Line::from(label).width() as u16 + 4).min(right.saturating_sub(x));
                    if w < 4 {
                        break;
                    }
                    let rect = Rect::new(x, y, w, 1);
                    button(frame, rect, label, theme, false);
                    if form.editing.is_none() {
                        hits.modal_actions.push((rect, action));
                    }
                    x += w + 2;
                }
            }
        }
        4 => {
            let lines = [
                (
                    tr(locale, "Server command", "Lệnh máy chủ"),
                    format!("{} --mcp", form.info.mcp_program),
                ),
                (
                    tr(locale, "Prompt library", "Thư viện prompt"),
                    match &form.info.prompt_library {
                        Some(path) if vi => format!("{path} ({} prompt)", form.info.prompts),
                        Some(path) => format!("{path} ({} prompts)", form.info.prompts),
                        None => tr(
                            locale,
                            "(no settings folder)",
                            "(không có thư mục thiết lập)",
                        )
                        .to_string(),
                    },
                ),
                (
                    tr(locale, "Apps", "Ứng dụng"),
                    "Claude Code, Codex, Antigravity CLI, opencode, Claude Desktop, Cursor…".into(),
                ),
                (
                    tr(locale, "Access", "Quyền"),
                    tr(
                        locale,
                        "read-only: apps read prompts, never change files",
                        "chỉ đọc: ứng dụng đọc prompt, không sửa file",
                    )
                    .to_string(),
                ),
            ];
            for (label, value) in lines {
                if y >= bottom {
                    break;
                }
                info_line(frame, y, label, &value);
                y += 1;
            }
        }
        5 => {
            let folder = form.info.preferences.as_deref().map(|p| {
                std::path::Path::new(p)
                    .parent()
                    .map(crate::paths::text)
                    .unwrap_or_else(|| p.to_string())
            });
            let none = tr(locale, "(none)", "(không có)").to_string();
            let lines = [
                (
                    tr(locale, "Installed with", "Cách cài"),
                    updates.install.name(vi).to_string(),
                ),
                (
                    tr(locale, "Settings folder", "Thư mục thiết lập"),
                    folder.clone().unwrap_or_else(|| none.clone()),
                ),
                (
                    tr(locale, "Files there", "Các file trong đó"),
                    "preferences.toml · view.toml · ai.toml · update.toml".to_string(),
                ),
                (
                    tr(locale, "Config file", "File cấu hình"),
                    form.info.config_file.clone().unwrap_or_else(|| {
                        tr(locale, "none (--config FILE)", "không dùng (--config FILE)").to_string()
                    }),
                ),
                (
                    tr(locale, "Prompt library", "Thư viện prompt"),
                    form.info.prompt_library.clone().unwrap_or(none),
                ),
            ];
            for (label, value) in lines {
                if y >= bottom {
                    break;
                }
                info_line(frame, y, label, &value);
                y += 1;
            }
        }
        _ => {}
    }
    // Help for the focused row, the keys, then the buttons.
    let foot = body.bottom();
    let texts = F::row_text(form.focus, locale);
    let help = if form.locked(form.focus) {
        format!(
            "{} {}",
            texts.help,
            tr(
                locale,
                "The config file sets this; it wins at the next start.",
                "File cấu hình đặt mục này; lần mở sau file cấu hình được ưu tiên.",
            )
        )
    } else {
        texts.help.to_string()
    };
    text(
        frame,
        Rect::new(body.x + 2, foot.saturating_sub(4), width, 1),
        Line::from(clipped(&help, width as usize)),
        fg(theme.secondary),
    );
    text(
        frame,
        Rect::new(body.x + 2, foot.saturating_sub(3), width, 1),
        Line::from(clipped(
            tr(
                locale,
                "↑↓ Row · Tab / 1–6 Section · ← → / Space Change · D Defaults · M MCP",
                "↑↓ Dòng · Tab / 1–6 Mục · ← → / Space Đổi · D Mặc định · M MCP",
            ),
            width as usize,
        )),
        fg(theme.faint),
    );
    let y = foot.saturating_sub(2);
    let mut x = body.x + 2;
    for (label, action, primary) in [
        (
            tr(locale, "Enter Apply", "Enter Áp dụng"),
            "settings-apply",
            true,
        ),
        (
            tr(locale, "D Defaults", "D Mặc định"),
            "settings-defaults",
            false,
        ),
        (tr(locale, "Esc Cancel", "Esc Hủy"), "cancel", false),
    ] {
        let w = (Line::from(label).width() as u16 + 4).min(body.right().saturating_sub(x + 1));
        if w < 4 {
            break;
        }
        let rect = Rect::new(x, y, w, 1);
        button(frame, rect, label, theme, primary);
        hits.modal_actions.push((rect, action));
        x += w + 2;
    }
}

/// Alt+Shift+R on a tab that is not a prompt: what the local AI should do
/// with the selection (or the whole file); F2 `ai-run-with` on a prompt
/// tab: which context to send it with.
fn quick_actions_dialog(
    frame: &mut Frame<'_>,
    quick: &crate::app::local_ai::QuickActions,
    area: Rect,
    locale: Locale,
    theme: Theme,
    hits: &mut HitRegions,
) {
    use crate::app::local_ai::QUICK_ACTIONS;
    let vi = locale == Locale::Vi;
    let rows = quick.rows.len();
    let body = surface(
        frame,
        area,
        if quick.prompt.is_some() { 80 } else { 72 },
        rows as u16 + 8,
        if quick.prompt.is_some() {
            tr(
                locale,
                "LOCAL AI · CHOOSE A CONTEXT",
                "AI LOCAL · CHỌN NGỮ CẢNH",
            )
        } else {
            tr(locale, "LOCAL AI · Alt+Shift+R", "AI LOCAL · Alt+Shift+R")
        },
        theme,
        hits,
    );
    let width = body.width.saturating_sub(4);
    let what = if let Some(name) = &quick.unknown {
        if vi {
            format!("Không có ngữ cảnh “{name}”; hãy chọn cho prompt này:")
        } else {
            format!("There is no context “{name}”; choose one for this prompt:")
        }
    } else if quick.prompt.is_some() {
        tr(
            locale,
            "This prompt goes to the AI with the context:",
            "Prompt này gửi cho AI với ngữ cảnh:",
        )
        .to_string()
    } else if quick.selection > 0 {
        if vi {
            format!("Gửi vùng chọn ({} ký tự) tới AI local để:", quick.selection)
        } else {
            format!(
                "Send the selection ({} characters) to the local AI to:",
                quick.selection
            )
        }
    } else {
        tr(
            locale,
            "Send this file to the local AI to:",
            "Gửi file này tới AI local để:",
        )
        .to_string()
    };
    let mut y = 0u16;
    if body.height >= 9 {
        text(
            frame,
            row(body, 0, 1),
            Line::from(clipped(&what, width as usize)),
            bold(theme.text),
        );
        y = 2;
    }
    // The rows that fit, scrolled so the chosen one shows.
    let footer = if body.height >= 6 { 3 } else { 0 };
    let room = (body.height.saturating_sub(y + footer) as usize).max(1);
    let first = quick.selected.saturating_sub(room.saturating_sub(1));
    for (index, row_data) in quick.rows.iter().enumerate().skip(first).take(room) {
        if y + 1 >= body.height {
            break;
        }
        let rect = row(body, y, 1);
        let focused = index == quick.selected;
        let number = if index < 9 {
            format!("{}", index + 1)
        } else {
            " ".into()
        };
        let style = if focused {
            bold(theme.canvas).bg(theme.accent)
        } else {
            fg(theme.text).bg(theme.panel)
        };
        let soft = if focused {
            fg(theme.canvas).bg(theme.accent)
        } else {
            fg(theme.muted).bg(theme.panel)
        };
        frame.render_widget(Block::default().style(style), rect);
        let width = rect.width as usize;
        // Right: the context's badges (fast: no thinking; the one in use).
        let mut badges: Vec<Span<'static>> = Vec::new();
        if row_data.fast {
            badges.push(Span::styled(
                format!(" {} ", tr(locale, "fast", "nhanh")),
                if focused {
                    bold(theme.accent).bg(theme.canvas)
                } else {
                    bold(theme.canvas).bg(theme.secondary)
                },
            ));
            badges.push(Span::styled(" ", style));
        }
        if row_data.current {
            badges.push(Span::styled(
                format!("● {} ", tr(locale, "in use", "đang dùng")),
                if focused {
                    style
                } else {
                    bold(theme.accent).bg(theme.panel)
                },
            ));
        }
        let badge_width: usize = badges.iter().map(|b| b.width()).sum();
        let room = width.saturating_sub(badge_width + 1);
        let mut spans = vec![Span::styled(format!(" {number}  "), style)];
        if row_data.instruction.is_none() && (focused || !quick.custom.is_empty()) {
            let label = format!("{}: ", row_data.label);
            let used = Line::from(format!(" {number}  {label}").as_str()).width();
            let typed = input_tail(
                &format!("{}{}", quick.custom, if focused { "▏" } else { "" }),
                room.saturating_sub(used + 1),
            );
            spans.push(Span::styled(format!("{label}{typed}"), style));
        } else {
            // The label in a column, then the short line about it.
            let column = if quick.prompt.is_some() { 18 } else { 24 };
            let label = clipped(&row_data.label, column.min(room.saturating_sub(5)));
            let pad = column.saturating_sub(Line::from(label.as_str()).width());
            spans.push(Span::styled(format!("{label}{}", " ".repeat(pad)), style));
            let used = 5 + column;
            if room > used + 4 && !row_data.about.is_empty() {
                spans.push(Span::styled(
                    clipped(&row_data.about, room - used - 1),
                    soft,
                ));
            }
        }
        text(frame, rect, Line::from(spans), style);
        if badge_width > 0 && width > badge_width + 8 {
            let x = rect.right().saturating_sub(badge_width as u16 + 1);
            text(
                frame,
                Rect::new(x, rect.y, badge_width as u16, 1),
                Line::from(badges),
                style,
            );
        }
        if let Some(action) = QUICK_ACTIONS.get(index) {
            hits.modal_actions.push((rect, action));
        }
        y += 1;
    }
    if body.height < 6 {
        return;
    }
    let y = body.bottom().saturating_sub(2);
    let label = if quick.prompt.is_some() {
        tr(locale, "Enter Choose & run", "Enter Chọn và chạy")
    } else {
        tr(locale, "Enter Send", "Enter Gửi")
    };
    let w = (Line::from(label).width() as u16 + 4).min(width);
    let mut rect = Rect::new(body.x + 2, y, w, 1);
    button(frame, rect, label, theme, true);
    hits.modal_actions.push((rect, "aiquick-run"));
    if quick.prompt.is_some() {
        let label = tr(locale, "Space Choose only", "Space Chỉ chọn");
        let w = Line::from(label).width() as u16 + 4;
        // Room for it and for Cancel, or neither moves.
        if rect.right() + 2 + w + 2 + 12 <= body.right() {
            rect = Rect::new(rect.right() + 2, y, w, 1);
            button(frame, rect, label, theme, false);
            hits.modal_actions.push((rect, "aiquick-choose"));
        }
    }
    let cancel = tr(locale, "Esc Cancel", "Esc Hủy");
    let cw =
        (Line::from(cancel).width() as u16 + 4).min(body.right().saturating_sub(rect.right() + 3));
    if cw >= 4 {
        let c = Rect::new(rect.right() + 2, y, cw, 1);
        button(frame, c, cancel, theme, false);
        hits.modal_actions.push((c, "cancel"));
    }
    let last = rows.min(9);
    let hint = if quick.prompt.is_some() {
        if vi {
            format!("↑↓ Chọn · 1–{last} Chạy ngay · ghi vào dòng context: của prompt")
        } else {
            format!("↑↓ Choose · 1–{last} Run now · kept on the prompt's context: line")
        }
    } else if vi {
        format!("↑↓ Chọn · 1–{last} Chọn nhanh · câu trả lời mở trong tab mới")
    } else {
        format!("↑↓ Choose · 1–{last} Pick · the answer opens in a new tab")
    };
    text(
        frame,
        Rect::new(body.x + 2, body.bottom().saturating_sub(1), width, 1),
        Line::from(clipped(&hint, width as usize)),
        fg(theme.faint),
    );
}

/// The folder as `parent › … › folder`, the current one bold, keeping the
/// end when narrow (the drive matters least).
fn breadcrumb(
    root: &std::path::Path,
    recent: bool,
    width: usize,
    locale: Locale,
    theme: Theme,
) -> Line<'static> {
    if recent {
        return Line::from(Span::styled(
            tr(locale, "Recent", "Gần đây").to_string(),
            bold(theme.accent),
        ));
    }
    // As the user would type it (no `\\?\` on Windows).
    let shown = crate::paths::text(root);
    let parts: Vec<&str> = shown.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let lead = if shown.starts_with('/') { "/" } else { "" };
    let Some((last, before)) = parts.split_last() else {
        return Line::from(Span::styled(shown.clone(), bold(theme.accent)));
    };
    let sep = " › ";
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = Line::from(*last).width();
    let mut shown_before: Vec<&str> = Vec::new();
    for part in before.iter().rev() {
        let w = Line::from(*part).width() + sep.chars().count();
        if used + w + 2 > width {
            break;
        }
        used += w;
        shown_before.push(part);
    }
    if shown_before.len() < before.len() {
        spans.push(Span::styled("…".to_string(), fg(theme.faint)));
        spans.push(Span::styled(sep.to_string(), fg(theme.faint)));
    } else if !lead.is_empty() {
        spans.push(Span::styled(lead.to_string(), fg(theme.faint)));
    }
    for part in shown_before.iter().rev() {
        spans.push(Span::styled(part.to_string(), fg(theme.muted)));
        spans.push(Span::styled(sep.to_string(), fg(theme.faint)));
    }
    spans.push(Span::styled(
        clipped(last, width.saturating_sub(2)),
        bold(theme.accent),
    ));
    Line::from(spans)
}

/// A list row: `prefix`, the name with its matched part highlighted, then
/// `suffix`, clipped to `room` cells.
fn match_line(
    prefix: &str,
    name: &str,
    suffix: &str,
    matched: Option<(usize, usize)>,
    room: usize,
    style: Style,
    hit: Style,
) -> Line<'static> {
    let whole = format!("{prefix}{name}{suffix}");
    if Line::from(whole.as_str()).width() > room {
        return Line::from(Span::styled(clipped(&whole, room), style));
    }
    let Some((start, end)) = matched else {
        return Line::from(Span::styled(whole, style));
    };
    let chars: Vec<char> = name.chars().collect();
    let end = end.min(chars.len());
    let start = start.min(end);
    let piece = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
    Line::from(vec![
        Span::styled(format!("{prefix}{}", piece(0, start)), style),
        Span::styled(piece(start, end), hit),
        Span::styled(format!("{}{suffix}", piece(end, chars.len())), style),
    ])
}

/// How long ago `time` was, short: "5 phút trước", "hôm qua", a date.
fn ago(time: std::time::SystemTime, now: std::time::SystemTime, vi: bool) -> String {
    let Ok(age) = now.duration_since(time) else {
        return if vi {
            "vừa xong".into()
        } else {
            "just now".into()
        };
    };
    let s = age.as_secs();
    match (s, vi) {
        (0..60, true) => "vừa xong".into(),
        (0..60, false) => "just now".into(),
        (60..3600, true) => format!("{} phút trước", s / 60),
        (60..3600, false) => format!("{} min ago", s / 60),
        (3600..86_400, true) => format!("{} giờ trước", s / 3600),
        (3600..86_400, false) => format!("{} h ago", s / 3600),
        (86_400..172_800, true) => "hôm qua".into(),
        (86_400..172_800, false) => "yesterday".into(),
        (172_800..604_800, true) => format!("{} ngày trước", s / 86_400),
        (172_800..604_800, false) => format!("{} days ago", s / 86_400),
        _ => {
            let date = time::OffsetDateTime::from(time).date();
            if vi {
                format!(
                    "{:02}/{:02}/{}",
                    date.day(),
                    u8::from(date.month()),
                    date.year()
                )
            } else {
                format!(
                    "{}-{:02}-{:02}",
                    date.year(),
                    u8::from(date.month()),
                    date.day()
                )
            }
        }
    }
}

/// The chosen entry in one line: name, kind, size, changed.
fn entry_details(entry: &crate::file_picker::Entry, vi: bool) -> String {
    let mut parts = vec![entry.name.clone()];
    if entry.missing {
        parts.push(if vi {
            "không còn".into()
        } else {
            "missing".into()
        });
    } else if entry.directory {
        parts.push(if vi {
            "thư mục".into()
        } else {
            "folder".into()
        });
    } else {
        parts.push(
            crate::app::kind_label(
                Some(&entry.path),
                guinea_syntax::Language::detect(Some(&entry.path)),
            )
            .to_string(),
        );
    }
    if let Some(size) = entry.size {
        parts.push(crate::file_info::bytes(size as usize));
    }
    if let Some(time) = entry.modified {
        let when = ago(time, std::time::SystemTime::now(), vi);
        parts.push(if vi {
            format!("sửa {when}")
        } else {
            format!("changed {when}")
        });
    }
    parts.join(" · ")
}

fn find_files_dialog(
    frame: &mut Frame<'_>,
    form: &mut crate::find_files::Form,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    use crate::find_files::{BUTTON, FILTERS, FOLDER, QUERY};
    let title = tr(
        locale,
        if area.width < 72 {
            "FIND IN FILES"
        } else {
            "FIND IN FILES · Ctrl+F3 / Ctrl+Shift+F"
        },
        if area.width < 72 {
            "TÌM TRONG NHIỀU FILE"
        } else {
            "TÌM TRONG NHIỀU FILE · Ctrl+F3 / Ctrl+Shift+F"
        },
    );
    let body = surface(frame, area, 90, 16, title, theme, hits);
    let compact = body.height < 12 || body.width < 60;
    let mut y = 0;
    if !compact {
        let toggles = [
            (
                !form.options.ignore_case,
                tr(locale, "Match case · Alt+C", "Phân biệt hoa thường · Alt+C"),
                "files-case",
            ),
            (
                form.options.whole_word,
                tr(locale, "Whole word · Alt+W", "Khớp cả từ · Alt+W"),
                "files-word",
            ),
            (form.options.regex, "Regex · Alt+R", "files-regex"),
        ];
        let line = row(body, 0, 1);
        let mut x = line.x;
        for (on, label, action) in toggles {
            let label = format!("{} {label}", if on { "[x]" } else { "[ ]" });
            let width =
                (Line::from(label.as_str()).width() as u16).min(line.right().saturating_sub(x));
            let rect = Rect::new(x, line.y, width, 1);
            text(
                frame,
                rect,
                Line::from(label),
                fg(if on { theme.accent } else { theme.muted }),
            );
            hits.modal_actions.push((rect, action));
            x = x.saturating_add(width + 3).min(line.right());
        }
        y = 2;
    }
    let fields = [
        (QUERY, tr(locale, "Find", "Tìm"), "F › ", "files-query"),
        (
            FOLDER,
            tr(locale, "In folder", "Trong thư mục"),
            "D › ",
            "files-folder",
        ),
        (
            FILTERS,
            tr(
                locale,
                "Files · *.rs *.md !target (empty: all files)",
                "File · *.rs *.md !target (để trống: mọi file)",
            ),
            "* › ",
            "files-filters",
        ),
    ];
    for (index, label, short, action) in fields {
        if !compact {
            text(
                frame,
                row(body, y, 1),
                Line::from(label),
                bold(if index == QUERY {
                    theme.accent
                } else {
                    theme.secondary
                }),
            );
            y += 1;
        }
        let rect = row(body, y, 1);
        let prefix = if compact { short } else { "› " };
        let prefix_width = Line::from(prefix).width() as u16;
        let (value, caret) =
            form.field(index, rect.width.saturating_sub(prefix_width + 2) as usize);
        let focused = form.focus == index;
        text(
            frame,
            rect,
            Line::from(vec![
                Span::raw(prefix),
                Span::styled(
                    safe(&value),
                    fg(theme.text).bg(if focused && form.selected(index) {
                        theme.line
                    } else {
                        theme.raised
                    }),
                ),
            ]),
            fg(if focused { theme.text } else { theme.muted }).bg(theme.raised),
        );
        hits.modal_actions.push((rect, action));
        if focused && rect.height > 0 && rect.width > 3 {
            frame.set_cursor_position((
                rect.x + (caret as u16 + prefix_width).min(rect.width - 1),
                rect.y,
            ));
        }
        y += if compact { 1 } else { 2 };
    }
    let status = match &form.error {
        Some(error) => locale.message(error),
        None => tr(
            locale,
            "Skips hidden, binary, non-UTF-8, >16 MiB and credential files · open tabs: as edited",
            "Bỏ qua file ẩn, nhị phân, không UTF-8, >16 MiB, file bí mật · thẻ đang mở: theo bản đang sửa",
        )
        .into(),
    };
    let status_y = body.height.saturating_sub(if compact { 2 } else { 3 });
    if status_y >= y || compact {
        text(
            frame,
            row(body, status_y.max(y.min(body.height.saturating_sub(2))), 1),
            Line::from(clipped(&status, body.width.saturating_sub(4) as usize)),
            if form.error.is_some() {
                bold(theme.warm)
            } else {
                fg(theme.faint)
            },
        );
    }
    let label = tr(locale, " Find All ", " Tìm tất cả ");
    let width = Line::from(label).width() as u16;
    let rect = Rect::new(
        body.x + 2,
        body.bottom().saturating_sub(1),
        width.min(body.width.saturating_sub(4)),
        1,
    );
    button(
        frame,
        rect,
        label,
        theme,
        form.focus == BUTTON || form.focus == QUERY,
    );
    hits.modal_actions.push((rect, "files-go"));
    let hint = tr(
        locale,
        "Enter Find all · Tab Next field · Esc Close",
        "Enter Tìm tất cả · Tab Ô tiếp · Esc Đóng",
    );
    let hint_x = rect.right() + 2;
    if hint_x < body.right() {
        text(
            frame,
            Rect::new(hint_x, rect.y, body.right().saturating_sub(hint_x + 1), 1),
            Line::from(clipped(
                hint,
                body.right().saturating_sub(hint_x + 1) as usize,
            )),
            fg(theme.muted),
        );
    }
}

/// Status line for a search that found nothing. When the query has letters
/// that differ by case and Match case is on, say so: a wrong case is the
/// most common reason for an empty result.
fn no_matches(locale: Locale, query: &str, options: guinea_core::search::SearchOptions) -> String {
    let cased = query
        .chars()
        .any(|ch| ch.is_lowercase() || ch.is_uppercase());
    if cased && !options.ignore_case && !options.regex {
        tr(
            locale,
            "No matches · Match case is on (Alt+C)",
            "Không có kết quả · đang phân biệt hoa thường (Alt+C)",
        )
        .into()
    } else {
        tr(locale, "No matches", "Không có kết quả").into()
    }
}

fn prompt_vars_dialog(
    frame: &mut Frame<'_>,
    vars: &crate::app::PromptVars,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    // Two rows per variable: its name (and hint), then its value.
    let visible = vars.rows.len().clamp(1, 7);
    let body = surface(
        frame,
        area,
        84,
        6 + 2 * visible as u16,
        tr(
            locale,
            "PROMPT VARIABLES · Alt+Shift+V",
            "BIẾN CỦA PROMPT · Alt+Shift+V",
        ),
        theme,
        hits,
    );
    let missing = vars
        .rows
        .iter()
        .filter(|r| r.required && r.value.is_empty())
        .count();
    let summary = match (locale, missing) {
        (Locale::Vi, 0) => format!("{} biến · đã điền đủ", vars.rows.len()),
        (Locale::Vi, n) => format!("{} biến · còn {n} biến cần điền", vars.rows.len()),
        (_, 0) => format!("{} variable(s) · all filled in", vars.rows.len()),
        (_, n) => format!("{} variable(s) · {n} still empty", vars.rows.len()),
    };
    // A short screen keeps the fields: without the summary and the footer
    // (Tab / Enter / Esc still work), the chosen variable's value row shows.
    let compact = body.height < 6;
    if !compact {
        text(
            frame,
            row(body, 0, 1),
            Line::from(summary),
            bold(theme.accent),
        );
    }
    let list = if compact {
        row(body, 0, body.height)
    } else {
        row(body, 2, body.height.saturating_sub(4))
    };
    let per_page = (list.height / 2).max(1) as usize;
    let top = vars.selected.saturating_sub(per_page - 1);
    for (offset, (index, item)) in vars
        .rows
        .iter()
        .enumerate()
        .skip(top)
        .take(per_page)
        .enumerate()
    {
        let y = list.y + 2 * offset as u16;
        let chosen = index == vars.selected;
        let mark = if item.required && item.value.is_empty() {
            "*"
        } else {
            " "
        };
        let mut label = vec![Span::styled(
            format!("{mark}{}", item.name),
            if chosen {
                bold(theme.accent)
            } else {
                fg(theme.text)
            },
        )];
        if let Some(hint) = &item.hint {
            label.push(Span::styled(format!("  {hint}"), fg(theme.muted)));
        }
        text(
            frame,
            Rect::new(list.x, y, list.width, 1),
            Line::from(label),
            Style::default(),
        );
        if y + 1 < list.bottom() {
            let first = item.value.lines().next().unwrap_or("");
            let more = item.value.contains('\n');
            let shown = format!(
                "{first}{}",
                if more {
                    tr(locale, " … (several lines)", " … (nhiều dòng)")
                } else {
                    ""
                }
            );
            let value = format!(
                " › {}{}",
                input_tail(&shown, list.width.saturating_sub(6) as usize),
                if chosen { "│" } else { "" }
            );
            text(
                frame,
                Rect::new(list.x, y + 1, list.width, 1),
                Line::from(value),
                Style::default()
                    .bg(if chosen { theme.raised } else { theme.panel })
                    .fg(theme.text),
            );
        }
    }
    let footer = if vars.copy {
        tr(
            locale,
            "Tab/↑↓ next · Enter copy prompt · Esc close",
            "Tab/↑↓ chuyển · Enter chép prompt · Esc đóng",
        )
    } else {
        tr(
            locale,
            "Tab/↑↓ next · Enter save · Alt+Shift+C save and copy · Esc close",
            "Tab/↑↓ chuyển · Enter lưu · Alt+Shift+C lưu và chép · Esc đóng",
        )
    };
    if !compact {
        text(
            frame,
            row(body, body.height.saturating_sub(1), 1),
            Line::from(footer),
            fg(theme.muted),
        );
    }
}

fn prompt_insert_dialog(
    frame: &mut Frame<'_>,
    insert: &crate::app::PromptInsert,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    let rows = insert.rows.len().clamp(3, 12) as u16;
    let body = surface(
        frame,
        area,
        76,
        5 + rows,
        tr(
            locale,
            "INSERT INTO PROMPT · Alt+Shift+I",
            "CHÈN VÀO PROMPT · Alt+Shift+I",
        ),
        theme,
        hits,
    );
    text(
        frame,
        row(body, 0, 1),
        Line::from(tr(
            locale,
            "The tab's selection, or its whole text, goes in at the caret",
            "Vùng chọn của tab, hoặc toàn bộ nội dung, được chèn tại con trỏ",
        )),
        fg(theme.muted),
    );
    let list = row(body, 2, body.height.saturating_sub(4));
    let top = insert
        .selected
        .saturating_sub(list.height.max(1) as usize - 1);
    let vi = locale == Locale::Vi;
    for (offset, (index, (_, title, chars, selection))) in insert
        .rows
        .iter()
        .enumerate()
        .skip(top)
        .take(list.height as usize)
        .enumerate()
    {
        let chosen = index == insert.selected;
        let detail = format!(
            "{} {}{}",
            crate::app::group_digits(*chars, vi),
            if vi { "ký tự" } else { "characters" },
            if *selection {
                if vi {
                    " · vùng chọn"
                } else {
                    " · selection"
                }
            } else {
                ""
            }
        );
        let width = list.width as usize;
        let name_width = width.saturating_sub(detail.chars().count() + 2);
        let line = format!(
            " {:<name_width$} {detail}",
            clipped(title, name_width.saturating_sub(1)),
        );
        text(
            frame,
            Rect::new(list.x, list.y + offset as u16, list.width, 1),
            Line::from(clipped(&line, width)),
            Style::default()
                .bg(if chosen { theme.raised } else { theme.panel })
                .fg(if chosen { theme.text } else { theme.muted }),
        );
    }
    text(
        frame,
        row(body, body.height.saturating_sub(1), 1),
        Line::from(tr(
            locale,
            "↑↓ choose · Enter insert · Esc close",
            "↑↓ chọn · Enter chèn · Esc đóng",
        )),
        fg(theme.muted),
    );
}

fn mcp_setup_dialog(
    frame: &mut Frame<'_>,
    setup: &crate::mcp_setup::McpSetup,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    use crate::mcp_setup::CLIENTS;
    let vi = locale == Locale::Vi;
    let snippet = setup.snippet();
    // The whole line or config shows, wrapped: it is what gets copied.
    let wrap = |width: usize| -> Vec<String> {
        snippet
            .lines()
            .flat_map(|line| {
                let chars: Vec<char> = line.chars().collect();
                if chars.is_empty() {
                    return vec![String::new()];
                }
                chars
                    .chunks(width.max(10))
                    .map(|c| c.iter().collect::<String>())
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    // Rows for the height: a narrower guess than the dialog will have.
    let snippet_rows = wrap(area.width.min(86).saturating_sub(14) as usize).len() as u16;
    let body = surface(
        frame,
        area,
        86,
        13 + snippet_rows,
        tr(locale, "CONNECT AI APPS · MCP", "KẾT NỐI ỨNG DỤNG AI · MCP"),
        theme,
        hits,
    );
    let width = body.width.saturating_sub(2) as usize;
    let mut y = 0u16;
    let line = |frame: &mut Frame<'_>, y: &mut u16, content: Line<'static>| {
        if *y < body.height {
            text(frame, row(body, *y, 1), content, Style::default());
        }
        *y += 1;
    };
    line(
        frame,
        &mut y,
        Line::styled(
            clipped(
                tr(
                    locale,
                    "AI apps read your prompt library over MCP (read only).",
                    "Ứng dụng AI đọc thư viện prompt qua MCP (chỉ đọc).",
                ),
                width,
            ),
            fg(theme.muted),
        ),
    );
    y += 1;
    let label_width = 16usize;
    let field = |name: &str, value: String| {
        let name = clipped(name, label_width - 1);
        let pad = label_width.saturating_sub(Line::from(name.as_str()).width());
        Line::from(vec![
            Span::styled(format!("{name}{}", " ".repeat(pad)), fg(theme.muted)),
            Span::styled(
                clipped(&value, width.saturating_sub(label_width)),
                bold(theme.text),
            ),
        ])
    };
    let server = format!(
        "{} --mcp",
        if setup.program.contains(' ') {
            format!("\"{}\"", setup.program)
        } else {
            setup.program.clone()
        }
    );
    line(
        frame,
        &mut y,
        field(tr(locale, "Server command", "Lệnh máy chủ"), server),
    );
    let library = setup.library.as_deref().map_or_else(
        || {
            tr(
                locale,
                "(no settings folder)",
                "(không có thư mục thiết lập)",
            )
            .to_string()
        },
        |folder| {
            format!(
                "{} · {} prompt{}",
                crate::paths::display(folder).to_string_lossy(),
                crate::app::group_digits(setup.prompts, vi),
                if vi || setup.prompts == 1 { "" } else { "s" }
            )
        },
    );
    line(
        frame,
        &mut y,
        field(tr(locale, "Prompt library", "Thư viện"), library),
    );
    line(
        frame,
        &mut y,
        field(
            tr(locale, "Project folder", "Thư mục dự án"),
            tr(
                locale,
                "the AI app's working folder, or --root FOLDER",
                "thư mục làm việc của ứng dụng AI, hoặc --root THƯ_MỤC",
            )
            .to_string(),
        ),
    );
    y += 1;
    // The client chips, then the snippet in a raised block.
    if y < body.height {
        let chips_row = row(body, y, 1);
        let mut x = chips_row.x;
        for (index, client) in CLIENTS.iter().enumerate() {
            let chosen = index == setup.client;
            let label = format!(" {} {client} ", index + 1);
            let w = (Line::from(label.as_str()).width() as u16)
                .min(chips_row.right().saturating_sub(x));
            if w < 4 {
                break;
            }
            let rect = Rect::new(x, chips_row.y, w, 1);
            text(
                frame,
                rect,
                Line::from(clipped(&label, w as usize)),
                if chosen {
                    bold(theme.canvas).bg(theme.accent)
                } else {
                    fg(theme.text).bg(theme.raised)
                },
            );
            const ACTIONS: [&str; 5] = [
                "mcp-client-0",
                "mcp-client-1",
                "mcp-client-2",
                "mcp-client-3",
                "mcp-client-4",
            ];
            hits.modal_actions.push((rect, ACTIONS[index]));
            x += w + 1;
        }
    }
    y += 2;
    let wrapped = wrap(row(body, 0, 1).width.saturating_sub(1) as usize);
    for snippet_line in &wrapped {
        if y >= body.height.saturating_sub(3) {
            break;
        }
        let rect = row(body, y, 1);
        text(
            frame,
            rect,
            Line::from(clipped(&format!(" {snippet_line}"), rect.width as usize)),
            fg(theme.accent).bg(theme.raised),
        );
        y += 1;
    }
    let note = row(body, body.height.saturating_sub(3), 1);
    text(
        frame,
        note,
        Line::from(clipped(setup.note(vi), width)),
        fg(theme.secondary),
    );
    let footer = row(body, body.height.saturating_sub(1), 1);
    let copy = tr(locale, "Enter Copy", "Enter Chép");
    let w = Line::from(copy).width() as u16 + 4;
    let rect = Rect::new(footer.x, footer.y, w.min(footer.width), 1);
    button(frame, rect, copy, theme, true);
    hits.modal_actions.push((rect, "mcp-copy"));
    let keys = tr(
        locale,
        "← → / 1–5 app · Esc back",
        "← → / 1–5 ứng dụng · Esc quay lại",
    );
    text(
        frame,
        Rect::new(
            rect.right() + 2,
            footer.y,
            footer.width.saturating_sub(w + 2),
            1,
        ),
        Line::from(clipped(keys, footer.width.saturating_sub(w + 2) as usize)),
        fg(theme.muted),
    );
}

/// F2 `check-update`: this version, the latest one, and how this copy gets
/// it. `keeps`: the tabs come back when the editor opens again.
#[allow(clippy::too_many_arguments)]
fn update_dialog(
    frame: &mut Frame<'_>,
    dialog: &crate::app::update_ui::UpdateDialog,
    updates: &crate::app::update_ui::Updates,
    keeps: bool,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    use guinea_update::Install;
    let vi = locale == Locale::Vi;
    let newer = updates.newer().filter(|_| !updates.asked());
    let itself = updates.install.updates_itself();
    // What happens, wrapped to the width the dialog will have.
    let mut about = Vec::new();
    let mut command = None;
    let width = area.width.saturating_sub(4).min(80).saturating_sub(6) as usize;
    if let Some(version) = newer {
        let mut say = match (&updates.install, vi) {
            (Install::Archive(_), true) => format!(
                "Guinea Note đóng lại, tải bản {version} từ GitHub, kiểm tra mã SHA-256, thay file chương trình rồi tự mở lại."
            ),
            (Install::Archive(_), false) => format!(
                "Guinea Note closes, downloads {version} from GitHub, checks its SHA-256, replaces the program and opens again."
            ),
            (Install::NpmGlobal, true) => {
                format!("Guinea Note đóng lại, npm cài bản {version}, rồi tự mở lại.")
            }
            (Install::NpmGlobal, false) => {
                format!("Guinea Note closes, npm installs {version}, and it opens again.")
            }
            (Install::Npx, true) => "npx giữ bản đã tải. Chạy lệnh này để dùng bản mới:".into(),
            (Install::Npx, false) => "npx keeps the copy it has. This command runs the new one:".into(),
            (Install::NpmOther, true) => {
                "Bản này nằm trong node_modules của một dự án hoặc trình quản lý gói khác. Cập nhật ở đó, ví dụ:".into()
            }
            (Install::NpmOther, false) => {
                "This copy belongs to a project's node_modules or another package manager. Update it there, for example:".into()
            }
            (Install::Source, true) => "Bản này được tự build từ mã nguồn. Cập nhật bằng cách build lại:".into(),
            (Install::Source, false) => "This copy was built from source. Update it by building again:".into(),
        };
        if itself && keeps {
            say.push_str(tr(
                locale,
                " Your tabs come back, unsaved ones too.",
                " Các thẻ mở lại như cũ, kể cả thẻ chưa lưu.",
            ));
        }
        about = wrap_value(&say, width);
        command = Some(if itself {
            // What is new in it, for those who look before updating.
            version.page()
        } else {
            updates.install.command(version)
        });
    } else if let Some(error) = updates.error.as_ref().filter(|_| !updates.asked()) {
        about = wrap_value(&error.describe(vi), width);
    }
    let command_rows: Vec<String> = command
        .iter()
        .flat_map(|text| wrap_value(text, width.saturating_sub(2)))
        .collect();
    // Borders, a blank row, the three facts, the text and the link or
    // command with a blank row before each, a blank row, note and buttons.
    let part = |rows: usize| if rows == 0 { 0 } else { rows as u16 + 1 };
    let height = 2 + 1 + 3 + part(about.len()) + part(command_rows.len()) + 3;
    let body = surface(
        frame,
        area,
        80,
        height,
        tr(locale, "UPDATE GUINEA NOTE", "CẬP NHẬT GUINEA NOTE"),
        theme,
        hits,
    );
    let room = row(body, 0, 1).width as usize;
    let last = body.height.saturating_sub(1);
    // A short screen gives up the blank rows first.
    let gap = u16::from(body.height >= height - 2);
    let mut y = gap;
    let line = |frame: &mut Frame<'_>, y: &mut u16, content: Line<'static>, style: Style| {
        // The last two rows are the note and the buttons.
        if *y + 1 < last {
            text(frame, row(body, *y, 1), content, style);
        }
        *y += 1;
    };
    let label_width = 16usize.min(room / 2);
    let (state, good) = updates.line(vi);
    let state_color = if !good {
        theme.warm
    } else if newer.is_some() {
        theme.accent
    } else {
        theme.text
    };
    for (label, value, color) in [
        (
            tr(locale, "This version", "Bản đang dùng"),
            updates.current.to_string(),
            theme.text,
        ),
        (tr(locale, "Latest", "Bản mới nhất"), state, state_color),
        (
            tr(locale, "Installed with", "Cách cài"),
            updates.install.name(vi).to_string(),
            theme.text,
        ),
    ] {
        let label = clipped(label, label_width.saturating_sub(1));
        let pad = label_width.saturating_sub(Line::from(label.as_str()).width());
        let content = Line::from(vec![
            Span::styled(format!("{label}{}", " ".repeat(pad)), fg(theme.muted)),
            Span::styled(
                clipped(&value, room.saturating_sub(label_width)),
                bold(color),
            ),
        ]);
        line(frame, &mut y, content, Style::default());
    }
    if !about.is_empty() {
        y += gap;
        let style = fg(if good { theme.text } else { theme.warm });
        for part in about {
            line(frame, &mut y, Line::from(part), style);
        }
    }
    if !command_rows.is_empty() {
        y += gap;
        for part in command_rows {
            line(
                frame,
                &mut y,
                Line::from(format!(" {part} ")),
                fg(theme.accent).bg(theme.raised),
            );
        }
    }
    if let Some((note, ok)) = &dialog.note {
        text(
            frame,
            row(body, last.saturating_sub(1), 1),
            Line::from(clipped(note, room)),
            fg(if *ok { theme.secondary } else { theme.warm }),
        );
    }
    let close = (tr(locale, "Esc Later", "Esc Để sau"), "update-close", false);
    let back = (tr(locale, "Esc Close", "Esc Đóng"), "update-close", false);
    let again = (
        tr(locale, "R Check again", "R Kiểm tra lại"),
        "update-again",
        false,
    );
    let buttons = if updates.asked() {
        vec![back]
    } else if newer.is_none() {
        vec![
            (
                tr(locale, "Enter Close", "Enter Đóng"),
                "update-primary",
                true,
            ),
            again,
        ]
    } else if itself {
        vec![
            (
                tr(locale, "Enter Update now", "Enter Cập nhật ngay"),
                "update-primary",
                true,
            ),
            (
                tr(locale, "C Copy link", "C Chép liên kết"),
                "update-copy",
                false,
            ),
            close,
        ]
    } else {
        vec![
            (
                tr(locale, "Enter Copy command", "Enter Chép lệnh"),
                "update-primary",
                true,
            ),
            close,
        ]
    };
    let footer = row(body, last, 1);
    let mut x = footer.x;
    for (label, action, primary) in buttons {
        let w = Line::from(label).width() as u16 + 4;
        if x + w > footer.right() {
            if primary {
                // Too narrow for a key and its label: the label alone, cut.
                let rect = Rect::new(x, footer.y, footer.right().saturating_sub(x), 1);
                button(
                    frame,
                    rect,
                    &clipped(label, rect.width as usize),
                    theme,
                    primary,
                );
                hits.modal_actions.push((rect, action));
            }
            break;
        }
        let rect = Rect::new(x, footer.y, w, 1);
        button(frame, rect, label, theme, primary);
        hits.modal_actions.push((rect, action));
        x += w + 1;
    }
}

fn prompt_templates_dialog(
    frame: &mut Frame<'_>,
    list: &crate::app::PromptTemplates,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    let rows = list.rows.len().clamp(3, 12) as u16;
    let body = surface(
        frame,
        area,
        78,
        7 + rows,
        if list.into.is_none() {
            tr(
                locale,
                "NEW AI PROMPT · Alt+Shift+P",
                "PROMPT AI MỚI · Alt+Shift+P",
            )
        } else {
            tr(
                locale,
                "INSERT A TEMPLATE · Alt+Shift+T",
                "CHÈN MẪU · Alt+Shift+T",
            )
        },
        theme,
        hits,
    );
    text(
        frame,
        row(body, 0, 1),
        Line::from(if list.into.is_none() {
            tr(
                locale,
                "Start blank, or from a template you then fill in",
                "Bắt đầu từ trang trống, hoặc từ một mẫu để điền tiếp",
            )
        } else {
            tr(
                locale,
                "The template's sections go in at the caret",
                "Các mục của mẫu được chèn tại con trỏ",
            )
        }),
        fg(theme.muted),
    );
    let list_area = row(body, 2, body.height.saturating_sub(5));
    let visible = list_area.height.max(1) as usize;
    let top = list.selected.saturating_sub(visible - 1);
    let width = list_area.width as usize;
    let title_width = list
        .rows
        .iter()
        .map(|r| Line::from(r.title.as_str()).width())
        .max()
        .unwrap_or(0)
        .min(width / 2)
        + 2;
    for (offset, (index, item)) in list
        .rows
        .iter()
        .enumerate()
        .skip(top)
        .take(visible)
        .enumerate()
    {
        let chosen = index == list.selected;
        let number = if index < 9 {
            format!(" {} ", index + 1)
        } else {
            "   ".into()
        };
        let title = clipped(&item.title, title_width.saturating_sub(1));
        let pad = title_width.saturating_sub(Line::from(title.as_str()).width());
        let rest = width.saturating_sub(3 + title_width);
        let rect = Rect::new(list_area.x, list_area.y + offset as u16, list_area.width, 1);
        let bg = if chosen { theme.raised } else { theme.panel };
        text(
            frame,
            rect,
            Line::from(vec![
                Span::styled(number, fg(theme.accent).bg(bg)),
                Span::styled(
                    format!("{title}{}", " ".repeat(pad)),
                    bold(if chosen { theme.accent } else { theme.text }).bg(bg),
                ),
                Span::styled(clipped(&item.description, rest), fg(theme.muted).bg(bg)),
            ]),
            Style::default().bg(bg),
        );
    }
    if let Some(folder) = &list.folder {
        let shown = crate::paths::display(folder).to_string_lossy().into_owned();
        let label = format!("{} {shown}", tr(locale, "Your templates:", "Mẫu của bạn:"));
        text(
            frame,
            row(body, body.height.saturating_sub(2), 1),
            Line::from(clipped(&label, body.width.saturating_sub(2) as usize)),
            fg(theme.faint),
        );
    }
    text(
        frame,
        row(body, body.height.saturating_sub(1), 1),
        Line::from(tr(
            locale,
            "↑↓ / 1–9 choose · Enter use · Esc close",
            "↑↓ / 1–9 chọn · Enter dùng · Esc đóng",
        )),
        fg(theme.muted),
    );
}

fn send_rows_dialog(
    frame: &mut Frame<'_>,
    send: &crate::app::SendRows,
    area: Rect,
    theme: Theme,
    locale: Locale,
    hits: &mut HitRegions,
) {
    use crate::review::grid::Export;
    let vi = locale == Locale::Vi;
    let list_rows = send.targets.len().clamp(2, 10) as u16;
    let body = surface(
        frame,
        area,
        74,
        9 + list_rows,
        tr(
            locale,
            "SEND ROWS TO A PROMPT · p",
            "GỬI DÒNG VÀO PROMPT · p",
        ),
        theme,
        hits,
    );
    let summary = if vi {
        format!(
            "{} dòng đang hiện (đã lọc và sắp xếp) · {} cột{}",
            crate::app::group_digits(send.rows, true),
            send.cols,
            if send.capped {
                " · tối đa 5.000 dòng"
            } else {
                ""
            }
        )
    } else {
        format!(
            "{} as shown (filtered and sorted) · {}{}",
            crate::app::plural(send.rows, "row"),
            crate::app::plural(send.cols, "column"),
            if send.capped {
                " · 5,000 rows at most"
            } else {
                ""
            }
        )
    };
    text(
        frame,
        row(body, 0, 1),
        Line::from(summary),
        bold(theme.accent),
    );
    let mut formats = vec![Span::styled(
        tr(locale, "Format  ", "Định dạng  "),
        fg(theme.muted),
    )];
    for format in Export::ALL {
        let chosen = format == send.format;
        formats.push(Span::styled(
            format!(" {} ", format.label()),
            if chosen {
                bold(theme.canvas).bg(theme.accent)
            } else {
                fg(theme.text).bg(theme.raised)
            },
        ));
        formats.push(Span::raw(" "));
    }
    text(
        frame,
        row(body, 2, 1),
        Line::from(formats),
        Style::default(),
    );
    text(
        frame,
        row(body, 4, 1),
        Line::from(tr(locale, "Into", "Gửi vào")),
        fg(theme.muted),
    );
    let list = row(body, 5, body.height.saturating_sub(7));
    let top = send
        .selected
        .saturating_sub(list.height.max(1) as usize - 1);
    for (offset, (index, (_, label))) in send
        .targets
        .iter()
        .enumerate()
        .skip(top)
        .take(list.height as usize)
        .enumerate()
    {
        let chosen = index == send.selected;
        text(
            frame,
            Rect::new(list.x, list.y + offset as u16, list.width, 1),
            Line::from(clipped(&format!(" {label}"), list.width as usize)),
            Style::default()
                .bg(if chosen { theme.raised } else { theme.panel })
                .fg(if chosen { theme.text } else { theme.muted })
                .add_modifier(if chosen {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        );
    }
    text(
        frame,
        row(body, body.height.saturating_sub(1), 1),
        Line::from(tr(
            locale,
            "←→ format (M/C/J) · ↑↓ prompt · Enter send · Esc close",
            "←→ định dạng (M/C/J) · ↑↓ prompt · Enter gửi · Esc đóng",
        )),
        fg(theme.muted),
    );
}

#[cfg(test)]
mod no_matches_tests {
    use super::{Locale, no_matches};
    use guinea_core::search::SearchOptions;

    #[test]
    fn hint_names_match_case_only_when_it_could_matter() {
        let exact = SearchOptions::default();
        let folded = SearchOptions {
            ignore_case: true,
            ..SearchOptions::default()
        };
        let regex = SearchOptions {
            regex: true,
            ..SearchOptions::default()
        };
        assert_eq!(
            no_matches(Locale::En, "Nguyễn", exact),
            "No matches · Match case is on (Alt+C)"
        );
        assert_eq!(
            no_matches(Locale::Vi, "nguyễn", exact),
            "Không có kết quả · đang phân biệt hoa thường (Alt+C)"
        );
        assert_eq!(no_matches(Locale::En, "Nguyễn", folded), "No matches");
        assert_eq!(no_matches(Locale::En, "Nguyễn", regex), "No matches");
        assert_eq!(no_matches(Locale::En, "1234 ->", exact), "No matches");
        assert_eq!(no_matches(Locale::Vi, "12", exact), "Không có kết quả");
    }
}

#[cfg(test)]
mod wrap_value_tests {
    use super::wrap_value;

    #[test]
    fn paths_break_between_folder_names() {
        let path = r"C:\Users\minhpham\AppData\Local\Temp\gn-tour-xb1n4qds\notes.md";
        let rows = wrap_value(path, 48);
        assert_eq!(
            rows,
            [
                r"C:\Users\minhpham\AppData\Local\Temp\",
                r"gn-tour-xb1n4qds\notes.md"
            ]
        );
        assert_eq!(rows.concat(), path);
        assert_eq!(
            wrap_value("/home/an/tài liệu/ghi chú.md", 12),
            ["/home/an/", "tài liệu/", "ghi chú.md"]
        );
        // A name longer than the row still splits; short values stay whole.
        assert_eq!(wrap_value("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrap_value("UTF-8", 20), ["UTF-8"]);
        assert_eq!(wrap_value("", 20), [""]);
    }
}
