//! Workspace surfaces and interaction geometry. All text edits stay in core.
use guinea_core::TextBuffer;
use guinea_syntax::Language;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    app::{App, HitRegions},
    i18n::Locale,
    render::{LinePaint, paint_row, safe, styled_line},
    review::ViewMode,
    theme::Theme,
};

/// The narrowest review body that has room for the contents panel beside
/// the content.
const OUTLINE_MIN_BODY: u16 = 92;

fn text_style(color: ratatui::style::Color) -> Style {
    Style::default().fg(color)
}
fn bold(color: ratatui::style::Color) -> Style {
    text_style(color).add_modifier(Modifier::BOLD)
}

pub(crate) fn clipped(text: &str, width: usize) -> String {
    let safe = safe(text);
    if Line::from(safe.as_str()).width() <= width {
        return safe;
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut cells = 0;
    for grapheme in safe.graphemes(true) {
        let size = Line::from(grapheme).width();
        if cells + size >= width {
            break;
        }
        out.push_str(grapheme);
        cells += size;
    }
    out.push('…');
    out
}

/// `line` cut to `width` cells, ending in "…" when visible text was cut,
/// so a label never stops mid-word against whatever is drawn next to it.
/// Styles and alignment are kept; cutting only trailing blanks adds no mark.
pub(crate) fn fit_line(line: Line<'static>, width: usize) -> Line<'static> {
    if line.width() <= width {
        return line;
    }
    let mut cut = Line::default().style(line.style);
    cut.alignment = line.alignment;
    let visible: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    let mut cells = 0;
    let mut keep = 0;
    for grapheme in visible.graphemes(true) {
        let size = Line::from(grapheme).width();
        if cells + size > width {
            break;
        }
        cells += size;
        keep += grapheme.len();
    }
    let rest_blank = visible[keep..].trim().is_empty();
    // Room for the mark: drop graphemes until "…" fits.
    if !rest_blank {
        while cells + 1 > width && keep > 0 {
            let last = visible[..keep].graphemes(true).next_back().unwrap_or("");
            keep -= last.len();
            cells -= Line::from(last).width();
        }
        // "word…", not "word …".
        keep = visible[..keep].trim_end().len();
    }
    let mut taken = 0;
    for span in line.spans {
        if taken >= keep {
            break;
        }
        let len = span.content.len();
        let end = (keep - taken).min(len);
        cut.spans
            .push(Span::styled(span.content[..end].to_string(), span.style));
        taken += len;
    }
    if !rest_blank && width > 0 {
        let style = cut.spans.last().map(|s| s.style).unwrap_or_default();
        cut.spans.push(Span::styled("…", style));
    }
    cut
}

pub(crate) fn input_tail(text: &str, width: usize) -> String {
    let safe = safe(text);
    if Line::from(safe.as_str()).width() <= width {
        return safe;
    }
    let mut cells = 1;
    let mut start = safe.len();
    for (byte, grapheme) in safe.grapheme_indices(true).rev() {
        cells += Line::from(grapheme).width();
        if cells > width {
            break;
        }
        start = byte;
    }
    format!("…{}", &safe[start..])
}

pub(crate) fn panel(title: &str, theme: Theme, focused: bool) -> Block<'static> {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(text_style(if focused { theme.accent } else { theme.line }))
        .style(Style::default().bg(theme.panel).fg(theme.text));
    // An empty title would still draw "  " before any title added later
    // (dialogs add their own), leaving a gap after the corner.
    if title.is_empty() {
        return block;
    }
    block.title(Line::styled(
        format!(" {title} "),
        bold(if focused { theme.accent } else { theme.muted }),
    ))
}

/// Renders the tab management cluster (`Tabs n/m` + action buttons) right-aligned
/// inside `row` without exceeding `max_width` cells. Returns the width consumed.
fn draw_tab_controls(
    frame: &mut Frame<'_>,
    app: &mut App,
    row: Rect,
    max_width: usize,
    bg: ratatui::style::Color,
    theme: Theme,
) -> u16 {
    if row.is_empty() || max_width == 0 {
        return 0;
    }
    let locale = app.config.language;
    let key = crate::commands::short_key;
    let count = format!("{}/{}", app.active + 1, app.tabs.len());
    let new = format!("+ {}", locale.tr("New"));
    let save = locale.tr("Save");
    let close = locale.tr("Close");
    let previous = "<";
    let next = ">";
    let all = locale.tr("All");
    // AI prompts are the main new feature: their button stays in sight
    // before the keys of the others do.
    let prompt = "+ Prompt";
    let wide_prompt: Vec<(String, &str)> = vec![
        (format!(" {new} {} ", key("new")), "new"),
        (format!(" {prompt} {} ", key("new-prompt")), "new-prompt"),
        (format!(" {save} {} ", key("save")), "save"),
        (format!(" {close} {} ", key("close")), "close"),
        (format!(" {previous} {} ", key("prev")), "prev"),
        (format!(" {} {next} ", key("next")), "next"),
        (format!(" {all} {} ", key("tabs")), "tabs"),
    ];
    let medium_prompt: Vec<(String, &str)> = vec![
        (format!(" {new} {} ", key("new")), "new"),
        (format!(" {prompt} "), "new-prompt"),
        (format!(" {save} {} ", key("save")), "save"),
        (format!(" {close} "), "close"),
        (format!(" {previous} "), "prev"),
        (format!(" {next} "), "next"),
        (format!(" {all} {} ", key("tabs")), "tabs"),
    ];
    let wide: Vec<(String, &str)> = vec![
        (format!(" {new} {} ", key("new")), "new"),
        (format!(" {save} {} ", key("save")), "save"),
        (format!(" {close} {} ", key("close")), "close"),
        (format!(" {previous} {} ", key("prev")), "prev"),
        (format!(" {} {next} ", key("next")), "next"),
        (format!(" {all} {} ", key("tabs")), "tabs"),
    ];
    let medium: Vec<(String, &str)> = vec![
        (format!(" {new} "), "new"),
        (format!(" {save} "), "save"),
        (format!(" {close} "), "close"),
        (format!(" {previous} "), "prev"),
        (format!(" {next} "), "next"),
        (format!(" {all} {} ", key("tabs")), "tabs"),
    ];
    let narrow: Vec<(String, &str)> = vec![
        (" + ".to_string(), "new"),
        (format!(" {previous} "), "prev"),
        (format!(" {next} "), "next"),
        (format!(" {} ", key("tabs")), "tabs"),
    ];
    let labelled = format!(" {} {count}", locale.tr("Tabs"));
    let bare = format!(" {count}");
    let width_of = |count: &str, controls: &[(String, &str)]| {
        Line::from(count).width()
            + controls
                .iter()
                .map(|(label, _)| Line::from(label.as_str()).width() + 1)
                .sum::<usize>()
    };
    let variants = [
        (&labelled, wide_prompt),
        (&labelled, medium_prompt),
        (&labelled, wide),
        (&labelled, medium),
        (&labelled, narrow.clone()),
        (&bare, narrow),
    ];
    let choice = variants
        .iter()
        .position(|(count, controls)| width_of(count, controls) <= max_width)
        .unwrap_or(variants.len() - 1);
    let (count, controls) = variants.into_iter().nth(choice).expect("a variant");
    let cluster = (width_of(count, &controls) as u16).min(row.width);
    let mut x = row.right() - cluster;
    let count_width = Line::from(count.as_str()).width() as u16;
    frame.render_widget(
        Paragraph::new(count.clone()).style(
            Style::default()
                .bg(bg)
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(x, row.y, count_width.min(row.right() - x), 1),
    );
    x += count_width;
    for (label, action) in controls {
        let width = Line::from(label.as_str()).width() as u16;
        if x + 1 + width > row.right() {
            break;
        }
        x += 1;
        let rect = Rect::new(x, row.y, width, 1);
        let locked = app.tabs[app.active].ai_action.is_some() && matches!(action, "save" | "close");
        let base =
            Style::default()
                .bg(theme.raised)
                .fg(if locked { theme.faint } else { theme.text });
        // The key inside the label is the accent part, as in the menu.
        let shortcut = key(action);
        let line = match label.rfind(shortcut.as_str()).filter(|_| !locked) {
            Some(at) if action != "tabs" || label.trim() != shortcut => Line::from(vec![
                Span::styled(label[..at].to_string(), base),
                Span::styled(
                    shortcut.clone(),
                    base.fg(theme.accent).add_modifier(Modifier::BOLD),
                ),
                Span::styled(label[at + shortcut.len()..].to_string(), base),
            ]),
            _ => Line::from(Span::styled(
                label.clone(),
                if matches!(action, "new" | "new-prompt") && !locked {
                    base.fg(theme.accent)
                } else {
                    base
                },
            )),
        };
        frame.render_widget(Paragraph::new(line).style(base), rect);
        app.hits.actions.push((rect, action));
        x += width;
    }
    cluster
}

/// The main menu and version share the top row, followed by tab management
/// on the last row; a third row, when the screen has room, keeps a blank
/// line between the two menus so they never touch. Compact terminals show
/// tab management beside the tabs.
fn header(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme) {
    header_actions(frame, app, Rect::new(area.x, area.y, area.width, 1), theme);
    if area.height > 1 {
        let controls_row = Rect::new(area.x, area.bottom() - 1, area.width.saturating_sub(1), 1);
        draw_tab_controls(
            frame,
            app,
            controls_row,
            controls_row.width as usize,
            theme.canvas,
            theme,
        );
    }
}

fn header_actions(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme) {
    let locale = app.config.language;
    const ACTIONS: [(&str, [&str; 4]); 5] = [
        ("open", ["Open file", "Open", "Open", "Open"]),
        (
            "find",
            ["Find/Replace", "Find/Replace", "Find", "Find/Replace"],
        ),
        ("preview", ["Review", "View", "View", "View"]),
        ("settings", ["Settings", "Settings", "Settings", ""]),
        ("file-info", ["Info", "Info", "Info", ""]),
    ];
    let button = |label: &str, command: &str| {
        let key = crate::commands::short_key(command);
        let text = if label.is_empty() {
            String::new()
        } else {
            format!("{} ", locale.tr(label))
        };
        Line::from(vec![
            Span::raw(" "),
            Span::styled(text, text_style(theme.text)),
            Span::styled(key, bold(theme.accent)),
            Span::raw(" "),
        ])
    };
    let title = Line::from(vec![
        Span::styled("Guinea ", bold(theme.text)),
        Span::styled("Note", bold(theme.accent)),
        match app.updates.newer() {
            // A newer version is out: the version names it, and a click
            // opens the Update dialog.
            Some(newer) => Span::styled(format!(" ↑ {newer}"), bold(theme.secondary)),
            None => Span::styled(
                concat!(" v", env!("CARGO_PKG_VERSION")),
                text_style(theme.faint),
            ),
        },
    ]);
    let title_width = title.width() as u16;
    let choose = |width, variants| {
        (0..variants).find(|&variant| {
            let buttons: u16 = ACTIONS
                .iter()
                .map(|(command, labels)| button(labels[variant], command).width() as u16 + 1)
                .sum();
            buttons <= width
        })
    };
    // Keep a label on each action when reserving room for the version.
    let with_title = choose(area.width.saturating_sub(title_width + 2), 3);
    let menu_right = if with_title.is_some() {
        let title_x = area.right() - title_width - 1;
        frame.render_widget(
            Paragraph::new(title),
            Rect::new(title_x, area.y, title_width, 1),
        );
        app.hits
            .actions
            .push((Rect::new(title_x, area.y, title_width, 1), "check-update"));
        title_x
    } else {
        area.right()
    };
    let variant = with_title.or_else(|| choose(area.width, 4)).unwrap_or(3);
    let mut x = area.x + 1;
    for (command, labels) in ACTIONS {
        let line = button(labels[variant], command);
        let width = line.width() as u16;
        if x + width > menu_right {
            break;
        }
        let rect = Rect::new(x, area.y, width, 1);
        frame.render_widget(
            Paragraph::new(line).style(Style::default().bg(theme.raised)),
            rect,
        );
        app.hits.actions.push((rect, command));
        x += width + 1;
    }
}

fn tab_label(tab: &crate::app::Tab, welcome: bool, locale: Locale) -> String {
    let name = if welcome {
        locale.tr("Welcome").into_owned()
    } else {
        let title = tab.title(locale);
        if tab.review_source.is_some() {
            format!(
                "{} · {}",
                if locale == Locale::Vi {
                    "Xem"
                } else {
                    "Review"
                },
                title.strip_suffix(" [Review]").unwrap_or(&title)
            )
        } else {
            title
        }
    };
    format!(
        " {}{} {} ",
        if tab.ai_action.is_some() {
            "AI · "
        } else {
            ""
        },
        clipped(&name, 25),
        if tab.document.is_dirty() { "●" } else { " " },
    )
}

/// One dedicated tab strip row: uses the full row width for open tabs when the
/// tab management controls live in the top header (`show_controls == false`),
/// or shares the row with compact controls on short/compact viewports.
fn tabs(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme, show_controls: bool) {
    if area.is_empty() {
        return;
    }
    let row = Rect::new(area.x, area.y, area.width, 1);
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.panel)),
        row,
    );
    let locale = app.config.language;
    let welcome = app.welcome();
    // " 3 main.rs ●" (" 3 AI · main.rs" while AI works), then the close button.
    let label_for = |tab: &crate::app::Tab, index: usize| {
        let label = tab_label(tab, welcome, locale);
        let label = label.trim_end();
        let (ai, name) = label
            .trim_start()
            .strip_prefix("AI · ")
            .map_or(("", label.trim_start()), |name| ("AI · ", name));
        format!(" {} {ai}{name}", index + 1)
    };
    let cluster = if show_controls {
        let all_tabs = app
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| Line::from(label_for(tab, index)).width() + 4)
            .sum::<usize>()
            + 3;
        let room = (area.width as usize).saturating_sub((area.width as usize / 2).min(56));
        let max_w = (area.width as usize).saturating_sub(all_tabs).max(room);
        draw_tab_controls(frame, app, row, max_w, theme.panel, theme)
    } else {
        0
    };
    // Each tab is its label, a 3-cell close button and a 1-cell divider. One
    // cell on each side is reserved for the ‹ / › markers that show tabs
    // scrolled out of the strip.
    let label = |index: usize| label_for(&app.tabs[index], index);
    let span = |index: usize| Line::from(label(index)).width() + 4;
    let strip_width = if cluster > 0 {
        area.width.saturating_sub(cluster + 1)
    } else {
        area.width
    };
    app.hits.tab_strip = Rect::new(area.x, area.y, strip_width, 1);
    if strip_width < 8 {
        return;
    }
    let fits = strip_width.saturating_sub(2) as usize;
    let mut first = app.active;
    let mut used = span(first);
    while first > 0 && used + span(first - 1) <= fits {
        first -= 1;
        used += span(first);
    }
    let right = area.x + strip_width - 1;
    let mut x = area.x + 1;
    if first > 0 {
        frame.render_widget(
            Paragraph::new("‹").style(Style::default().bg(theme.panel).fg(theme.warm)),
            Rect::new(area.x, area.y, 1, 1),
        );
    }
    for index in first..app.tabs.len() {
        let label = label(index);
        let width = ((Line::from(label.as_str()).width() + 3) as u16).min(right - x);
        if width < 6 {
            break;
        }
        let selected = index == app.active;
        let background = if selected { theme.raised } else { theme.panel };
        let rect = Rect::new(x, area.y, width, 1);
        let name_style =
            Style::default()
                .bg(background)
                .fg(if app.tabs[index].ai_action.is_some() {
                    theme.accent
                } else if selected {
                    theme.text
                } else {
                    theme.muted
                });
        frame.render_widget(
            Paragraph::new(clipped(&label, width.saturating_sub(3) as usize)).style(if selected {
                name_style.add_modifier(Modifier::BOLD)
            } else {
                name_style
            }),
            rect,
        );
        if selected && app.tabs[index].ai_action.is_none() {
            // The active tab's number is the accent marker (no extra row).
            let digits = (index + 1).to_string().len() as u16;
            frame.render_widget(
                Paragraph::new((index + 1).to_string()).style(
                    Style::default()
                        .bg(background)
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Rect::new(x + 1, area.y, digits.min(width.saturating_sub(4)), 1),
            );
        }
        app.hits.tabs.push((rect, index));
        let locked = app.tabs[index].ai_action.is_some();
        let close = Rect::new(rect.right() - 3, rect.y, 3, 1);
        let mark = if locked { "·" } else { "x" };
        frame.render_widget(
            Paragraph::new(format!(" {mark} ")).style(Style::default().bg(background).fg(
                if selected && !locked {
                    theme.warm
                } else {
                    theme.faint
                },
            )),
            close,
        );
        if !locked {
            app.hits.tab_closes.push((close, index));
        }
        x += width;
        let last = index + 1 == app.tabs.len();
        if !last && x < right {
            frame.render_widget(
                Paragraph::new("│").style(Style::default().bg(theme.panel).fg(theme.line)),
                Rect::new(x, area.y, 1, 1),
            );
            x += 1;
        }
        if !last && (x >= right || x + 6 > right || x + span(index + 1) as u16 > right) {
            frame.render_widget(
                Paragraph::new("›").style(Style::default().bg(theme.panel).fg(theme.warm)),
                Rect::new(right, area.y, 1, 1),
            );
            break;
        }
    }
}

/// File path and context drawn into the top border of the editor or review
/// panel (after its title), instead of a separate row above it.
/// The word completion list under the word being completed, or above it
/// when there is more room there. It may cover the frame around the editor.
fn completion_popup(
    frame: &mut Frame<'_>,
    popup: Option<&crate::complete::Popup>,
    locale: Locale,
    caret: (u16, u16),
    bounds: Rect,
    theme: Theme,
) {
    use crate::complete::SHOWN;
    let Some(popup) = popup else {
        return;
    };
    let waiting = popup.job.is_some();
    let below_room = bounds.bottom().saturating_sub(caret.1 + 1) as usize;
    let above_room = caret.1.saturating_sub(bounds.y) as usize;
    let wanted = if waiting {
        1
    } else {
        popup.items.len().clamp(1, SHOWN)
    } + 2;
    let (below, room) = if below_room >= wanted || below_room >= above_room {
        (true, below_room)
    } else {
        (false, above_room)
    };
    if room < 3 || bounds.width < 8 {
        return;
    }
    let height = wanted.min(room);
    let visible = height - 2;
    // Keep the selection inside the rows that fit.
    let top = if popup.selected < popup.top {
        popup.selected
    } else if popup.selected >= popup.top + visible {
        popup.selected + 1 - visible
    } else {
        popup.top
    };
    let rows: Vec<&str> = if waiting {
        Vec::new()
    } else {
        popup
            .items
            .iter()
            .skip(top)
            .take(visible)
            .map(String::as_str)
            .collect()
    };
    let wait = locale.tr("Collecting words…");
    let count = format!(" {}/{} ", popup.selected + 1, popup.items.len());
    let widest = rows
        .iter()
        .map(|row| Line::from(*row).width())
        .max()
        .unwrap_or_else(|| Line::from(wait.as_ref()).width());
    let max_width = (bounds.width as usize).min(42);
    let width = (widest + 4).max(count.len() + 2).max(12).min(max_width) as u16;
    // Align the list with the start of the word when it fits.
    let prefix_cells = Line::from(popup.prefix.as_str()).width() as u16;
    let x = caret
        .0
        .saturating_sub(prefix_cells + 1)
        .max(bounds.x)
        .min(bounds.right().saturating_sub(width));
    let y = if below {
        caret.1 + 1
    } else {
        caret.1 - height as u16
    };
    let area = Rect::new(x, y, width, height as u16);
    // A blank column on each side keeps the text behind off the frame.
    for side in [
        x.checked_sub(1).filter(|&l| l + 1 >= bounds.x),
        Some(area.right()),
    ] {
        if let Some(column) = side.filter(|&c| c < bounds.right()) {
            let strip = Rect::new(column, y, 1, height as u16);
            frame.render_widget(ratatui::widgets::Clear, strip);
            frame.render_widget(
                Paragraph::new("").style(Style::default().bg(theme.panel)),
                strip,
            );
        }
    }
    frame.render_widget(ratatui::widgets::Clear, area);
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(text_style(theme.accent))
        .style(Style::default().bg(theme.raised).fg(theme.text));
    if !waiting {
        block = block.title_bottom(Line::from(count).alignment(Alignment::Right));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_width = inner.width.saturating_sub(2) as usize;
    if waiting {
        frame.render_widget(
            Paragraph::new(format!(" {}", clipped(&wait, text_width)))
                .style(text_style(theme.muted)),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        return;
    }
    for (offset, word) in rows.iter().enumerate() {
        let selected = top + offset == popup.selected;
        let shown = clipped(word, text_width);
        let split = popup.prefix.chars().count().min(shown.chars().count());
        let byte = shown
            .char_indices()
            .nth(split)
            .map_or(shown.len(), |(i, _)| i);
        let (head, tail) = shown.split_at(byte);
        let row = Rect::new(inner.x, inner.y + offset as u16, inner.width, 1);
        let line = if selected {
            frame.render_widget(
                Paragraph::new("").style(Style::default().bg(theme.accent)),
                row,
            );
            Line::from(format!(" {shown}")).style(
                Style::default()
                    .bg(theme.accent)
                    .fg(theme.canvas)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Line::from(vec![
                Span::raw(" "),
                Span::styled(head.to_string(), bold(theme.accent)),
                Span::styled(tail.to_string(), text_style(theme.text)),
            ])
        };
        frame.render_widget(Paragraph::new(line), row);
    }
}

/// The switch on an AI answer's top border: its formatted view or its raw
/// text, in the same place in both. Returns the cells it took.
fn answer_switch(frame: &mut Frame<'_>, app: &mut App, end: u16, y: u16, room: usize) -> usize {
    let theme = app.theme();
    let vi = app.config.language == Locale::Vi;
    let mode = app.tabs[app.active].review.mode;
    let key = format!(" {} ", crate::commands::short_key("preview"));
    let parts = [
        (
            if vi { " Xem " } else { " View " },
            ViewMode::Review,
            "answer-view",
        ),
        (
            if vi { " Thô " } else { " Raw " },
            ViewMode::Source,
            "answer-raw",
        ),
    ];
    let cells = |text: &str| Line::from(text).width();
    let pills = parts.iter().map(|part| cells(part.0)).sum::<usize>();
    let width = pills + cells(&key);
    if width > room {
        return 0;
    }
    let mut x = end - width as u16;
    for (label, shows, action) in parts {
        let style = if mode == shows {
            Style::default()
                .fg(theme.canvas)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text).bg(theme.raised)
        };
        let rect = Rect::new(x, y, cells(label) as u16, 1);
        frame.render_widget(Paragraph::new(label).style(style), rect);
        if mode != shows {
            app.hits.actions.push((rect, action));
        }
        x += rect.width;
    }
    frame.render_widget(
        Paragraph::new(key.as_str()).style(Style::default().fg(theme.muted).bg(theme.panel)),
        Rect::new(x, y, cells(&key) as u16, 1),
    );
    width
}

/// What the active AI answer was asked with, for its header: the context,
/// the model and the time it took (those that are known).
fn asked_with(app: &App) -> Vec<String> {
    let locale = app.config.language;
    let vi = locale == Locale::Vi;
    let Some(answer) = app.tabs[app.active].local_ai.as_deref() else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    if !answer.context.is_empty() {
        let contexts = app.contexts();
        let name = crate::ai_context::find(&contexts, &answer.context)
            .map_or(answer.context.as_str(), |context| context.name(locale));
        parts.push(if vi {
            format!("Ngữ cảnh {name}")
        } else {
            format!("Context {name}")
        });
    }
    if !answer.model.is_empty() {
        parts.push(answer.model.clone());
    }
    if let Some(took) = answer.took {
        parts.push(if took < 60.0 {
            format!("{took:.1} {}", if vi { "giây" } else { "s" })
        } else {
            crate::ai_progress::clock(took as u64, vi)
        });
    }
    parts
}

/// What the link on the top border of a prompt or an AI answer says; `None`
/// where there is nothing at its other end.
fn link_label(app: &App, answer: bool) -> Option<String> {
    let vi = app.config.language == Locale::Vi;
    if !answer && !app.is_prompt_tab(app.active) {
        return None;
    }
    let target = app.ai_link_target()?;
    Some(
        match (answer, app.is_prompt_tab(target), vi) {
            (true, true, true) => " ‹ Về prompt ",
            (true, true, false) => " ‹ To the prompt ",
            (true, false, true) => " ‹ Về bản gốc ",
            (true, false, false) => " ‹ To the original ",
            (false, _, true) => " Câu trả lời AI › ",
            (false, _, false) => " AI answer › ",
        }
        .into(),
    )
}

fn border_info(frame: &mut Frame<'_>, app: &mut App, area: Rect, title: &str, theme: Theme) {
    if area.width < 20 || app.welcome() {
        return;
    }
    let locale = app.config.language;
    // Corner + " TITLE " + "─" on the left, "─" + corner on the right.
    let start = area.x + 2 + Line::from(format!(" {title} ").as_str()).width() as u16;
    let mut end = area.right().saturating_sub(2);
    let answer = app.tabs[app.active].ai_answer();
    if answer {
        let room = end.saturating_sub(start + 1) as usize;
        let taken = answer_switch(frame, app, end, area.y, room);
        // One border cell stays between the switch and what is before it.
        end -= if taken > 0 { taken as u16 + 1 } else { 0 };
    }
    // The way between a prompt and its answer, at the same place in both.
    if let Some(label) = link_label(app, answer) {
        let key = format!("{label}{} ", crate::commands::short_key("ai-link"));
        let room = end.saturating_sub(start) as usize;
        let shown = [key, label]
            .into_iter()
            .find(|label| Line::from(label.as_str()).width() + 24 <= room);
        if let Some(label) = shown {
            let w = Line::from(label.as_str()).width() as u16;
            let rect = Rect::new(end - w, area.y, w, 1);
            frame.render_widget(
                Paragraph::new(label).style(bold(theme.secondary).bg(theme.raised)),
                rect,
            );
            app.hits.actions.push((rect, "ai-link"));
            end -= w + 1;
        }
    }
    let tab = &app.tabs[app.active];
    let path = tab
        .document
        .path
        .as_ref()
        .map(|path| {
            let path = crate::paths::display(path);
            let root = crate::paths::display(&app.root);
            path.strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_else(|| tab.title(locale));
    let (dirty, ai) = app.tabs.iter().filter(|t| t.review_source.is_none()).fold(
        (0usize, 0usize),
        |(dirty, ai), tab| {
            (
                dirty + usize::from(tab.document.is_dirty()),
                ai + usize::from(tab.ai_action.is_some()),
            )
        },
    );
    let path = match tab.large.as_deref() {
        Some(view) => {
            let path = crate::paths::display(&view.path);
            let root = crate::paths::display(&app.root);
            path.strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned()
        }
        None => path,
    };
    let context = if let Some(action) = &tab.ai_action {
        format!(" AI · {} ", locale.ai_action(action))
    } else if let Some(view) = tab.large.as_deref() {
        format!(
            " {} · {} ",
            locale.tr("READ ONLY"),
            crate::file_info::bytes(view.size as usize)
        )
    } else {
        let mode = match tab.review.mode {
            ViewMode::Source => "SOURCE",
            ViewMode::Split => "SPLIT",
            ViewMode::Review => "REVIEW",
        };
        if tab.ai_running() {
            // The status line counts what arrived; a size here would
            // change with every word.
            String::new()
        } else if answer {
            // The switch already names the mode.
            format!(
                " {} ",
                crate::file_info::bytes(tab.document.buffer().len_bytes())
            )
        } else {
            format!(
                " {} · {} · {} ",
                locale.tr(mode),
                crate::app::document_kind(&tab.document),
                crate::file_info::bytes(tab.document.buffer().len_bytes())
            )
        }
    };
    let unsaved = match (dirty, ai) {
        (0, 0) => String::new(),
        (dirty, 0) => format!(" ● {dirty} {} ", locale.tr("unsaved")),
        (dirty, ai) => format!(" AI {ai} · ● {dirty} {} ", locale.tr("unsaved")),
    };
    let available = end.saturating_sub(start) as usize;
    let context_width = Line::from(context.as_str()).width();
    let unsaved_width = Line::from(unsaved.as_str()).width();
    let (show_context, show_unsaved) = if available >= context_width + unsaved_width + 12 {
        (true, unsaved_width > 0)
    } else if available >= context_width + 12 {
        (true, false)
    } else {
        (false, false)
    };
    // One border cell stays visible between the unsaved count and the chip.
    let right_width = if show_context { context_width } else { 0 }
        + if show_unsaved { unsaved_width } else { 0 }
        + usize::from(show_context && show_unsaved);
    let path_width = available.saturating_sub(right_width + 2);
    if path_width >= 4 {
        let shown = format!(" {} ", input_tail(&path, path_width - 2));
        let width = Line::from(shown.as_str()).width() as u16;
        frame.render_widget(
            Paragraph::new(shown).style(Style::default().bg(theme.panel).fg(theme.muted)),
            Rect::new(start, area.y, width, 1),
        );
    }
    let mut x = end - right_width as u16;
    if show_unsaved {
        frame.render_widget(
            Paragraph::new(unsaved).style(Style::default().bg(theme.panel).fg(theme.warm)),
            Rect::new(x, area.y, unsaved_width as u16, 1),
        );
        x += unsaved_width as u16 + u16::from(show_context);
    }
    if show_context {
        frame.render_widget(
            Paragraph::new(context).style(Style::default().bg(theme.raised).fg(
                if tab.ai_action.is_some() {
                    theme.warm
                } else {
                    theme.secondary
                },
            )),
            Rect::new(x, area.y, context_width as u16, 1),
        );
    }
}

fn welcome(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme) {
    crate::welcome::draw(frame, app, area, theme);
}

fn editor(
    frame: &mut Frame<'_>,
    app: &mut App,
    area: Rect,
    theme: Theme,
    tab_controls_in_header: bool,
) {
    app.visible_occurrences = 0;
    let locale = app.config.language;
    // One clean tab bar row; path and file context live in the panel border.
    let regions = stack(area, [1, 0], 1);
    if app.focus_mode {
        let label = format!(
            " {} · {}/{} · F11 {}",
            app.tabs[app.active].title(locale),
            app.active + 1,
            app.tabs.len(),
            if locale == Locale::Vi {
                "Không gian làm việc"
            } else {
                "Workspace"
            }
        );
        frame.render_widget(
            Paragraph::new(clipped(&label, regions[0].width as usize)).style(bold(theme.text)),
            regions[0],
        );
    } else {
        tabs(frame, app, regions[0], theme, !tab_controls_in_header);
    }
    let editor_area = regions[1];
    app.hits.other_pane = Rect::default();
    let other = app
        .split
        .filter(|_| !app.welcome() && editor_area.width >= crate::app::SPLIT_MIN_WIDTH)
        .and_then(|split| {
            app.tabs
                .iter()
                .position(|t| t.id == split.other)
                .map(|index| (index, split.other_left))
        });
    if let Some((other, other_left)) = other {
        let panes = split_panes(editor_area);
        let (other_area, own_area) = if other_left {
            (panes[0], panes[1])
        } else {
            (panes[1], panes[0])
        };
        // The other tab draws as the active one would, then its hit regions
        // are dropped: clicks and keys belong to the focused pane.
        let active = app.active;
        let actions = app.hits.actions.len();
        app.active = other;
        editor_pane(frame, app, other_area, theme, false);
        app.active = active;
        app.hits.actions.truncate(actions);
        let other_syntax = app.syntax_pending;
        app.hits.rows.clear();
        app.hits.vscroll = Rect::default();
        app.hits.hscroll = Rect::default();
        app.hits.caret = None;
        app.hits.review = Rect::default();
        app.hits.outline_room = None;
        app.hits.outline = Rect::default();
        app.hits.grid = None;
        app.hits.other_pane = other_area;
        editor_pane(frame, app, own_area, theme, true);
        app.syntax_pending |= other_syntax;
        return;
    }
    editor_pane(frame, app, editor_area, theme, true);
}

/// One editor pane showing the active tab; `focused` draws the caret and
/// the highlighted frame.
fn editor_pane(
    frame: &mut Frame<'_>,
    app: &mut App,
    mut editor_area: Rect,
    theme: Theme,
    focused: bool,
) {
    let locale = app.config.language;
    app.pane_width = editor_area.width;
    let mode = app.tabs[app.active].review.mode;
    let mut split_review = None;
    if mode != ViewMode::Source && !app.welcome() {
        if mode == ViewMode::Split && editor_area.width >= crate::app::SPLIT_MIN_WIDTH {
            let panes = split_panes(editor_area);
            editor_area = panes[0];
            split_review = Some(panes[1]);
        } else {
            review_panel(frame, app, editor_area, theme, None);
            return;
        }
    }
    let prompt_tab = !app.welcome() && app.is_prompt_tab(app.active);
    let title = locale.tr(if app.welcome() {
        "START HERE"
    } else if app.tabs[app.active].large.is_some() {
        "LARGE FILE"
    } else if prompt_tab {
        "AI PROMPT"
    } else {
        "EDITOR"
    });
    let block = panel(&title, theme, focused);
    let mut body = block.inner(editor_area);
    frame.render_widget(block, editor_area);
    border_info(frame, app, editor_area, &title, theme);
    if prompt_tab && body.height > 3 {
        prompt_bar(frame, app, Rect::new(body.x, body.y, body.width, 1), theme);
        body = Rect::new(body.x, body.y + 1, body.width, body.height - 1);
    }
    app.hits.editor = body;
    app.page_height = body.height.max(1) as usize;
    if body.width < 2 || body.height == 0 {
        return;
    }
    if app.welcome() {
        welcome(frame, app, body, theme);
        return;
    }
    if app.tabs[app.active].large.is_some() {
        large_pane(frame, app, editor_area, body, theme);
        return;
    }
    // The caret hides only while this tab's input is paused; a save, or a
    // job working on another tab, leaves it editable and the caret in place.
    let paused = app.input_paused();
    let tab_width = app.config.tab_width;
    let history = app.config.change_history;
    let caret_pending = app.caret_layout_pending();
    // While the caret line is being indexed it shows as one caret-anchored
    // row, as without wrapping; wrapping resumes when the index lands.
    let wrap = app.config.wrap && !caret_pending;
    let crate::app::Tab {
        document,
        syntax,
        mark,
        compare,
        top,
        top_row,
        left,
        follow_cursor,
        wrap_cache,
        ..
    } = &mut app.tabs[app.active];
    let document = &*document;
    let language = crate::app::document_language(document);
    let cursor_line = document.cursor_line();
    let line_count = document.buffer().len_lines();
    if caret_pending {
        // Never scan a multi-MiB line on the input thread: index it on the
        // layout worker and show a caret-anchored window meanwhile.
        app.layout.request(document, cursor_line, tab_width);
    }
    let cursor_cell = if caret_pending {
        None
    } else {
        let _span = crate::trace::span("cursor_layout");
        Some(document.cursor_cell(tab_width))
    };
    let gutter = if body.width > 14 {
        // One blank column before the numbers keeps them off the border.
        line_count.to_string().len().min(6) + 4
    } else {
        0
    };
    // One blank column after the text keeps it off the right border and
    // the scrollbar, as the blank before the numbers does on the left.
    let padding = usize::from(gutter > 0);
    let width = (body.width as usize)
        .saturating_sub(gutter + padding)
        .max(1);
    let height = body.height as usize;
    app.text_width = width;
    app.hits.editor_text = Rect::new(body.x + gutter as u16, body.y, width as u16, body.height);
    *top = (*top).min(line_count.saturating_sub(1));
    // The caret's row on screen, when wrapping.
    let mut caret_row = 0;
    if wrap {
        *left = 0;
        let rows = wrap_cache.rows(document, *top, width, tab_width).len();
        *top_row = (*top_row).min(rows.saturating_sub(1));
        caret_row = wrap_cache
            .rows(document, cursor_line, width, tab_width)
            .row_of(document.cursor(), cursor_cell, width);
        let caret = (cursor_line, caret_row);
        if *follow_cursor
            && !wrap_cache.visible(document, (*top, *top_row), caret, height, width, tab_width)
        {
            (*top, *top_row) = if caret < (*top, *top_row) {
                caret
            } else {
                wrap_cache.step(document, caret, 1 - height as isize, width, tab_width)
            };
        }
    } else {
        *top_row = 0;
        if *follow_cursor && cursor_line < *top {
            *top = cursor_line;
        }
        if *follow_cursor && cursor_line >= *top + height {
            *top = cursor_line + 1 - height;
        }
        if let Some(cursor_cell) = cursor_cell {
            if *follow_cursor && cursor_cell < *left {
                *left = cursor_cell;
            }
            if *follow_cursor && cursor_cell >= *left + width {
                *left = cursor_cell + 1 - width;
            }
        }
    }
    let highlight = app.config.syntax && language != Language::Plain;
    app.syntax_pending = highlight && !syntax.prepare(document, language, *top + height);
    // Smart highlighting of the selected text and the caret's bracket pair,
    // both limited to what is visible (no document-wide scan per frame).
    let smart_target = document.smart_highlight_target();
    let bracket = document.matching_bracket();
    let caret_window = if caret_pending {
        document.caret_window(width, tab_width).ok()
    } else {
        None
    };
    let mut pos = (*top, *top_row);
    // Wrapped rows of one long line share a single lex of that line.
    let mut highlight_cache = None;
    let highlight_ahead = if wrap { usize::MAX } else { 0 };
    let mut caret_at = None;
    let mut lines_shown = 0;
    // Widest visible line, for the horizontal scrollbar.
    let mut content_cells = 0;
    for offset in 0..body.height {
        let (line_idx, row) = pos;
        let _line_span = crate::trace::span("line_layout_paint");
        if line_idx >= line_count {
            break;
        }
        if row == 0 || offset == 0 {
            lines_shown += 1;
        }
        let anchored = caret_window.as_ref().filter(|_| line_idx == cursor_line);
        let (window, row_left, last_row, clickable) = if wrap {
            if row == 0 && wrap_cache.pending(document, line_idx, width, tab_width) {
                // A visible multi-MiB line: index it on the layout worker so
                // its rows appear; its start shows meanwhile.
                app.layout.request(document, line_idx, tab_width);
            }
            let rows = wrap_cache.rows(document, line_idx, width, tab_width);
            let last = rows.last(row);
            let cell = rows.cell(row, width);
            match rows.window(document, line_idx, row, width, tab_width) {
                Some(window) => (window, cell, last, true),
                None => (
                    guinea_core::LineWindow {
                        text: "…".into(),
                        char_start: document.buffer().line_to_char(line_idx).unwrap_or(0),
                        cell_start: cell,
                    },
                    cell,
                    last,
                    false,
                ),
            }
        } else if let Some(caret) = anchored {
            (
                guinea_core::LineWindow {
                    text: caret.window.text.clone(),
                    char_start: caret.window.char_start,
                    cell_start: 0,
                },
                0,
                true,
                false,
            )
        } else if document.layout_pending(line_idx, tab_width, 0, left.saturating_add(width)) {
            // Another long unindexed line: keep the frame bounded.
            (
                guinea_core::LineWindow {
                    text: "…".into(),
                    char_start: document.buffer().line_to_char(line_idx).unwrap_or(0),
                    cell_start: *left,
                },
                *left,
                true,
                false,
            )
        } else {
            let Ok(window) = document.line_window(line_idx, *left, width, tab_width) else {
                break;
            };
            content_cells = content_cells.max(line_cells(document, line_idx, tab_width));
            (window, *left, true, true)
        };
        let text = window.text.as_str();
        let start = window.char_start;
        let active_line = line_idx == cursor_line;
        if gutter > 0 {
            // Change history (Notepad++): amber differs from the file on
            // disk, green was changed since opening and is saved. The bar
            // replaces the separator, on every wrapped row of the line.
            let change = if history {
                document.line_change(line_idx)
            } else {
                None
            };
            let bookmarked = document.is_bookmarked(line_idx) && row == 0;
            let marker = match (bookmarked, change) {
                (true, _) => "◆",
                (false, Some(guinea_core::LineChange::Unsaved)) => "▌",
                (false, Some(guinea_core::LineChange::Saved)) => "┃",
                (false, None) => "│",
            };
            let number_style = text_style(if active_line {
                theme.accent
            } else {
                theme.faint
            });
            let marker_style = match change {
                Some(guinea_core::LineChange::Unsaved) => text_style(theme.warm),
                Some(guinea_core::LineChange::Saved) => text_style(theme.accent),
                None => number_style,
            };
            // Wrapped continuation rows leave the number blank.
            let number = if row == 0 {
                format!("{:>digits$} ", line_idx + 1, digits = gutter - 3)
            } else {
                format!("{:>digits$} ", "", digits = gutter - 3)
            };
            paint_row(
                frame,
                Line::from(vec![
                    Span::styled(number, number_style),
                    Span::styled(marker, marker_style),
                    Span::styled(" ", number_style),
                ]),
                Style::default(),
                Rect::new(body.x, body.y + offset, gutter as u16, 1),
            );
        }
        let highlights = if highlight {
            syntax
                .state(document, language, line_idx)
                .and_then(|state| {
                    crate::render::source_highlights(
                        document,
                        line_idx,
                        &window,
                        language,
                        state,
                        highlight_ahead,
                        &mut highlight_cache,
                    )
                })
        } else {
            None
        };
        let mut marks = Vec::new();
        // Further carets and their selections on this row (several carets).
        let extra = document.extra_carets();
        if !extra.is_empty() {
            let end = start + text.chars().count();
            let first = extra.partition_point(|s| s.range().end < start);
            for selection in extra[first..].iter().take_while(|s| s.range().start <= end) {
                if selection.is_empty() {
                    marks.push((
                        selection.head..selection.head + 1,
                        crate::render::Mark::Caret,
                    ));
                } else {
                    marks.push((selection.range(), crate::render::Mark::Selected));
                }
            }
        }
        // Mark All matches inside the visible text of this line only (O(N)).
        if let Some((needle, options)) = mark {
            push_line_marks(
                &mut marks,
                text,
                start,
                needle,
                *options,
                crate::render::Mark::Found,
                None,
            );
        }
        if let Some((needle, whole_word)) = &smart_target {
            let before = marks.len();
            let options = guinea_core::SearchOptions {
                ignore_case: false,
                whole_word: *whole_word,
                regex: false,
            };
            push_line_marks(
                &mut marks,
                text,
                start,
                needle,
                options,
                crate::render::Mark::Occurrence,
                Some(document.selection().range()),
            );
            app.visible_occurrences = app
                .visible_occurrences
                .saturating_add(marks.len().saturating_sub(before));
        }
        if let Some((a, b)) = bracket {
            for at in [a, b] {
                marks.push((at..at + 1, crate::render::Mark::Bracket));
            }
        }
        // The compare tab colours each line by its kind.
        let tint = compare.as_deref().map(|diff| {
            if let Some(range) = diff.mark(line_idx)
                && let Ok(origin) = document.buffer().line_to_char(line_idx)
            {
                marks.push((
                    origin + range.start..origin + range.end,
                    crate::render::Mark::Changed,
                ));
            }
            match diff.kind(line_idx) {
                crate::compare::Kind::Removed => theme.danger,
                crate::compare::Kind::Added => theme.accent,
                crate::compare::Kind::Header => theme.secondary,
                crate::compare::Kind::Info => theme.muted,
                crate::compare::Kind::Context => theme.text,
            }
        });
        let line = styled_line(
            text,
            start,
            document.selection().range(),
            row_left,
            width,
            tab_width,
            LinePaint {
                cell_start: window.cell_start,
                theme,
                highlights: highlights
                    .as_ref()
                    .and_then(|h| h.for_revision(document.revision()))
                    .unwrap_or(&[]),
                marks: &marks,
                tint,
            },
        );
        paint_row(
            frame,
            line,
            Style::default().bg(if active_line {
                theme.raised
            } else {
                theme.panel
            }),
            Rect::new(body.x + gutter as u16, body.y + offset, width as u16, 1),
        );
        if active_line && (!wrap || row == caret_row) {
            caret_at = match (cursor_cell, anchored) {
                (_, Some(caret)) => Some((offset, caret.caret_cell.min(width.saturating_sub(1)))),
                // A wrapped row's caret may sit on whitespace hanging past
                // the row end: keep it on the last column.
                (Some(cell), None) if wrap => Some((offset, (cell - row_left).min(width - 1))),
                (Some(cell), None) => (row_left..row_left + width)
                    .contains(&cell)
                    .then(|| (offset, cell - row_left)),
                (None, None) => None,
            };
        }
        app.hits.rows.push(crate::app::RowHit {
            line: line_idx,
            window,
            left: row_left,
            last: last_row,
            clickable,
        });
        pos = if wrap && !last_row {
            (line_idx, row + 1)
        } else {
            (line_idx + 1, 0)
        };
    }
    app.visible_lines = lines_shown.max(1);
    if focused
        && app.modal.is_none()
        && !paused
        && let Some((offset, column)) = caret_at
    {
        let x = body.x + gutter as u16 + column as u16;
        frame.set_cursor_position((x, body.y + offset));
        app.hits.caret = Some((x, body.y + offset));
    }
    // Vertical scrollbar on the right border: the visible lines among all.
    let visible = lines_shown.max(1);
    if line_count > visible || *top > 0 {
        let track = Rect::new(editor_area.right() - 1, body.y, 1, body.height);
        let (start, length) = thumb(track.height as usize, *top, visible, line_count);
        for y in start..start + length {
            frame.render_widget(
                Paragraph::new("┃").style(text_style(theme.accent)),
                Rect::new(track.x, track.y + y as u16, 1, 1),
            );
        }
        app.hits.vscroll = track;
    }
    // Horizontal scrollbar on the bottom border, without word wrap.
    let content = content_cells.max(*left + width);
    app.content_cells = content;
    if !wrap && (content > width || *left > 0) {
        let track = Rect::new(
            app.hits.editor_text.x,
            editor_area.bottom() - 1,
            width as u16,
            1,
        );
        let (start, length) = thumb(width, *left, width, content);
        frame.render_widget(
            Paragraph::new("━".repeat(length)).style(text_style(theme.accent)),
            Rect::new(track.x + start as u16, track.y, length as u16, 1),
        );
        app.hits.hscroll = track;
    }
    if let Some(review_area) = split_review {
        let tab = &mut app.tabs[app.active];
        let doc_id = tab.document.id;
        let (sync_top, sync_visible, sync_total) = if wrap && line_count == 1 {
            let total_rows = tab
                .wrap_cache
                .rows(&tab.document, 0, width, tab_width)
                .len();
            (tab.top_row, height, total_rows)
        } else {
            (tab.top, visible, line_count)
        };
        review_panel(
            frame,
            app,
            review_area,
            theme,
            Some((doc_id, sync_top, sync_visible, sync_total)),
        );
    }
}

/// The read-only view of a very large file: line numbers, the lines on
/// screen read from disk, the highlighted line and range, the last match.
fn large_pane(frame: &mut Frame<'_>, app: &mut App, editor_area: Rect, body: Rect, theme: Theme) {
    use crate::large_view::{cells_to, visible};
    let tab_width = app.config.tab_width;
    let height = body.height as usize;
    let view = app.tabs[app.active]
        .large
        .as_deref_mut()
        .expect("large view");
    let progress = view.progress();
    // Keep the highlighted line on screen after a resize.
    view.go_to(view.line, height);
    let digits = progress
        .lines
        .max(view.top + height as u64)
        .to_string()
        .len()
        .max(3);
    let gutter = if body.width > 14 { digits + 4 } else { 0 };
    let padding = usize::from(gutter > 0);
    let width = (body.width as usize)
        .saturating_sub(gutter + padding)
        .max(1);
    let (first, last) = view.range();
    let (top, line, left, hit) = (view.top, view.line, view.left, view.hit);
    let rows: Vec<(String, bool)> = view.screen(height).to_vec();
    app.text_width = width;
    app.hits.editor_text = Rect::new(body.x + gutter as u16, body.y, width as u16, body.height);
    app.hits.rows.clear();
    for (offset, (text, cut)) in rows.iter().enumerate() {
        let index = top + offset as u64;
        let y = body.y + offset as u16;
        let current = index == line;
        let selected = index >= first && index <= last && first != last;
        let base = if selected {
            Style::default().bg(theme.line).fg(theme.text)
        } else if current {
            Style::default().bg(theme.raised).fg(theme.text)
        } else {
            text_style(theme.text)
        };
        if gutter > 0 {
            let number_style = text_style(if current { theme.accent } else { theme.faint });
            paint_row(
                frame,
                Line::from(vec![
                    Span::styled(format!(" {:>digits$} ", index + 1), number_style),
                    Span::styled("│ ", number_style),
                ]),
                Style::default(),
                Rect::new(body.x, y, gutter as u16, 1),
            );
        }
        let mut spans = Vec::new();
        match hit.filter(|h| h.line == index) {
            Some(h) => {
                let start = cells_to(text, h.start, tab_width);
                let end = cells_to(text, h.start + h.len, tab_width);
                let right = left + width;
                if start > left {
                    spans.push(Span::styled(
                        visible(text, left, (start - left).min(width), tab_width),
                        base,
                    ));
                }
                let a = start.max(left);
                if end > a && a < right {
                    spans.push(Span::styled(
                        visible(text, a, end.min(right) - a, tab_width),
                        Style::default()
                            .fg(theme.warm)
                            .bg(theme.canvas)
                            .add_modifier(Modifier::REVERSED),
                    ));
                }
                let b = end.max(left);
                if b < right {
                    spans.push(Span::styled(visible(text, b, right - b, tab_width), base));
                }
            }
            None => spans.push(Span::styled(visible(text, left, width, tab_width), base)),
        }
        if *cut {
            spans.push(Span::styled(" …", text_style(theme.warm)));
        }
        let area = Rect::new(body.x + gutter as u16, y, width as u16, 1);
        if current || selected {
            frame.render_widget(Paragraph::new("").style(base), area);
        }
        paint_row(frame, Line::from(spans), base, area);
    }
    app.visible_lines = rows.len().max(1);
    // Where the screen sits in the file, on the right border.
    let total = progress.lines as usize;
    if total > height {
        let track = Rect::new(editor_area.right() - 1, body.y, 1, body.height);
        let (start, length) = thumb(track.height as usize, top as usize, height, total);
        for y in start..start + length {
            frame.render_widget(
                Paragraph::new("┃").style(text_style(theme.accent)),
                Rect::new(track.x, track.y + y as u16, 1, 1),
            );
        }
    }
}

/// Start and length of a scrollbar thumb on a `track`-cell track for a view
/// at `position` showing `visible` of `total` units.
fn thumb(track: usize, position: usize, visible: usize, total: usize) -> (usize, usize) {
    let total = total.max(visible).max(1);
    let length = (track * visible / total).clamp(1, track.max(1));
    let range = track.saturating_sub(length);
    let movable = total.saturating_sub(visible);
    let start = (range * position.min(movable) + movable / 2)
        .checked_div(movable)
        .unwrap_or(0);
    (start.min(range), length)
}

/// Converts visible match byte ranges into absolute scalar ranges in one
/// linear pass over `text` (O(N) instead of rescanning from byte 0 per match).
fn push_line_marks(
    marks: &mut Vec<(std::ops::Range<usize>, crate::render::Mark)>,
    text: &str,
    start_char: usize,
    needle: &str,
    options: guinea_core::SearchOptions,
    kind: crate::render::Mark,
    exclude: Option<std::ops::Range<usize>>,
) {
    let mut byte_cursor = 0;
    let mut char_cursor = start_char;
    for range in guinea_core::search::find_matches(text, needle, options) {
        if range.start >= byte_cursor {
            char_cursor += text[byte_cursor..range.start].chars().count();
        } else {
            char_cursor = start_char + text[..range.start].chars().count();
        }
        let from = char_cursor;
        let len = text[range.clone()].chars().count();
        let to = from + len;
        byte_cursor = range.end;
        char_cursor = to;
        if exclude
            .as_ref()
            .is_some_and(|sel| from < sel.end && to > sel.start)
        {
            continue;
        }
        marks.push((from..to, kind));
    }
}

/// Display width of `line` in cells for the horizontal scrollbar: exact for
/// ordinary lines, the scalar count beyond 1,024 scalars (no long scans).
fn line_cells(document: &guinea_core::Document, line: usize, tab: usize) -> usize {
    let Ok(range) = document.line_bounds(line) else {
        return 0;
    };
    if range.len() > 1024 {
        return range.len();
    }
    let text = document.buffer().slice(range).unwrap_or_default();
    if text.is_ascii() && !text.as_bytes().contains(&b'\t') {
        return text.len();
    }
    let mut cell = 0;
    for g in text.graphemes(true) {
        cell += guinea_core::coordinates::grapheme_cells(g, cell, tab);
    }
    cell
}

fn review_panel(
    frame: &mut Frame<'_>,
    app: &mut App,
    area: Rect,
    theme: Theme,
    split_sync: Option<(u64, usize, usize, usize)>,
) {
    let locale = app.config.language;
    let language = crate::app::document_language(app.document());
    let is_markdown = language == Language::Markdown;
    let as_table = app.tabs[app.active].review.table.as_table;
    let is_markdown = is_markdown && !as_table;
    let is_structured = as_table || crate::review::structured(language);
    let reading = app.reading();
    let linked = app.tabs[app.active].review_source.is_some();
    let title = locale.tr("REVIEW · F8");
    // In Split view the editor owns focus (accent border) while the companion
    // review pane uses a calmer border; in Full Review the review pane owns focus.
    let review_focused = reading && !app.tabs[app.active].review.outline_focus;
    let block = panel(&title, theme, review_focused);
    let body = block.inner(area);
    frame.render_widget(block, area);
    let answer = app.tabs[app.active].ai_answer();
    let look = crate::ai_progress::Look::of(&app.config, theme);
    let activity = app.ai_activity();
    // A short pane has no row to spare for the loading bar: it rides on the
    // border then, in place of the file context.
    let short = body.height < 4 + 6;
    if reading && !(activity.is_some() && short) {
        // Full review has no editor panel: its border carries the file context.
        border_info(frame, app, area, &title, theme);
    }
    if body.width < 4 || body.height < 2 {
        return;
    }
    let can_put_back = app.ai_apply_ready();
    if reading && activity.is_some() && short {
        let start = area.x + 2 + Line::from(format!(" {title} ").as_str()).width() as u16;
        let mut room = area.right().saturating_sub(start + 2) as usize;
        // The switch between view and raw text, with room left for the bar.
        let end = area.right().saturating_sub(2);
        room -= answer_switch(frame, app, end, area.y, room.saturating_sub(8));
        if let Some(status) = &activity {
            status.on_border(frame, (start, area.y), room, look, locale);
        }
    }
    let asked = asked_with(app);
    let failed = app.tabs[app.active]
        .local_ai
        .as_deref()
        .is_some_and(|answer| answer.failed);
    let partial = app.tabs[app.active]
        .local_ai
        .as_deref()
        .and_then(|answer| answer.partial);
    let from_prompt = answer
        && app
            .ai_link_target()
            .is_some_and(|index| app.is_prompt_tab(index));
    let review = &mut app.tabs[app.active].review;
    let show_outline = (is_markdown || (is_structured && !review.outline().is_empty()))
        && review.outline_visible
        && body.width >= OUTLINE_MIN_BODY;
    // The 25-column outline plus a blank column on each side, so neither
    // the content nor the panel's frame touches it.
    let outline_width = if show_outline { 26 } else { 0 };
    // In Split view, content starts immediately on row 0 (`header_rows = 0`) so
    // both Editor and Review panes stay vertically aligned; compact metadata
    // and the clickable Close chip live cleanly on the top border (matching the
    // Editor's top border symmetrically, with Tab controls now up in Row 0).
    let header_rows = if !reading {
        0
    } else if is_markdown {
        4
    } else if is_structured {
        3
    } else {
        2
    };
    // A short pane keeps its rows for the content: the title and key hints
    // go first (the frame and status bar still name the view). At 40×12 a
    // data grid showed its hints and not one row.
    let header_rows = if reading
        && body.height < header_rows + 6
        && (activity.is_some() || (review.ready() && !review.error()))
    {
        0
    } else {
        header_rows
    };
    let content = Rect::new(
        body.x + 1,
        body.y + header_rows,
        body.width.saturating_sub(2 + outline_width),
        body.height.saturating_sub(header_rows),
    );
    app.hits.review = content;
    app.hits.outline_room = Some(body.width >= OUTLINE_MIN_BODY);
    if reading {
        app.page_height = content.height.max(1) as usize;
    }
    let width = content.width.max(1) as usize;
    if review.width != width {
        review.width = width;
        app.redraw = true;
    }
    if let Some((doc_id, ed_top, ed_visible, ed_total)) = split_sync {
        review.sync_to_editor(
            doc_id,
            ed_top,
            ed_visible,
            ed_total,
            content.height.max(1) as usize,
        );
    }
    let grid = review.grid().is_some();
    let vi = locale == Locale::Vi;
    let structured_title = if as_table {
        if vi {
            "XEM BẢNG DỮ LIỆU"
        } else {
            "TABLE DATA VIEWER"
        }
    } else {
        match language {
            Language::Json => {
                if vi {
                    "XEM DỮ LIỆU JSON"
                } else {
                    "JSON DATA VIEWER"
                }
            }
            Language::Yaml => {
                if vi {
                    "XEM DỮ LIỆU YAML"
                } else {
                    "YAML DATA VIEWER"
                }
            }
            Language::Csv => {
                if vi {
                    "XEM BẢNG CSV"
                } else {
                    "CSV DATA VIEWER"
                }
            }
            Language::Tsv => {
                if vi {
                    "XEM BẢNG TSV"
                } else {
                    "TSV DATA VIEWER"
                }
            }
            Language::Xml => {
                if vi {
                    "XEM CẤU TRÚC XML"
                } else {
                    "XML DATA VIEWER"
                }
            }
            Language::Toml => {
                if vi {
                    "XEM DỮ LIỆU TOML"
                } else {
                    "TOML DATA VIEWER"
                }
            }
            Language::Sql => {
                if vi {
                    "XEM SQL"
                } else {
                    "SQL REVIEW"
                }
            }
            Language::Other("Log") => {
                if vi {
                    "XEM LOG"
                } else {
                    "LOG VIEWER"
                }
            }
            _ => {
                if vi {
                    "XEM DỮ LIỆU"
                } else {
                    "DATA VIEWER"
                }
            }
        }
    };
    if !reading {
        // Draw Split review context and clickable Close chip symmetrically on
        // the top border (`area.y`), keeping `body.y` aligned with Editor line 1.
        let start = area.x + 2 + Line::from(format!(" {title} ").as_str()).width() as u16;
        let end = area.right().saturating_sub(2);
        let available = end.saturating_sub(start) as usize;
        let close_key = crate::commands::short_key("source");
        let close_full = if vi {
            format!(" × Đóng {close_key} ")
        } else {
            format!(" × Close {close_key} ")
        };
        let close_short = if vi {
            " × Đóng ".to_string()
        } else {
            " × Close ".to_string()
        };
        let close_chip = [close_full, close_short, " × ".to_string()]
            .into_iter()
            .find(|candidate| Line::from(candidate.as_str()).width() + 2 <= available);
        let close_w = close_chip
            .as_ref()
            .map_or(0, |s| Line::from(s.as_str()).width());
        if let Some(label) = close_chip {
            let rect = Rect::new(end - close_w as u16, area.y, close_w as u16, 1);
            frame.render_widget(
                Paragraph::new(label).style(
                    Style::default()
                        .bg(theme.raised)
                        .fg(theme.warm)
                        .add_modifier(Modifier::BOLD),
                ),
                rect,
            );
            app.hits.actions.push((rect, "source"));
        }
        let info_room = available.saturating_sub(close_w + usize::from(close_w > 0) + 1);
        if let Some(status) = &activity {
            status.on_border(frame, (start, area.y), info_room, look, locale);
        }
        let (badge, badge_style) = if activity.is_some() {
            (String::new(), Style::default())
        } else if !review.ready() {
            (
                locale.tr("Rendering review…").into_owned(),
                Style::default().bg(theme.panel).fg(theme.muted),
            )
        } else if review.error() {
            (
                locale.tr("Invalid data").into_owned(),
                Style::default()
                    .bg(theme.panel)
                    .fg(theme.danger)
                    .add_modifier(Modifier::BOLD),
            )
        } else if review.lagging() && !review.ordering() {
            (
                locale.tr("Updating review…").into_owned(),
                Style::default().bg(theme.panel).fg(theme.muted),
            )
        } else if is_markdown {
            (
                if vi {
                    "ĐỌC MARKDOWN"
                } else {
                    "MARKDOWN READER"
                }
                .to_string(),
                Style::default().bg(theme.panel).fg(theme.muted),
            )
        } else if is_structured {
            (
                structured_title.to_string(),
                Style::default().bg(theme.panel).fg(theme.muted),
            )
        } else {
            (
                String::new(),
                Style::default().bg(theme.panel).fg(theme.muted),
            )
        };
        if !badge.is_empty() && info_room >= 5 {
            let shown = format!(" {} ", clipped(&badge, info_room.saturating_sub(2)));
            let w = Line::from(shown.as_str()).width() as u16;
            frame.render_widget(
                Paragraph::new(shown).style(badge_style),
                Rect::new(start, area.y, w, 1),
            );
        }
    } else if header_rows > 0 {
        let hint = if !review.ready() {
            "Rendering review… source remains editable in split view"
        } else if review.error() {
            "Invalid data · fix the source to refresh review"
        } else if review.lagging() && !review.ordering() {
            "Updating review…"
        } else if grid && content.width < 70 {
            "Arrows Cell · s Sort · / Filter · Enter Row · Esc Source"
        } else if grid {
            "Arrows Cell · s Sort · / Filter · Enter Row · c Copy · h Header · v View · Esc Source"
        } else if is_structured {
            "↑↓ Scroll · v Switch view · Alt+M Structure · F8 View · Esc Source"
        } else {
            "↑↓ Scroll · F8 View · Esc Source"
        };
        if let Some(status) = &activity {
            // The same rows the finished answer's header takes, so the text
            // under it stays where it is.
            status.header(frame, body, look, locale);
        } else if is_markdown {
            let text_width = body.width.saturating_sub(2);
            let stats = review.stats();
            let reader_title = if vi {
                "ĐỌC MARKDOWN"
            } else {
                "MARKDOWN READER"
            };
            let live = review_live_label(linked, vi);
            let mut reader = vec![Span::styled(reader_title, bold(theme.accent))];
            // The live badge goes only when it fits whole.
            if Line::from(reader_title).width() + Line::from(live).width() <= text_width as usize {
                reader.push(Span::styled(live, text_style(theme.muted)));
            }
            if answer {
                // An answer names what it was asked with, as its loading
                // header did; whole parts only.
                reader = vec![Span::styled(
                    match (failed, partial, vi) {
                        (true, _, true) => "CHƯA CÓ TRẢ LỜI".into(),
                        (true, _, false) => "NO ANSWER".into(),
                        (_, Some(partial), _) => partial.title(vi),
                        (.., true) => "TRẢ LỜI AI".into(),
                        (.., false) => "AI ANSWER".into(),
                    },
                    bold(if failed || partial.is_some() {
                        theme.danger
                    } else {
                        theme.accent
                    }),
                )];
                for (index, part) in asked.into_iter().enumerate() {
                    let gap = if index == 0 { "  " } else { " · " };
                    let color = if index == 0 {
                        theme.secondary
                    } else {
                        theme.muted
                    };
                    let part = Span::styled(format!("{gap}{part}"), text_style(color));
                    let used: usize = reader.iter().map(Span::width).sum();
                    if used + part.width() <= text_width as usize {
                        reader.push(part);
                    }
                }
            }
            frame.render_widget(
                Paragraph::new(Line::from(reader)),
                Rect::new(body.x + 1, body.y, text_width, 1),
            );
            if let Some(stats) = stats {
                let media_part = if stats.images > 0 || stats.diagrams > 0 {
                    let (images, diagrams) = if vi {
                        ("Ảnh", "Sơ đồ")
                    } else {
                        ("Images", "Diagrams")
                    };
                    format!(
                        " · {} {} · {} {}",
                        images, stats.images, diagrams, stats.diagrams
                    )
                } else {
                    String::new()
                };
                let text = if vi {
                    format!(
                        "{} từ · ~{} phút · {} mục · Code {} · Bảng {} · Việc {}/{}{}",
                        stats.words,
                        stats.words.div_ceil(200).max(1),
                        stats.headings,
                        stats.code_blocks,
                        stats.tables,
                        stats.completed_tasks,
                        stats.tasks,
                        media_part
                    )
                } else {
                    format!(
                        "{} words · ~{} min · {} sections · Code {} · Tables {} · Tasks {}/{}{}",
                        stats.words,
                        stats.words.div_ceil(200).max(1),
                        stats.headings,
                        stats.code_blocks,
                        stats.tables,
                        stats.completed_tasks,
                        stats.tasks,
                        media_part
                    )
                };
                frame.render_widget(
                    Paragraph::new(clipped(&text, text_width as usize))
                        .style(text_style(theme.secondary)),
                    Rect::new(body.x + 1, body.y + 1, text_width, 1),
                );
            }
            let total = review.lines().len().max(1);
            let percent = (review.top + content.height as usize).min(total) * 100 / total;
            let mut navigation = match (answer, vi) {
                (true, true) => {
                    format!("{percent}% · F8 Xem thô · Alt+M Mục lục · Tab Chuyển vùng")
                }
                (true, false) => {
                    format!("{percent}% · F8 Raw text · Alt+M Contents · Tab Focus outline")
                }
                (false, true) => {
                    format!("{percent}% · Alt+M Mục lục · Tab Chuyển vùng · Shift+F8 Đóng")
                }
                (false, false) => {
                    format!("{percent}% · Alt+M Contents · Tab Focus outline · Shift+F8 Close")
                }
            };
            // A quick action's answer can go back in place of what it read:
            // that key first (short form on a narrow pane), then the copy
            // key, each only when it fits whole, so the keys that were there
            // before keep their place.
            let fits = |navigation: &str, extra: &str| {
                Line::from(navigation).width() + Line::from(extra).width() <= text_width as usize
            };
            if can_put_back {
                let (long, short) = if vi {
                    (" · Alt+Shift+A Thay vào bản gốc", " · Alt+Shift+A Thay")
                } else {
                    (" · Alt+Shift+A Put back", " · Alt+Shift+A Put back")
                };
                if fits(&navigation, long) {
                    navigation.push_str(long);
                } else if fits(&navigation, short) {
                    navigation.push_str(short);
                }
            }
            let copy = if vi {
                " · Ctrl+C Chép tất cả"
            } else {
                " · Ctrl+C Copy all"
            };
            if fits(&navigation, copy) {
                navigation.push_str(copy);
            }
            let other = if vi {
                " · Alt+Shift+X Đổi ngữ cảnh"
            } else {
                " · Alt+Shift+X Other context"
            };
            if from_prompt && fits(&navigation, other) {
                navigation.push_str(other);
            }
            frame.render_widget(
                Paragraph::new(if !review.ready() || review.lagging() || review.error() {
                    locale.tr(hint).into_owned()
                } else {
                    navigation
                })
                .style(text_style(theme.muted)),
                Rect::new(body.x + 1, body.y + 2, text_width, 1),
            );
        } else if is_structured {
            let pill = |label: &str, active: bool| -> Span<'static> {
                if active {
                    Span::styled(
                        format!(" {label} "),
                        Style::default()
                            .fg(theme.canvas)
                            .bg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    Span::styled(
                        format!(" {label} "),
                        Style::default().fg(theme.muted).bg(theme.raised),
                    )
                }
            };
            let mut header_spans = vec![
                Span::styled(structured_title, bold(theme.accent)),
                Span::raw("  "),
            ];
            if as_table || matches!(language, Language::Csv | Language::Tsv) {
                header_spans.push(pill(
                    if vi { "Bảng" } else { "Table" },
                    review.data_view != crate::review::DataView::Tree,
                ));
                header_spans.push(Span::raw(" "));
                header_spans.push(pill(
                    if vi { "Thẻ" } else { "Cards" },
                    review.data_view == crate::review::DataView::Tree,
                ));
            } else {
                match language {
                    Language::Json | Language::Yaml => {
                        header_spans.push(pill(
                            if vi { "Định dạng" } else { "Formatted" },
                            review.data_view == crate::review::DataView::Primary,
                        ));
                        header_spans.push(Span::raw(" "));
                        header_spans.push(pill(
                            if vi { "Cây" } else { "Tree" },
                            review.data_view == crate::review::DataView::Tree,
                        ));
                        header_spans.push(Span::raw(" "));
                        header_spans.push(pill(
                            if vi { "Bảng" } else { "Table" },
                            review.data_view == crate::review::DataView::Table,
                        ));
                    }
                    Language::Xml => {
                        header_spans.push(pill(
                            if vi { "Cấu trúc" } else { "Structure" },
                            review.data_view == crate::review::DataView::Primary,
                        ));
                        header_spans.push(Span::raw(" "));
                        header_spans.push(pill(
                            if vi { "Cây" } else { "Tree" },
                            review.data_view == crate::review::DataView::Tree,
                        ));
                        header_spans.push(Span::raw(" "));
                        header_spans.push(pill(
                            if vi { "Bảng" } else { "Table" },
                            review.data_view == crate::review::DataView::Table,
                        ));
                    }
                    Language::Sql => {
                        header_spans.push(pill(
                            if vi { "Tổng quan" } else { "Overview" },
                            review.data_view != crate::review::DataView::Table,
                        ));
                        header_spans.push(Span::raw(" "));
                        header_spans.push(pill(
                            if vi { "Dữ liệu" } else { "Rows" },
                            review.data_view == crate::review::DataView::Table,
                        ));
                    }
                    Language::Toml => {
                        header_spans.push(pill(
                            if vi { "Định dạng" } else { "Formatted" },
                            review.data_view != crate::review::DataView::Table,
                        ));
                        header_spans.push(Span::raw(" "));
                        header_spans.push(pill(
                            if vi { "Bảng" } else { "Table" },
                            review.data_view == crate::review::DataView::Table,
                        ));
                    }
                    _ => {}
                }
            }
            let live = review_live_label(linked, vi);
            let room = body.width.saturating_sub(2) as usize;
            // Whole parts only: the live badge, then the view pills from
            // the right, drop when the row is narrow (no cut words).
            if Line::from(header_spans.clone()).width() + Line::from(live).width() <= room {
                header_spans.push(Span::styled(live, text_style(theme.muted)));
            }
            while Line::from(header_spans.clone()).width() > room && header_spans.len() > 1 {
                header_spans.pop();
                if header_spans
                    .last()
                    .is_some_and(|s| s.content.trim().is_empty())
                {
                    header_spans.pop();
                }
            }
            frame.render_widget(
                Paragraph::new(Line::from(header_spans)),
                Rect::new(body.x + 1, body.y, body.width.saturating_sub(2), 1),
            );
            let nav = if !review.ready()
                || review.lagging()
                || (review.ordering() && review.busy())
                || review.error()
                || grid
            {
                locale.tr(hint).into_owned()
            } else {
                let total = review.lines().len().max(1);
                let percent = (review.top + content.height as usize).min(total) * 100 / total;
                let views = review.data_view.cycle(language, as_table) != review.data_view;
                match (vi, views) {
                    (true, true) => format!(
                        "{percent}% · v Đổi kiểu xem · Alt+M Cấu trúc · Tab Chuyển vùng · Shift+F8 Đóng"
                    ),
                    (false, true) => format!(
                        "{percent}% · v Switch view · Alt+M Structure · Tab Outline · Shift+F8 Close"
                    ),
                    (true, false) => format!(
                        "{percent}% · ] [ Mục kế/trước · Alt+M Cấu trúc · Tab Chuyển vùng · Shift+F8 Đóng"
                    ),
                    (false, false) => format!(
                        "{percent}% · ] [ Next/previous · Alt+M Structure · Tab Outline · Shift+F8 Close"
                    ),
                }
            };
            frame.render_widget(
                Paragraph::new(clipped(&nav, body.width.saturating_sub(2) as usize)).style(
                    text_style(if review.error() {
                        theme.danger
                    } else {
                        theme.muted
                    }),
                ),
                Rect::new(body.x + 1, body.y + 1, body.width.saturating_sub(2), 1),
            );
        } else {
            frame.render_widget(
                Paragraph::new(clipped(
                    &locale.tr(hint),
                    body.width.saturating_sub(2) as usize,
                ))
                .style(text_style(if review.error() {
                    theme.danger
                } else {
                    theme.muted
                })),
                Rect::new(body.x + 1, body.y, body.width.saturating_sub(2), 1),
            );
        }
    }
    let height = content.height as usize;
    if grid {
        app.hits.grid = crate::review::grid_view::draw(frame, content, review, theme, locale);
    } else {
        review.place(height);
    }
    if let Some(status) = &activity
        && review.lines().is_empty()
    {
        // No text yet: what was sent and what the wait is for, where the
        // answer will be.
        status.card(frame, content, look, locale);
    }
    for (offset, line) in review
        .lines()
        .iter()
        .skip(review.top)
        .take(height)
        .enumerate()
    {
        frame.render_widget(
            Paragraph::new(line.clone()),
            Rect::new(content.x, content.y + offset as u16, content.width, 1),
        );
    }
    // A streaming answer's contents panel appears with its first heading.
    if show_outline && !(activity.is_some() && review.outline().is_empty()) {
        let rect = Rect::new(body.right() - 26, content.y, 25, content.height);
        let outline_title = if is_markdown {
            if locale == Locale::Vi {
                "MỤC LỤC"
            } else {
                "CONTENTS"
            }
        } else if review.grid().is_some() {
            if locale == Locale::Vi {
                "CÁC CỘT"
            } else {
                "COLUMNS"
            }
        } else if locale == Locale::Vi {
            "CẤU TRÚC"
        } else {
            "STRUCTURE"
        };
        let block = panel(outline_title, theme, review.outline_focus);
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        app.hits.outline = inner;
        review.outline_selected = review
            .outline_selected
            .min(review.outline().len().saturating_sub(1));
        let top = review
            .outline_selected
            .saturating_sub(inner.height as usize / 2)
            .min(review.outline().len().saturating_sub(inner.height as usize));
        for (offset, entry) in review
            .outline()
            .iter()
            .skip(top)
            .take(inner.height as usize)
            .enumerate()
        {
            let selected = top + offset == review.outline_selected;
            let label = format!(
                "{}{}{}",
                if selected { "▌" } else { " " },
                " ".repeat(entry.level.saturating_sub(1).min(5)),
                entry.title
            );
            frame.render_widget(
                Paragraph::new(clipped(&label, inner.width as usize)).style(
                    Style::default()
                        .fg(if selected { theme.accent } else { theme.muted })
                        .bg(if selected { theme.raised } else { theme.panel }),
                ),
                Rect::new(inner.x, inner.y + offset as u16, inner.width, 1),
            );
        }
    }
}

fn footer_shortcuts(app: &App, available: usize, theme: Theme) -> Line<'static> {
    let parts = crate::commands::hint_parts(
        &[("help", "Help"), ("commands", "Commands")],
        app.config.language,
    );
    let render = |labels: bool| {
        let mut spans = Vec::new();
        for (index, (key, label)) in parts.iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::styled(key.clone(), bold(theme.secondary)));
            if labels {
                spans.push(Span::styled(format!(" {label}"), text_style(theme.muted)));
            }
        }
        Line::from(spans)
    };
    let full = render(true);
    if full.width() <= available {
        return full;
    }
    render(false)
}

fn status(frame: &mut Frame<'_>, app: &mut App, areas: &[Rect], theme: Theme) {
    let locale = app.config.language;
    let message = if app.layout.busy() && app.caret_layout_pending() {
        "Indexing long line… keep typing or moving"
    } else {
        app.message.as_str()
    };
    // A failure (a file that could not be read or written, …) stands out:
    // a red mark and a red, bold message, so it is not missed.
    let failure = app.message_is_error()
        || message.contains("Cannot")
        || message.contains("denied")
        || message.contains("unsupported")
        || message.contains("No space")
        || message.contains("destination already exists");
    let error = failure || app.recovery.failed || message.contains("outside");
    let lead = if failure && !app.busy() {
        Span::styled(
            " ! ",
            Style::default()
                .fg(theme.canvas)
                .bg(theme.danger)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            if app.busy() {
                " ◌ "
            } else if message.is_empty() && !app.recovery.failed {
                // No message: no lone bullet.
                "   "
            } else {
                " ● "
            },
            text_style(if error { theme.danger } else { theme.accent }),
        )
    };
    let warning = Span::styled(
        if app.recovery.failed {
            format!("{} · ", locale.tr("Recovery warning"))
        } else {
            String::new()
        },
        text_style(theme.danger),
    );
    let body = safe(&locale.message(message));
    let full_width = lead.width() + warning.width() + Line::from(body.as_str()).width();
    let mut message_area = areas[0];
    if !app.focus_mode {
        let available = (message_area.width as usize).saturating_sub(full_width + 3);
        let shortcuts = footer_shortcuts(app, available, theme);
        let width = shortcuts.width() as u16;
        if (!error || width as usize <= available) && width + 3 <= message_area.width {
            frame.render_widget(
                Paragraph::new(shortcuts),
                Rect::new(message_area.right() - width - 1, message_area.y, width, 1),
            );
            // Two blank cells between the message and the shortcuts.
            message_area.width -= width + 3;
        }
    }
    // A message too long for its room ends in "…" instead of running into
    // the shortcuts.
    let room = (message_area.width as usize).saturating_sub(lead.width() + warning.width());
    let message = Line::from(vec![
        lead,
        warning,
        Span::styled(
            format!(
                "{}{}",
                if failure { " " } else { "" },
                clipped(&body, room.saturating_sub(usize::from(failure)))
            ),
            if failure {
                bold(theme.danger)
            } else {
                text_style(theme.muted)
            },
        ),
    ]);
    frame.render_widget(Paragraph::new(message), message_area);
    if app.tabs[app.active].large.is_some() {
        large_status(frame, app, areas[1], theme);
        return;
    }
    let caret_pending = app.caret_layout_pending();
    let document = app.document();
    let (line, column) = if caret_pending {
        (document.cursor_line(), None)
    } else {
        let (line, column) = document.position();
        (line, Some(column + 1))
    };
    let column = column.map_or_else(|| "…".to_string(), |c| c.to_string());
    let mode = if app.tabs[app.active].ai_action.is_some() {
        " AI · READ ONLY "
    } else if app.tabs[app.active].review_source.is_some() {
        " REVIEW "
    } else if document.readonly {
        " READ ONLY "
    } else if app.reading() {
        " REVIEW "
    } else {
        " EDIT "
    };
    let language = crate::app::document_language(document);
    let kind = crate::app::kind_label(
        document
            .path
            .as_deref()
            .or(document.recovery_source.as_deref()),
        language,
    );
    let badge = Span::styled(
        locale.tr(mode).into_owned(),
        Style::default()
            .bg(if document.readonly {
                theme.warm
            } else {
                theme.accent
            })
            .fg(theme.canvas)
            .add_modifier(Modifier::BOLD),
    );
    let line = Line::from(vec![
        badge,
        Span::styled(
            if locale == Locale::Vi {
                format!("  Dòng {}, Cột {column} ", line + 1)
            } else {
                format!("  Ln {}, Col {column} ", line + 1)
            },
            text_style(theme.text),
        ),
        Span::styled("│", text_style(theme.line)),
        Span::styled(
            locale
                .tr(if document.is_dirty() {
                    "  ● MODIFIED"
                } else if app.tabs[app.active].compare.is_some() {
                    // A comparison is generated text, not a new file.
                    "  Comparison"
                } else if document.path.is_none() {
                    "  New buffer"
                } else {
                    "  ● Saved"
                })
                .into_owned(),
            text_style(if document.is_dirty() {
                theme.warm
            } else {
                theme.accent
            }),
        ),
    ]);
    // Too narrow for the save state: drop it whole (and its separator)
    // rather than cutting it mid-word at the edge.
    let mut line = line;
    if line.width() > areas[1].width as usize && line.spans.len() > 2 {
        line.spans.truncate(2);
    }
    let full_format = format!(
        " {} · {}{} · {}{} ",
        kind,
        document.encoding.label(),
        if document.bom && document.encoding == guinea_core::TextEncoding::Utf8 {
            "+BOM"
        } else {
            ""
        },
        document.line_ending().label(),
        if app.config.wrap {
            format!(" · {}", locale.tr("Wrap"))
        } else {
            String::new()
        }
    );
    let left_width = line.width();
    let available = (areas[1].width as usize).saturating_sub(left_width + 1);
    let short_format = format!(" {kind} ");
    // The format names drop whole when even the short one would run into
    // the caret position and save state.
    let format = if available >= Line::from(full_format.as_str()).width() {
        full_format
    } else if available >= Line::from(short_format.as_str()).width() {
        short_format
    } else {
        String::new()
    };
    let mut right = Line::from(vec![Span::styled(format, text_style(theme.secondary))]);
    if areas[1].width >= 100 {
        let selected = document.selection().range().len();
        let progress = document.cursor().saturating_mul(100) / document.buffer().len_chars().max(1);
        let detail = if selected > 0 {
            let label = if locale == Locale::Vi {
                "CHỌN"
            } else {
                "SEL"
            };
            if app.visible_occurrences > 0 {
                format!(
                    "{label} {selected} · {}× · {progress}% │",
                    app.visible_occurrences + 1
                )
            } else {
                format!("{label} {selected} · {progress}% │")
            }
        } else {
            format!("{progress}% │")
        };
        if left_width + right.width() + Line::from(detail.as_str()).width() + 2
            <= areas[1].width as usize
        {
            right.spans.insert(
                0,
                Span::styled(
                    detail,
                    text_style(if selected > 0 {
                        theme.warm
                    } else {
                        theme.faint
                    }),
                ),
            );
        }
    }
    let right_width = (right.width() as u16).min(areas[1].width / 2);
    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(theme.raised)),
        Rect::new(areas[1].x, areas[1].y, areas[1].width - right_width, 1),
    );
    let right_area = Rect::new(areas[1].right() - right_width, areas[1].y, right_width, 1);
    frame.render_widget(
        Paragraph::new(right)
            .alignment(Alignment::Right)
            .style(Style::default().bg(theme.raised)),
        right_area,
    );
    // A click on the language · encoding · line endings opens Encoding.
    app.hits.actions.push((right_area, "encoding"));
}

/// The status line of a large view: line of lines, indexing and search
/// progress, the file size.
fn large_status(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let locale = app.config.language;
    let vi = locale == Locale::Vi;
    let view = app.tabs[app.active].large.as_deref().expect("large view");
    let progress = view.progress();
    let group = |n: u64| crate::app::group_digits(n as usize, vi);
    let (first, last) = view.range();
    let mut position = if vi {
        format!(
            "  Dòng {} / {}",
            group(view.line + 1),
            group(progress.lines)
        )
    } else {
        format!("  Ln {} of {}", group(view.line + 1), group(progress.lines))
    };
    if !progress.done {
        let percent = progress.scanned.saturating_mul(100) / progress.size.max(1);
        position.push_str(&if vi {
            format!("+ · đang lập chỉ mục {percent}%")
        } else {
            format!("+ · indexing {percent}%")
        });
    }
    if last > first {
        position.push_str(&if vi {
            format!(" · chọn {} dòng", group(last - first + 1))
        } else {
            format!(" · {} lines selected", group(last - first + 1))
        });
    }
    position.push(' ');
    let badge = Span::styled(
        if vi {
            " CHỈ ĐỌC · FILE LỚN "
        } else {
            " READ ONLY · LARGE FILE "
        },
        Style::default()
            .bg(theme.warm)
            .fg(theme.canvas)
            .add_modifier(Modifier::BOLD),
    );
    let mut left = vec![badge, Span::styled(position, text_style(theme.text))];
    if let Some(percent) = view.search_percent() {
        left.push(Span::styled("│", text_style(theme.line)));
        left.push(Span::styled(
            if vi {
                format!("  Đang tìm {percent}% · Esc dừng ")
            } else {
                format!("  Searching {percent}% · Esc stops ")
            },
            text_style(theme.warm),
        ));
    }
    if let Some(error) = view.error() {
        left.push(Span::styled(
            format!("  {error} "),
            text_style(theme.danger),
        ));
    }
    let size = format!(
        " {} · {} ",
        crate::file_info::bytes(progress.size as usize),
        if vi {
            "chỉ đọc phần đang xem"
        } else {
            "reads only what is shown"
        }
    );
    let line = Line::from(left);
    let right_width = if line.width() + size.len() + 2 <= area.width as usize {
        Line::from(size.as_str()).width() as u16
    } else {
        0
    };
    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(theme.raised)),
        Rect::new(area.x, area.y, area.width - right_width, 1),
    );
    if right_width > 0 {
        frame.render_widget(
            Paragraph::new(Span::styled(size, text_style(theme.secondary)))
                .alignment(Alignment::Right)
                .style(Style::default().bg(theme.raised)),
            Rect::new(area.right() - right_width, area.y, right_width, 1),
        );
    }
}

/// Rows of `area` from the top, each `heights[i]` tall, except the row at
/// `grow`, which takes the height left over. This is what `Layout::vertical`
/// gives for `Length` rows around one `Min` row while they fit, without
/// running the layout solver on every frame.
fn stack<const N: usize>(area: Rect, heights: [u16; N], grow: usize) -> [Rect; N] {
    let fixed: u16 = heights
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != grow)
        .map(|(_, height)| *height)
        .sum();
    debug_assert!(fixed < area.height, "fixed rows must leave room");
    let mut y = area.y;
    let mut index = 0;
    heights.map(|height| {
        let height = if index == grow {
            area.height - fixed
        } else {
            height
        };
        index += 1;
        let row = Rect::new(area.x, y, area.width, height);
        y += height;
        row
    })
}

/// Left and right halves of `area`, as `Layout::horizontal` gives for two
/// `Percentage(50)` columns.
#[cfg_attr(not(test), allow(dead_code))]
fn halves(area: Rect) -> [Rect; 2] {
    let left = area.width.div_ceil(2);
    [
        Rect::new(area.x, area.y, left, area.height),
        Rect::new(area.x + left, area.y, area.width - left, area.height),
    ]
}

/// Side-by-side Split panes separated by a 1-cell canvas gap when wide enough
/// (`kapybara-git` join_columns style), keeping both rounded frames distinct.
fn split_panes(area: Rect) -> [Rect; 2] {
    if area.width > crate::app::SPLIT_MIN_WIDTH {
        let left = (area.width - 1).div_ceil(2);
        [
            Rect::new(area.x, area.y, left, area.height),
            Rect::new(
                area.x + left + 1,
                area.y,
                area.width - left - 1,
                area.height,
            ),
        ]
    } else {
        halves(area)
    }
}

pub fn draw(frame: &mut Frame<'_>, app: &mut App) {
    app.normalize_split();
    let area = frame.area();
    let locale = app.config.language;
    let theme = app.theme();
    app.hits = HitRegions::default();
    frame.render_widget(Block::default().style(theme.base()), area);
    if area.width < 30 || area.height < 9 {
        frame.render_widget(
            Paragraph::new(
                locale
                    .tr("GUINEA NOTE\nResize to at least 30 × 9\nCtrl+Q to quit")
                    .into_owned(),
            )
            .style(text_style(theme.accent)),
            area,
        );
        return;
    }
    let compact = area.height < 14;
    let header_height = if app.focus_mode {
        0
    } else if compact || (area.height < 16 && !app.welcome()) {
        1
    } else if area.height < 20 {
        2
    } else {
        // Main menu, a blank spacer row, then tab management.
        3
    };
    let areas = stack(
        area,
        [header_height, u16::from(header_height > 0), 0, 1, 1],
        2,
    );
    if header_height > 0 {
        header(frame, app, areas[0], theme);
    }
    frame.render_widget(
        Paragraph::new("─".repeat(area.width as usize)).style(text_style(theme.line)),
        areas[1],
    );
    let workspace = Rect::new(
        areas[2].x + 1,
        areas[2].y,
        areas[2].width.saturating_sub(2),
        areas[2].height,
    );
    editor(frame, app, workspace, theme, header_height > 1);
    status(frame, app, &areas[3..], theme);
    if let Some(caret) = app.hits.caret {
        // Beside the text, never over the line numbers or the side frame;
        // short editors still lend it the rows above and below.
        let text = app.hits.editor_text;
        let bounds = if text.width >= 12 && text.contains(caret.into()) {
            // One column in, so the blank margin left of the list is
            // still text area, not the line-number separator.
            Rect::new(text.x + 1, area.y, text.width - 1, area.height)
        } else {
            area
        };
        completion_popup(frame, app.completion.as_ref(), locale, caret, bounds, theme);
    }
    crate::dialogs::draw(frame, app, area, theme);
}

/// The badge after a review's title: a linked review tab follows its source
/// live and is read-only; a split view sits beside its source.
fn review_live_label(linked: bool, vi: bool) -> &'static str {
    match (linked, vi) {
        (true, true) => "  TRỰC TIẾP · CHỈ ĐỌC",
        (true, false) => "  LIVE · READ ONLY",
        (false, true) => "  SONG SONG",
        (false, false) => "  SPLIT",
    }
}

/// The row above an AI prompt tab: what the prompt holds and the buttons
/// that copy it and fill in its variables.
fn prompt_bar(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme) {
    let Some(stats) = app.prompt_stats() else {
        return;
    };
    let vi = app.config.language == Locale::Vi;
    let running = app.ai_job.is_some();
    let (context, known) = match app.named_context(app.active) {
        Ok(context) => (context.name(app.config.language).to_string(), true),
        // Named on the `context:` line, but there is none by that name.
        Err(name) => (format!("{}?", clipped(&name, 16)), false),
    };
    let context_label = if vi {
        format!("Ngữ cảnh: {context}")
    } else {
        format!("Context: {context}")
    };
    // From the right: Copy prompt (accent), Run AI (its own colour, so the
    // shortcut stands out), the context (opens the context picker) and
    // Variables. A narrow row drops the shortcuts, then the buttons.
    let buttons: [(&str, &str, &'static str, Style); 4] = [
        (
            if vi { "Chép prompt" } else { "Copy prompt" },
            "Alt+Shift+C",
            "copy-prompt",
            bold(theme.canvas).bg(theme.accent),
        ),
        (
            match (running, vi) {
                (true, true) => "Dừng AI",
                (true, false) => "Stop AI",
                (false, true) => "Chạy AI",
                (false, false) => "Run AI",
            },
            "Alt+Shift+R",
            "ai-run",
            bold(theme.canvas).bg(if running { theme.danger } else { theme.warm }),
        ),
        (
            context_label.as_str(),
            if area.width >= if stats.variables > 0 { 132 } else { 110 } {
                "Alt+Shift+X"
            } else {
                ""
            },
            "ai-run-with",
            bold(if known { theme.secondary } else { theme.danger }).bg(theme.raised),
        ),
        (
            if vi { "Biến" } else { "Variables" },
            "Alt+Shift+V",
            "prompt-variables",
            bold(theme.text).bg(theme.raised),
        ),
    ];
    let mut right = area.right();
    let mut drawn = Vec::new();
    for (label, key, action, style) in buttons.iter() {
        // Nothing to fill in: its room goes to the context's shortcut.
        if *action == "prompt-variables" && stats.variables == 0 {
            continue;
        }
        let text = if area.width >= 100 && !key.is_empty() {
            format!(" {label} {key} ")
        } else {
            format!(" {label} ")
        };
        let width = Line::from(text.as_str()).width() as u16;
        if right < area.x + width + 12 {
            break;
        }
        right -= width;
        let rect = Rect::new(right, area.y, width, 1);
        drawn.push((rect, text, *style, *action));
        right = right.saturating_sub(1);
    }
    let info_area = Rect::new(area.x, area.y, right.saturating_sub(area.x), 1);
    // The details, least useful dropped first when the row is narrow.
    let group = |n| crate::app::group_digits(n, vi);
    let mut parts: Vec<Vec<Span<'static>>> = Vec::new();
    if stats.variables > 0 {
        let mut spans = vec![Span::styled(
            if vi {
                format!("{} biến", stats.variables)
            } else {
                crate::app::plural(stats.variables, "variable")
            },
            text_style(theme.text),
        )];
        if stats.missing > 0 {
            spans.push(Span::styled(
                if vi {
                    format!(" ({} chưa điền)", stats.missing)
                } else {
                    format!(" ({} empty)", stats.missing)
                },
                text_style(theme.warm),
            ));
        }
        parts.push(spans);
    }
    parts.push(vec![Span::styled(
        if vi {
            format!("≈{} token", group(stats.tokens))
        } else {
            format!("≈{} tokens", group(stats.tokens))
        },
        bold(theme.text),
    )]);
    let includes = (stats.includes > 0).then(|| {
        vec![Span::styled(
            // The estimate counts the prompt's own text; included files
            // are read, and counted, when it is copied.
            // ("≈31 token · +1 file chèn": the files add to the estimate.)
            if vi {
                format!("+{} file chèn", stats.includes)
            } else {
                format!("+{} included file(s)", stats.includes)
            },
            text_style(theme.text),
        )]
    });
    let chars = vec![Span::styled(
        if vi {
            format!("{} ký tự", group(stats.chars))
        } else {
            format!("{} chars", group(stats.chars))
        },
        text_style(theme.muted),
    )];
    let line = |parts: &[Vec<Span<'static>>], extra: &[Vec<Span<'static>>]| {
        let mut spans = vec![Span::styled(" AI ", bold(theme.canvas).bg(theme.accent))];
        for part in parts.iter().chain(extra) {
            spans.push(Span::styled(" · ", text_style(theme.muted)));
            spans.extend(part.iter().cloned());
        }
        Line::from(spans)
    };
    let mut extra: Vec<Vec<Span<'static>>> = includes.into_iter().collect();
    extra.push(chars);
    // One more blank cell before the buttons, so the details never run
    // into them; whole details drop instead of being cut mid-word.
    let room = (info_area.width as usize).saturating_sub(1);
    let mut info = line(&parts, &extra);
    while info.width() > room && !extra.is_empty() {
        extra.pop();
        info = line(&parts, &extra);
    }
    while info.width() > room && !parts.is_empty() {
        match parts.first_mut() {
            Some(first) if first.len() > 1 => {
                first.pop();
            }
            _ => {
                parts.pop();
            }
        }
        info = line(&parts, &extra);
    }
    frame.render_widget(
        Paragraph::new(info).style(Style::default().bg(theme.panel)),
        info_area,
    );
    for (rect, text, style, action) in drawn {
        frame.render_widget(Paragraph::new(text).style(style), rect);
        app.hits.actions.push((rect, action));
    }
}

#[cfg(test)]
mod layout_tests {
    use ratatui::layout::{Constraint, Layout, Rect};

    #[test]
    fn stacked_rows_match_the_layout_solver() {
        for height in 9..=80 {
            for header in 0..=3 {
                let area = Rect::new(3, 2, 47, height);
                let separator = u16::from(header > 0);
                let solved = Layout::vertical([
                    Constraint::Length(header),
                    Constraint::Length(separator),
                    Constraint::Min(1),
                    Constraint::Length(1),
                    Constraint::Length(1),
                ])
                .split(area);
                let stacked = super::stack(area, [header, separator, 0, 1, 1], 2);
                assert_eq!(
                    &solved[..],
                    &stacked[..],
                    "height {height}, header {header}"
                );
            }
        }
        for height in 2..=80 {
            let area = Rect::new(1, 4, 30, height);
            let solved = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).split(area);
            assert_eq!(
                &solved[..],
                &super::stack(area, [1, 0], 1)[..],
                "height {height}"
            );
        }
    }

    #[test]
    fn halves_match_the_layout_solver() {
        for width in 0..=400 {
            let area = Rect::new(1, 3, width, 20);
            let solved =
                Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                    .split(area);
            assert_eq!(&solved[..], &super::halves(area)[..], "width {width}");
        }
    }
}
