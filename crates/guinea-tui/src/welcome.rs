//! The welcome tab of an empty start: the Guinea Note mascot (a pixel guinea
//! pig beside a terminal, drawn with half blocks), the ways to begin and the
//! features worth knowing. Narrow or short screens drop the highlights, then
//! the mascot; NO_COLOR shows the name in letters instead of the picture.
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{app::App, i18n::Locale, theme::Theme};

/// The mascot, two pixels per terminal row (`▀` with foreground = top pixel
/// and background = bottom pixel), so its pixels are square. `.` is see-
/// through; the letters name [`pixel`] colours.
const ART: [&str; 17] = [
    "........oo..oo........L...",
    ".......oBPooBPo......LLL..",
    "......oBBBBBBBBo......L...",
    ".....oBBBBBBBBBBo.........",
    "....oBBBBBBBBBBBCo......L.",
    "...oBBBBBBBBBKWBCCo.......",
    "...obBBBBBBBBKKCCCCo......",
    "..obBBBBBBBBBBCCCCCPo.....",
    "..obbBBBBCBBBCCCCCCo......",
    "..ocbBBBCCCCCCCCCoo.......",
    ".oCCbBCCCCCCGGGGGGGGGGGGG.",
    ".oCCCCCCCCCCGDDDDDDDDDDDG.",
    ".oCCCCCCCCCCGDDDDDDDDDDDG.",
    ".ocCCCCCCCCcGDDDDDDDDDDDG.",
    "..occCCCCcccGDDDDDDDDDDDG.",
    "...ooPPoooPPGGGGGGGGGGGGG.",
    "..........................",
];
const ART_WIDTH: u16 = 26;
const ART_ROWS: u16 = 9;
/// The prompt drawn as text on the terminal's screen: (row, column, glyph).
const SCREEN_TEXT: [(u16, u16, &str); 2] = [(6, 14, ">"), (6, 15, "_")];

/// How colours reach the terminal: 24-bit, the 256-colour cube, or the 16
/// ANSI names (which the ANSI pass keeps as they are).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    Rgb,
    Cube,
    Ansi,
}

/// The brand palette (icon/brand/README.md).
fn pixel(code: u8, depth: Depth) -> Option<Color> {
    let (rgb, ansi) = match code {
        b'o' | b'K' | b'D' => ((11, 19, 32), Color::Black),
        b'B' => ((201, 122, 69), Color::Yellow),
        b'b' => ((150, 82, 45), Color::Red),
        b'C' => ((255, 247, 230), Color::White),
        b'c' => ((232, 206, 186), Color::Gray),
        b'P' => ((255, 158, 158), Color::LightRed),
        b'W' => ((255, 255, 255), Color::White),
        b'G' => ((34, 197, 94), Color::Green),
        b'L' => ((134, 239, 172), Color::LightGreen),
        _ => return None,
    };
    Some(match depth {
        Depth::Rgb => Color::Rgb(rgb.0, rgb.1, rgb.2),
        Depth::Cube => Color::Indexed(cube(rgb)),
        Depth::Ansi => ansi,
    })
}

/// The nearest entry of the xterm 6×6×6 colour cube.
fn cube((r, g, b): (u8, u8, u8)) -> u8 {
    let level = |v: u8| match v {
        0..=47 => 0,
        48..=114 => 1,
        _ => (v - 35) / 40,
    };
    16 + 36 * level(r) + 6 * level(g) + level(b)
}

fn mascot(frame: &mut Frame<'_>, x: u16, y: u16, depth: Depth) {
    let buffer = frame.buffer_mut();
    let area = buffer.area;
    for row in 0..ART_ROWS {
        let top = ART[2 * row as usize].as_bytes();
        let bottom = ART
            .get(2 * row as usize + 1)
            .map_or(&b""[..], |r| r.as_bytes());
        for col in 0..ART_WIDTH {
            let (cx, cy) = (x + col, y + row);
            if cx >= area.right() || cy >= area.bottom() {
                continue;
            }
            let up = top.get(col as usize).and_then(|&c| pixel(c, depth));
            let down = bottom.get(col as usize).and_then(|&c| pixel(c, depth));
            let cell = &mut buffer[(cx, cy)];
            match (up, down) {
                (None, None) => {}
                (Some(up), None) => {
                    cell.set_symbol("▀").set_fg(up);
                }
                (None, Some(down)) => {
                    cell.set_symbol("▄").set_fg(down);
                }
                (Some(up), Some(down)) if up == down => {
                    cell.set_symbol("█").set_fg(up);
                }
                (Some(up), Some(down)) => {
                    cell.set_symbol("▀").set_fg(up).set_bg(down);
                }
            }
        }
    }
    let (Some(green), Some(screen)) = (pixel(b'G', depth), pixel(b'D', depth)) else {
        return;
    };
    for (row, col, glyph) in SCREEN_TEXT {
        let (cx, cy) = (x + col, y + row);
        if cx < area.right() && cy < area.bottom() {
            buffer[(cx, cy)].set_symbol(glyph).set_style(
                Style::default()
                    .fg(green)
                    .bg(screen)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }
}

/// (command, English, Vietnamese): the ways to begin, also clickable.
const START: [(&str, &str, &str); 4] = [
    ("open", "Open a file", "Mở một file"),
    ("new", "New document", "Tài liệu mới"),
    ("new-prompt", "New AI prompt", "Prompt AI mới"),
    ("open-recent", "Recent files", "File gần đây"),
];

/// (key command or "", title EN, title VI, detail EN, detail VI)
const HIGHLIGHTS: [(&str, &str, &str, &str, &str); 6] = [
    (
        "copy-prompt",
        "AI prompts",
        "Prompt AI",
        "fill {{variables}}, include files, copy",
        "điền {{biến}}, chèn file, chép một phím",
    ),
    (
        "preview",
        "Previews",
        "Xem trước",
        "Markdown, JSON, CSV, SQL, logs and data grids",
        "Markdown, JSON, CSV, SQL, log và bảng dữ liệu",
    ),
    (
        "find-in-files",
        "Find in files",
        "Tìm nhiều file",
        "regex, folder filters, a tab of results",
        "regex, lọc thư mục, thẻ kết quả",
    ),
    (
        "split-editor",
        "Tabs and split",
        "Thẻ và chia đôi",
        "tab list (Ctrl+P), two tabs side by side",
        "danh sách thẻ (Ctrl+P), hai thẻ cạnh nhau",
    ),
    (
        "",
        "Big files",
        "File lớn",
        "hundreds of MB, still smooth to scroll and type",
        "hàng trăm MB vẫn cuộn và gõ mượt",
    ),
    (
        "",
        "Safe saves",
        "Lưu an toàn",
        "keeps BOM and CRLF, recovers after a crash",
        "giữ nguyên BOM, CRLF; khôi phục sau sự cố",
    ),
];

/// The first key of a command as the keymap (with your overrides) has it,
/// else `F2 name`.
fn key_label(id: &str) -> String {
    crate::commands::find(id)
        .and_then(|c| crate::keymap::bindings(c).first())
        .map_or_else(|| format!("F2 {id}"), |b| b.label.to_string())
}

fn width(text: &str) -> u16 {
    Line::from(text).width() as u16
}

pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme) {
    let vi = app.config.language == Locale::Vi;
    let depth = if app.config.ansi_colors {
        Depth::Ansi
    } else if app.config.basic_colors {
        Depth::Cube
    } else {
        Depth::Rgb
    };
    let picture = !app.config.no_color;
    let text = Style::default().fg(theme.text);
    let muted = Style::default().fg(theme.muted);
    let accent = Style::default().fg(theme.accent);
    let title = accent.add_modifier(Modifier::BOLD);
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    let tagline = if vi {
        "Soạn thảo nhanh, gọn ngay trong terminal"
    } else {
        "A fast, focused editor for your terminal"
    };
    // The start buttons: label left, key right.
    const BUTTON: u16 = 36;
    let buttons: Vec<(&'static str, String, String)> = START
        .iter()
        .map(|&(id, en, vi_label)| {
            (
                id,
                if vi { vi_label } else { en }.to_string(),
                key_label(id),
            )
        })
        .collect();
    let button = |frame: &mut Frame<'_>,
                  app: &mut App,
                  rect: Rect,
                  (id, label, key): &(&'static str, String, String)| {
        let room = rect.width as usize;
        let key_width = width(key) as usize;
        let label_room = room.saturating_sub(key_width + 4);
        let label = crate::workspace_render::clipped(label, label_room);
        let gap = room.saturating_sub(width(&label) as usize + key_width + 3);
        let line = Line::from(vec![
            Span::styled(" ▸ ", accent),
            Span::styled(label, text),
            Span::raw(" ".repeat(gap)),
            Span::styled(key.clone(), accent),
        ]);
        frame.render_widget(
            Paragraph::new(line).style(Style::default().bg(theme.raised)),
            rect,
        );
        app.hits.actions.push((rect, id));
    };

    // Mascot beside the name and the start buttons.
    let hero_width = ART_WIDTH + 3 + BUTTON;
    if picture && area.width >= hero_width + 2 && area.height >= ART_ROWS {
        let rest = area.height - ART_ROWS;
        let gap = u16::from(rest >= 8);
        let shown = if rest >= 3 {
            (rest - 1 - gap).min(HIGHLIGHTS.len() as u16)
        } else {
            0
        };
        let list_width = area.width.saturating_sub(4).min(84).max(hero_width);
        let block_width = list_width.max(hero_width).min(area.width);
        let height = ART_ROWS + if shown > 0 { gap + 1 + shown } else { 0 };
        let top = area.y + (area.height - height) / 2;
        let left = area.x + (area.width - block_width) / 2;
        let hero_left = left + (block_width - hero_width) / 2;
        mascot(frame, hero_left, top, depth);
        let x = hero_left + ART_WIDTH + 3;
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("GUINEA NOTE", title),
                Span::styled(format!("  {version}"), muted),
            ])),
            Rect::new(x, top + 1, BUTTON, 1),
        );
        frame.render_widget(
            Paragraph::new(crate::workspace_render::clipped(tagline, BUTTON as usize)).style(muted),
            Rect::new(x, top + 2, BUTTON, 1),
        );
        for (index, item) in buttons.iter().enumerate() {
            let rect = Rect::new(x, top + 4 + index as u16, BUTTON, 1);
            if rect.bottom() > top + ART_ROWS {
                break;
            }
            button(frame, app, rect, item);
        }
        if shown > 0 {
            let y = top + ART_ROWS + gap;
            let heading = if vi { "NỔI BẬT" } else { "HIGHLIGHTS" };
            let rule = "─".repeat(list_width.saturating_sub(width(heading) + 1) as usize);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(heading, title),
                    Span::styled(format!(" {rule}"), Style::default().fg(theme.faint)),
                ])),
                Rect::new(left, y, list_width, 1),
            );
            let name_width = HIGHLIGHTS
                .iter()
                .map(|h| width(if vi { h.2 } else { h.1 }))
                .max()
                .unwrap_or(0)
                + 2;
            for (index, &(id, en, vi_name, en_detail, vi_detail)) in
                HIGHLIGHTS.iter().take(shown as usize).enumerate()
            {
                let row = Rect::new(left, y + 1 + index as u16, list_width, 1);
                let key = if id.is_empty() {
                    String::new()
                } else {
                    key_label(id)
                };
                let name = if vi { vi_name } else { en };
                let detail_room =
                    list_width.saturating_sub(2 + name_width + width(&key) + 2) as usize;
                let detail = crate::workspace_render::clipped(
                    if vi { vi_detail } else { en_detail },
                    detail_room,
                );
                let pad = list_width.saturating_sub(2 + name_width + width(&detail) + width(&key));
                frame.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled("◆ ", accent),
                        Span::styled(
                            format!("{name:<width$}", width = name_width as usize),
                            text.add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(detail, muted),
                        Span::raw(" ".repeat(pad as usize)),
                        Span::styled(key, accent),
                    ])),
                    row,
                );
            }
        }
        return;
    }

    // Letters only: the name, the tagline and the start buttons.
    if area.height >= 9 && area.width >= 34 {
        let block = area.width.min(BUTTON + 4);
        let x = area.x + (area.width - block) / 2;
        let rows = 3 + buttons.len() as u16;
        let top = area.y + area.height.saturating_sub(rows) / 2;
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("GUINEA NOTE", title),
                Span::styled(format!("  {version}"), muted),
            ]))
            .alignment(Alignment::Center),
            Rect::new(area.x, top, area.width, 1),
        );
        frame.render_widget(
            Paragraph::new(crate::workspace_render::clipped(
                tagline,
                area.width as usize,
            ))
            .style(muted)
            .alignment(Alignment::Center),
            Rect::new(area.x, top + 1, area.width, 1),
        );
        for (index, item) in buttons.iter().enumerate() {
            let rect = Rect::new(x + 2, top + 3 + index as u16, block - 4, 1);
            if rect.bottom() > area.bottom() {
                break;
            }
            button(frame, app, rect, item);
        }
        return;
    }
    let locale = app.config.language;
    frame.render_widget(
        Paragraph::new(
            locale
                .tr("GUINEA NOTE\n\nCtrl+O  Open file\nCtrl+N  New document")
                .into_owned(),
        )
        .style(accent)
        .alignment(Alignment::Center),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use ratatui::{Terminal, backend::TestBackend};

    fn screen(config: Config, width: u16, height: u16) -> (String, App) {
        let mut app = App::new(Vec::new(), false, config);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| crate::render::draw(f, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let text = (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        (text, app)
    }

    #[test]
    fn art_rows_are_one_width_and_use_known_colours() {
        for row in ART {
            assert_eq!(row.len(), ART_WIDTH as usize, "{row}");
            for code in row.bytes().filter(|&c| c != b'.') {
                assert!(pixel(code, Depth::Rgb).is_some(), "{}", code as char);
            }
        }
        assert_eq!(ART.len(), (2 * ART_ROWS - 1) as usize);
        assert_eq!(cube((34, 197, 94)), 41);
    }

    #[test]
    fn welcome_shows_the_mascot_the_start_buttons_and_highlights() {
        for (language, name, heading, prompt) in [
            (Locale::Vi, "GUINEA NOTE", "NỔI BẬT", "Prompt AI mới"),
            (Locale::En, "GUINEA NOTE", "HIGHLIGHTS", "New AI prompt"),
        ] {
            let config = Config {
                language,
                no_color: false,
                ..Config::default()
            };
            let (text, app) = screen(config, 80, 24);
            assert!(text.contains(name), "{text}");
            assert!(text.contains(heading), "{text}");
            assert!(text.contains(prompt), "{text}");
            assert!(text.contains('▀') && text.contains(">_"), "{text}");
            let commands: Vec<&str> = app.hits.actions.iter().map(|a| a.1).collect();
            for id in ["open", "new", "new-prompt", "open-recent"] {
                assert!(commands.contains(&id), "{commands:?}");
            }
        }
    }

    #[test]
    fn small_screens_and_no_color_fall_back_to_letters() {
        let plain = Config {
            no_color: true,
            ..Config::default()
        };
        let (text, _) = screen(plain, 80, 24);
        assert!(
            !text.contains('▀') && text.contains("GUINEA NOTE"),
            "{text}"
        );
        for (width, height) in [(30, 9), (44, 16), (60, 20), (120, 36), (220, 50)] {
            let config = Config {
                no_color: false,
                ..Config::default()
            };
            let (text, _) = screen(config, width, height);
            assert!(text.contains("GUINEA NOTE"), "{width}x{height}\n{text}");
        }
    }
}
