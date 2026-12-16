use crate::{
    app::{Action, App, Choice, HitRegions, Modal},
    i18n::Locale,
    render::safe,
    theme::Theme,
    workspace_render::{clipped, input_tail, panel},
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
/// 1-cell Consolas-safe (`EAW = Neutral`) icon for F2 Command Palette rows.
fn command_icon(id: &str) -> &'static str {
    match id {
        "open" | "open-path" | "open-recent" => "⌂",
        "new" => "+",
        "save" | "save-as" | "reload" => "▪",
        "find" | "replace" | "find-next" | "find-prev" | "find-in-files" | "goto" => "◊",
        "preview" | "split" | "review" | "review-tab" | "review-table" | "source" | "outline" => {
            "►"
        }
        "settings" | "wrap" | "focus" | "line-ending" | "crlf" | "lf" => "☼",
        "file-info" | "tabs" | "compare" | "compare-previous" => "♦",
        "bookmark" | "next-bookmark" | "prev-bookmark" | "mark" | "clear-marks" => "◆",
        "help" => "?",
        "commands" | "complete" => "»",
        _ => "▸",
    }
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
    let width = area.width.saturating_sub(4).min(width);
    let height = area.height.saturating_sub(2).min(height);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    let shadow = Rect::new(
        rect.x + 1,
        rect.y + 1,
        width.min(area.right().saturating_sub(rect.x + 1)),
        height.min(area.bottom().saturating_sub(rect.y + 1)),
    );
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.canvas)),
        shadow,
    );
    frame.render_widget(Clear, rect);
    let block = panel("", theme, true)
        .border_style(fg(if warning { theme.warm } else { theme.secondary }))
        .title(Line::styled(
            format!(
                " {} ",
                clipped(title, rect.width.saturating_sub(8) as usize)
            ),
            bold(if warning { theme.warm } else { theme.text }).bg(theme.raised),
        ));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    // No mouse-only close mark in the corner: Esc closes every dialog, and
    // dialogs that need it show their own Cancel / Keep working button.
    hits.modal = rect;
    inner
}
fn text(frame: &mut Frame<'_>, area: Rect, value: impl Into<Line<'static>>, style: Style) {
    frame.render_widget(Paragraph::new(value.into()).style(style), area);
}
/// Draws the F9 fields from `info.top`, starting `first` rows into `body`,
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
        (Line::from(safe(&field.value))
            .width()
            .div_ceil(value_width as usize)
            .clamp(1, 4)) as u16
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
        frame.render_widget(
            Paragraph::new(safe(&field.value))
                .style(fg(theme.text))
                .wrap(Wrap { trim: false }),
            Rect::new(body.x + value_x, y, value_width, height),
        );
        y += height + gap;
    }
    rows.max(1) as usize
}

fn row(area: Rect, offset: u16, height: u16) -> Rect {
    Rect::new(
        area.x + 2,
        area.y + offset,
        area.width.saturating_sub(4),
        height.min(area.height.saturating_sub(offset)),
    )
}
fn button(frame: &mut Frame<'_>, rect: Rect, label: &str, theme: Theme, primary: bool) {
    text(
        frame,
        rect,
        Line::from(label.to_owned()),
        Style::default()
            .bg(if primary { theme.accent } else { theme.raised })
            .fg(if primary { theme.canvas } else { theme.text })
            .add_modifier(Modifier::BOLD),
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
    let label_line = |width: u16| {
        Line::from(clipped(label, width as usize)).alignment(ratatui::layout::Alignment::Center)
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
    let hits = &mut app.hits;
    match app.modal.as_mut() {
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
                for (on, label, action) in toggles {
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
                    spans.push(Span::raw(safe(&preview[..at.start])));
                    spans.push(Span::styled(safe(&preview[at.clone()]), mark));
                    spans.push(Span::raw(safe(&preview[at.end..])));
                } else {
                    spans.push(Span::raw(safe(preview)));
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
            // Title, question, detail line and explanation for each action.
            let (title, question, detail, explain) = match action {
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
                Action::OpenLarge { path, .. } => (
                    tr(locale, "LARGE FILE", "FILE LỚN"),
                    tr(
                        locale,
                        "Open this large file?",
                        "Mở file dung lượng lớn này?",
                    )
                    .to_string(),
                    crate::paths::text(path),
                    message.split(" Y ").next().unwrap_or(message),
                ),
            };
            // Tall enough for the text, the buttons and the hints, no more.
            let text_width = area
                .width
                .saturating_sub(4)
                .min(72)
                .saturating_sub(6)
                .max(1);
            let wanted = 2 // borders
                + 1 // top padding
                + 2 // question and the gap below it
                + u16::from(!detail.is_empty())
                + (Line::from(explain).width() as u16).div_ceil(text_width)
                + 1 // gap above the buttons
                + 3 // buttons
                + 1; // key hints
            let body = surface_toned(frame, area, 72, wanted, title, theme, hits, true);
            // Bottom up: key hints, buttons, then the text in what is left,
            // so the text can never run under the buttons.
            let footer = u16::from(body.height >= 9);
            let button_height = if body.height >= 7 { 3 } else { 1 };
            let buttons_y = body.bottom().saturating_sub(footer + button_height);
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
            let explain_rows = (Line::from(explain).width() as u16).div_ceil(width.max(1));
            line(
                frame,
                &mut y,
                explain_rows,
                Paragraph::new(explain)
                    .style(fg(theme.muted))
                    .wrap(Wrap { trim: true }),
            );
            // One button per choice, the last taking the rounding remainder.
            let count = choices.len().max(1) as u16;
            let gap = if width >= count * 12 { 2 } else { 1 };
            let each = width.saturating_sub(gap * (count - 1)) / count;
            let mut x = body.x + 2;
            for (index, choice) in choices.iter().enumerate() {
                let last = index + 1 == choices.len();
                let w = if last {
                    (body.x + 2 + width).saturating_sub(x)
                } else {
                    each
                };
                let rect = Rect::new(x, buttons_y, w, button_height);
                x += w + gap;
                let (key, label, id) = match choice {
                    Choice::Save => (
                        "S",
                        match action {
                            Action::Quit => tr(locale, "Save all & quit", "Lưu hết & thoát"),
                            _ if untitled => tr(locale, "Save as…", "Lưu thành…"),
                            _ => tr(locale, "Save", "Lưu"),
                        },
                        "confirm-save",
                    ),
                    Choice::Accept => match action {
                        Action::Close | Action::CloseTab(_) => {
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
                    },
                    Choice::Cancel => ("Esc", tr(locale, "Cancel", "Hủy"), "cancel"),
                };
                let inner = w.saturating_sub(if button_height >= 3 { 2 } else { 0 }) as usize;
                let full = format!("{key}  {label}");
                let shown = if Line::from(full.as_str()).width() + 2 <= inner {
                    full
                } else {
                    label.to_string()
                };
                let tone = match choice {
                    Choice::Save => Tone::Primary,
                    Choice::Accept if matches!(action, Action::OpenLarge { .. }) => Tone::Primary,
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
                    Action::Quit => tr(locale, "D discard", "D bỏ"),
                    Action::Reload | Action::OpenLarge { .. } => {
                        tr(locale, "Y confirm", "Y xác nhận")
                    }
                };
                let hint = format!(
                    "{}{} · {}",
                    tr(
                        locale,
                        "Tab / ← → move · Enter choose · ",
                        "Tab / ← → chọn · Enter thực hiện · "
                    ),
                    if can_save {
                        format!("{} · {accept}", tr(locale, "S save", "S lưu"))
                    } else {
                        accept.to_string()
                    },
                    tr(locale, "Esc cancel", "Esc hủy"),
                );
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
            let body = surface(
                frame,
                area,
                88,
                if command { 24 } else { 16 },
                tr(locale, "OPEN / SEARCH / SAVE", "MỞ / TÌM / LƯU"),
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
                    let icon_prefix = if width >= 48 {
                        format!("{} ", command_icon(command.id))
                    } else {
                        String::new()
                    };
                    let described = format!(
                        "{:<names$} {icon_prefix}{text_only}{}",
                        command.id,
                        reason.map_or(String::new(), |r| format!(" — {}", locale.tr(r)))
                    );
                    // As many bindings as fit beside the description; the
                    // primary key always comes first.
                    let room = width.saturating_sub(Line::from(described.as_str()).width() + 3);
                    let mut keys = String::new();
                    for binding in command.keys {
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
                text(
                    frame,
                    row(body, 5, 2),
                    Line::from(tr(
                        locale,
                        "Enter to submit · Esc to keep working",
                        "Enter để thực hiện · Esc để tiếp tục làm việc",
                    )),
                    fg(theme.muted),
                );
            }
            let y = body.bottom().saturating_sub(2);
            let cancel = Rect::new(body.x + 2, y, 16.min(body.width / 2), 1);
            let submit = Rect::new(
                cancel.right() + 2,
                y,
                body.width.saturating_sub(cancel.width + 6).min(20),
                1,
            );
            button(
                frame,
                cancel,
                tr(locale, " Esc Cancel ", " Esc Hủy "),
                theme,
                false,
            );
            button(
                frame,
                submit,
                tr(locale, " Enter Submit ", " Enter Thực hiện "),
                theme,
                true,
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
                        .map(Line::from)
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
                    Line::from(clipped(&title, title_width as usize)),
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
                (" Switch ", " Chuyển ", "tabs-switch"),
                (" Save ", " Lưu ", "tabs-save"),
                (" Close ", " Đóng ", "tabs-close"),
                (" + New ", " + Mới ", "tabs-new"),
                (" Cancel ", " Hủy ", "cancel"),
            ] {
                let label = tr(locale, en, vi);
                let width = Line::from(label).width() as u16;
                if x + width > body.right() {
                    break;
                }
                let rect = Rect::new(x, body.bottom().saturating_sub(2), width, 1);
                button(frame, rect, label, theme, action == "tabs-switch");
                hits.modal_actions.push((rect, action));
                x += width + 2;
            }
            text(
                frame,
                row(body, body.height.saturating_sub(1), 1),
                Line::from(tr(
                    locale,
                    "↑↓ / Tab Select · Enter Switch · ^S Save · ^W Close · ^N New · Esc Cancel",
                    "↑↓ / Tab Chọn · Enter Chuyển · ^S Lưu · ^W Đóng · ^N Mới · Esc Hủy",
                )),
                fg(theme.muted),
            );
        }
        Some(Modal::Settings {
            selected,
            wrap,
            theme: chosen_theme,
            focus,
        }) => {
            let theme_label = |name: crate::theme::ThemeName| {
                let (en, vi) = name.label();
                tr(locale, en, vi)
            };
            let body = surface(
                frame,
                area,
                88,
                24,
                tr(locale, "SETTINGS · F10", "THIẾT LẬP · F10"),
                theme,
                hits,
            );
            let on_off = |on: bool| {
                if on {
                    tr(locale, "On", "Bật")
                } else {
                    tr(locale, "Off", "Tắt")
                }
            };
            let marker = |index: u8| if *focus == index { "›" } else { " " };
            if body.height < 20 {
                // Compact: one button per row above Apply/Cancel; the label
                // row is dropped first when the dialog is very short.
                let mut items = Vec::new();
                if body.height >= 7 {
                    items.push(None);
                }
                items.extend([
                    Some((
                        format!(
                            "{} Tiếng Việt",
                            if *focus == 0 && *selected == Locale::Vi {
                                "›"
                            } else {
                                " "
                            }
                        ),
                        *selected == Locale::Vi,
                        "settings-vi",
                    )),
                    Some((
                        format!(
                            "{} English",
                            if *focus == 0 && *selected == Locale::En {
                                "›"
                            } else {
                                " "
                            }
                        ),
                        *selected == Locale::En,
                        "settings-en",
                    )),
                    Some((
                        format!(
                            "{} {}: {}",
                            marker(1),
                            tr(locale, "Word wrap", "Tự xuống dòng"),
                            on_off(*wrap)
                        ),
                        *wrap,
                        "settings-wrap",
                    )),
                    Some((
                        format!(
                            "{} {}: {}",
                            marker(2),
                            tr(locale, "Theme", "Giao diện"),
                            theme_label(*chosen_theme)
                        ),
                        false,
                        "settings-theme",
                    )),
                ]);
                let rows = body.height.saturating_sub(1);
                for (offset, item) in items.into_iter().enumerate() {
                    let offset = offset as u16;
                    if offset >= rows {
                        break;
                    }
                    let rect = row(body, offset, 1);
                    match item {
                        None => text(
                            frame,
                            rect,
                            Line::from(tr(locale, "Language", "Ngôn ngữ")),
                            bold(theme.text),
                        ),
                        Some((label, chosen, action)) => {
                            button(frame, rect, &label, theme, chosen);
                            hits.modal_actions.push((rect, action));
                        }
                    }
                }
                let y = body.bottom().saturating_sub(1);
                let apply = Rect::new(body.x + 2, y, body.width.saturating_sub(6) / 2, 1);
                let cancel = Rect::new(apply.right() + 2, y, apply.width, 1);
                button(frame, apply, tr(locale, "Apply", "Áp dụng"), theme, true);
                button(frame, cancel, tr(locale, "Cancel", "Hủy"), theme, false);
                hits.modal_actions.push((apply, "settings-apply"));
                hits.modal_actions.push((cancel, "cancel"));
                return true;
            }
            text(
                frame,
                row(body, 1, 1),
                Line::from(tr(locale, "GENERAL  /  LANGUAGE", "CHUNG  /  NGÔN NGỮ")),
                bold(theme.secondary),
            );
            text(
                frame,
                row(body, 3, 1),
                Line::from(tr(
                    locale,
                    "Make this workspace feel like yours.",
                    "Ngôn ngữ phù hợp với cách bạn làm việc.",
                )),
                bold(theme.text),
            );
            text(
                frame,
                row(body, 5, 2),
                Line::from(tr(
                    locale,
                    "Choose the language for menus, dialogs and messages.",
                    "Chọn ngôn ngữ cho menu, hộp thoại và thông báo.",
                )),
                fg(theme.muted),
            );
            let cards = row(body, 8, 5);
            if *focus == 0 {
                text(
                    frame,
                    Rect::new(body.x, cards.y + 2, 1, 1),
                    Line::from("›"),
                    bold(theme.accent),
                );
            }
            let width = cards.width.saturating_sub(2) / 2;
            for (index, language, title, subtitle, action) in [
                (0, Locale::Vi, "Tiếng Việt", "Vietnamese", "settings-vi"),
                (1, Locale::En, "English", "Tiếng Anh", "settings-en"),
            ] {
                let rect = Rect::new(cards.x + index * (width + 2), cards.y, width, cards.height);
                let chosen = *selected == language;
                let block = panel(if chosen { " ● " } else { " ○ " }, theme, chosen);
                let inner = block.inner(rect);
                frame.render_widget(block, rect);
                frame.render_widget(
                    Paragraph::new(vec![
                        Line::styled(
                            format!("  {title}"),
                            bold(if chosen { theme.accent } else { theme.text }),
                        ),
                        Line::styled(format!("  {subtitle}"), fg(theme.muted)),
                    ]),
                    inner,
                );
                hits.modal_actions.push((rect, action));
            }
            text(
                frame,
                row(body, 14, 1),
                Line::from(tr(locale, "VIEW", "HIỂN THỊ")),
                bold(theme.secondary),
            );
            let rect = row(body, 15, 1);
            let focused = *focus == 1;
            let label = tr(locale, "Word wrap", "Tự xuống dòng");
            let detail = tr(
                locale,
                "long lines continue on the next row · Alt+Z",
                "dòng dài tiếp tục ở hàng dưới · Alt+Z",
            );
            text(
                frame,
                Rect::new(body.x, rect.y, 1, 1),
                Line::from(marker(1)),
                bold(theme.accent),
            );
            text(
                frame,
                rect,
                Line::from(vec![
                    Span::styled(
                        format!("[{}] {label}  ", if *wrap { "x" } else { " " }),
                        bold(if focused { theme.accent } else { theme.text }),
                    ),
                    Span::styled(detail.to_string(), fg(theme.muted)),
                ]),
                if focused {
                    Style::default().bg(theme.raised)
                } else {
                    Style::default()
                },
            );
            hits.modal_actions.push((rect, "settings-wrap"));
            // Theme: one chip per palette; the screen behind the dialog
            // already shows the chosen one.
            let rect = row(body, 16, 1);
            let focused = *focus == 2;
            text(
                frame,
                Rect::new(body.x, rect.y, 1, 1),
                Line::from(marker(2)),
                bold(theme.accent),
            );
            let label = format!("{}  ", tr(locale, "Theme", "Giao diện"));
            let label_width = Line::from(label.as_str()).width() as u16;
            text(
                frame,
                Rect::new(rect.x, rect.y, label_width.min(rect.width), 1),
                Line::from(label.clone()),
                bold(if focused { theme.accent } else { theme.text }),
            );
            let chips: Vec<(crate::theme::ThemeName, String, u16)> = crate::theme::ThemeName::ALL
                .into_iter()
                .map(|name| {
                    let text = format!(" {} ", theme_label(name));
                    let width = Line::from(text.as_str()).width() as u16;
                    (name, text, width)
                })
                .collect();
            let needed = label_width + chips.iter().map(|(_, _, w)| w + 1).sum::<u16>();
            if needed <= rect.width {
                let mut x = rect.x + label_width;
                for (name, text, width) in chips {
                    let chip = Rect::new(x, rect.y, width, 1);
                    button(frame, chip, &text, theme, name == *chosen_theme);
                    hits.modal_actions.push((
                        chip,
                        match name {
                            crate::theme::ThemeName::Navy => "settings-theme-navy",
                            crate::theme::ThemeName::Graphite => "settings-theme-graphite",
                            crate::theme::ThemeName::Light => "settings-theme-light",
                            crate::theme::ThemeName::Contrast => "settings-theme-contrast",
                        },
                    ));
                    x += width + 1;
                }
            } else {
                let chip = Rect::new(
                    rect.x + label_width.min(rect.width),
                    rect.y,
                    rect.width.saturating_sub(label_width),
                    1,
                );
                button(
                    frame,
                    chip,
                    &format!(" ‹ {} › ", theme_label(*chosen_theme)),
                    theme,
                    true,
                );
                hits.modal_actions.push((chip, "settings-theme"));
            }
            let footer = body.bottom().saturating_sub(2);
            let apply = Rect::new(body.x + 2, footer, 22.min(body.width.saturating_sub(4)), 1);
            button(
                frame,
                apply,
                tr(locale, " Enter  Apply ", " Enter  Áp dụng "),
                theme,
                true,
            );
            hits.modal_actions.push((apply, "settings-apply"));
            let cancel = Rect::new(
                body.x + 27,
                footer,
                19.min(body.width.saturating_sub(28)),
                1,
            );
            button(
                frame,
                cancel,
                tr(locale, " Esc  Cancel ", " Esc  Hủy "),
                theme,
                false,
            );
            hits.modal_actions.push((cancel, "cancel"));
            text(
                frame,
                row(body, body.height.saturating_sub(1), 1),
                Line::from(tr(
                    locale,
                    "↑↓ Choose · ← → / Space Change · saved for the next launch after Apply",
                    "↑↓ Chọn mục · ← → / Space Đổi · lưu cho lần mở sau khi Áp dụng",
                )),
                fg(theme.muted),
            );
        }
        Some(Modal::ReviewOptions { selected }) => {
            let can_close = app.tabs[active].review.mode != crate::review::ViewMode::Source;
            let body = surface(
                frame,
                area,
                90,
                if can_close { 20 } else { 18 },
                tr(locale, "REVIEW OPTIONS · F8", "CHẾ ĐỘ REVIEW · F8"),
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
                    tr(locale, "1  ▸ Split view", "1  ▸ Xem song song"),
                    tr(
                        locale,
                        "Source + review, side by side with synced scrolling.",
                        "Nguồn + bản xem trong hai khung, cuộn đồng bộ.",
                    ),
                    "review-split",
                ),
                (
                    1,
                    tr(locale, "2  ♦ Review tab", "2  ♦ Tab review riêng"),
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
                if picker.recent_mode {
                    tr(locale, "RECENT FILES", "FILE GẦN ĐÂY")
                } else {
                    tr(locale, "OPEN FILE", "MỞ FILE")
                },
                theme,
                hits,
            );
            picker.hits = crate::file_picker::Hits::default();
            let compact = body.height < 12;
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
                Rect::new(body.x + 12, parent.y, body.width.saturating_sub(14), 1),
                // As the user would type it (no `\\?\` on Windows), keeping
                // the end: the current folder matters more than the drive.
                Line::from(input_tail(
                    &crate::paths::text(&picker.root),
                    body.width.saturating_sub(14) as usize,
                )),
                fg(theme.muted),
            );
            if !compact {
                text(
                    frame,
                    row(body, 3, 1),
                    Line::from(if picker.recent_mode {
                        tr(
                            locale,
                            "Recently opened files · Ctrl+R folder · Delete forgets one",
                            "File mở gần đây · Ctrl+R thư mục · Delete bỏ một mục",
                        )
                    } else {
                        tr(
                            locale,
                            "Choose a file to open · Ctrl+R recent files",
                            "Chọn file cần mở · Ctrl+R file gần đây",
                        )
                    }),
                    bold(theme.text),
                );
            }
            let query = format!(
                " › {}│",
                input_tail(&picker.query, body.width.saturating_sub(9) as usize)
            );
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
            for (offset, &entry_index) in picker
                .filtered
                .iter()
                .skip(picker.top)
                .take(picker.height)
                .enumerate()
            {
                let entry = &picker.entries[entry_index];
                let selected = picker.top + offset == picker.selected;
                let icon = if entry.directory {
                    "▸"
                } else if entry.missing {
                    "×"
                } else if entry.symlink {
                    "›"
                } else {
                    "·"
                };
                let label = format!("{} {icon} {}", if selected { "▌" } else { " " }, entry.name);
                let line = Line::from(vec![Span::styled(
                    clipped(
                        &label,
                        list.width
                            .saturating_sub(if list.width >= 38 { 17 } else { 0 })
                            as usize,
                    ),
                    if selected {
                        bold(theme.text)
                    } else {
                        fg(if entry.missing {
                            theme.faint
                        } else if entry.directory {
                            theme.secondary
                        } else {
                            theme.muted
                        })
                    },
                )]);
                frame.render_widget(
                    Paragraph::new(line).style(Style::default().bg(if selected {
                        theme.raised
                    } else {
                        theme.panel
                    })),
                    Rect::new(list.x, list.y + offset as u16, list.width, 1),
                );
                let kind = if entry.directory {
                    tr(locale, "Folder", "Thư mục")
                } else if entry.missing {
                    tr(locale, "Missing", "Không còn")
                } else {
                    guinea_syntax::Language::detect(Some(&entry.path)).label()
                };
                if list.width >= 38 {
                    text(
                        frame,
                        Rect::new(
                            list.right().saturating_sub(15),
                            list.y + offset as u16,
                            15,
                            1,
                        ),
                        Line::from(clipped(kind, 14)),
                        fg(if entry.directory {
                            theme.accent
                        } else {
                            theme.faint
                        }),
                    );
                }
            }
            if picker.filtered.is_empty() && !picker.recent_mode {
                text(
                    frame,
                    list,
                    Line::from(tr(
                        locale,
                        "No matching files · enter a path to open or create a buffer",
                        "Không có file khớp · nhập đường dẫn để mở hoặc tạo bộ đệm",
                    )),
                    fg(theme.muted),
                );
            }
            let status = if picker.status.is_empty() {
                format!(
                    "{} {}{}",
                    picker.filtered.len(),
                    tr(locale, "entries", "mục"),
                    if picker.capped {
                        tr(locale, " · 10,000-entry cap", " · giới hạn 10.000 mục")
                    } else {
                        ""
                    }
                )
            } else {
                locale.message(&picker.status)
            };
            if !compact {
                text(
                    frame,
                    row(body, body.height - 4, 1),
                    Line::from(clipped(&status, body.width.saturating_sub(4) as usize)),
                    fg(theme.secondary),
                );
            }
            let button_width = (body.width.saturating_sub(6) / 2).min(20);
            let open = Rect::new(body.x + 2, body.bottom() - 2, button_width, 1);
            let cancel = Rect::new(open.right() + 2, body.bottom() - 2, button_width, 1);
            button(
                frame,
                open,
                tr(locale, " Enter  Open ", " Enter  Mở "),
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
                Line::from(tr(
                    locale,
                    "Double-click / Enter Open · Wheel Browse · Tab Complete · Alt+Up Parent",
                    "Nhấp đúp / Enter Mở · Cuộn Duyệt · Tab Hoàn tất · Alt+Up Thư mục cha",
                )),
                fg(theme.muted),
            );
        }
        Some(Modal::FileInfo(info)) => {
            let body = surface(
                frame,
                area,
                100,
                30,
                tr(locale, "FILE DETAILS · F9", "THÔNG TIN FILE · F9"),
                theme,
                hits,
            );
            if body.height < 3 {
                return true;
            }
            // Small terminals drop the name/summary header and list the
            // fields from the top, so F9 still shows its content at 30×9.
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
                    Line::from(format!("{} · UTF-8", details.language)),
                    fg(theme.secondary),
                );
                let summary = format!(
                    " {} {}    │    {} {}    │    {} ",
                    tr(locale, "SIZE", "DUNG LƯỢNG"),
                    crate::file_info::bytes(details.size),
                    details.lines,
                    tr(locale, "lines", "dòng"),
                    if details.dirty {
                        tr(locale, "MODIFIED", "ĐÃ SỬA")
                    } else {
                        tr(locale, "SAVED / UNCHANGED", "ĐÃ LƯU / CHƯA SỬA")
                    }
                );
                text(
                    frame,
                    row(body, 4, 2),
                    Line::from(summary),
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
