//! The welcome tab of an empty start: the Guinea Note logo (a terminal icon
//! and the "GuineaNote" wordmark in pixel letters, as in the brand's
//! horizontal logo), the ways to begin and the features worth knowing.
//! Short or narrow screens drop the highlights, then the icon, then the
//! pixel letters; NO_COLOR shows the name in plain letters.
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{app::App, i18n::Locale, theme::Theme};

/// Pixel letters, 7 pixels tall; `#` is ink. Two pixels make one terminal
/// row (`▀`/`▄`/`█`), so the letters are 4 rows tall.
const LETTERS: [(char, [&str; 7]); 9] = [
    (
        'G',
        [
            ".####.", "##..##", "##....", "##.###", "##..##", "##..##", ".####.",
        ],
    ),
    (
        'u',
        [
            "......", "......", "##..##", "##..##", "##..##", "##..##", ".#####",
        ],
    ),
    ('i', ["##", "..", "##", "##", "##", "##", "##"]),
    (
        'n',
        [
            "......", "......", "#####.", "##..##", "##..##", "##..##", "##..##",
        ],
    ),
    (
        'e',
        [
            "......", "......", ".####.", "##..##", "######", "##....", ".####.",
        ],
    ),
    (
        'a',
        [
            "......", "......", ".####.", "....##", ".#####", "##..##", ".#####",
        ],
    ),
    (
        'N',
        [
            "##...##", "###..##", "####.##", "##.####", "##..###", "##...##", "##...##",
        ],
    ),
    (
        'o',
        [
            "......", "......", ".####.", "##..##", "##..##", "##..##", ".####.",
        ],
    ),
    (
        't',
        [
            ".##..", ".##..", "#####", ".##..", ".##..", ".##..", "..###",
        ],
    ),
];
const LOGO_ROWS: u16 = 4;

/// "Guinea" in the text colour, "Note" in brand green, one blank pixel
/// between letters: (pixel rows, which pixels are "Note").
fn wordmark() -> Vec<Vec<Option<bool>>> {
    let mut rows = vec![Vec::new(); 8];
    for (word, green) in [("Guinea", false), ("Note", true)] {
        for (index, ch) in word.chars().enumerate() {
            let glyph = LETTERS
                .iter()
                .find(|(c, _)| *c == ch)
                .map(|(_, g)| g)
                .expect("letter drawn");
            let width = glyph[0].len();
            for (y, row) in rows.iter_mut().enumerate() {
                if word == "Note" && index == 0 || index > 0 {
                    row.push(None);
                }
                match glyph.get(y) {
                    Some(line) => row.extend(line.bytes().map(|b| (b == b'#').then_some(green))),
                    None => row.extend(std::iter::repeat_n(None, width)),
                }
            }
        }
    }
    rows
}

fn wordmark_width() -> u16 {
    wordmark()[0].len() as u16
}

/// The terminal icon: a green frame, a dark screen and `>_`.
const ICON: [&str; 8] = [
    "GGGGGGGGG",
    "GDDDDDDDG",
    "GDDDDDDDG",
    "GDDDDDDDG",
    "GDDDDDDDG",
    "GDDDDDDDG",
    "GGGGGGGGG",
    ".........",
];
const ICON_WIDTH: u16 = 9;
const ICON_TEXT: [(u16, u16, &str); 2] = [(1, 2, ">"), (1, 3, "_")];

/// How colours reach the terminal: 24-bit, the 256-colour cube, or the 16
/// ANSI names (which the ANSI pass keeps as they are).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    Rgb,
    Cube,
    Ansi,
}

/// A brand colour (icon/brand/README.md) at the terminal's colour depth.
fn brand(rgb: (u8, u8, u8), ansi: Color, depth: Depth) -> Color {
    match depth {
        Depth::Rgb => Color::Rgb(rgb.0, rgb.1, rgb.2),
        Depth::Cube => Color::Indexed(cube(rgb)),
        Depth::Ansi => ansi,
    }
}

fn green(depth: Depth) -> Color {
    brand((34, 197, 94), Color::Green, depth)
}

fn screen_colour(depth: Depth) -> Color {
    brand((11, 19, 32), Color::Black, depth)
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

/// Paints pixel rows two at a time; `None` pixels keep the panel behind.
fn paint(frame: &mut Frame<'_>, x: u16, y: u16, pixels: &[Vec<Option<Color>>]) {
    let buffer = frame.buffer_mut();
    let area = buffer.area;
    for row in 0..pixels.len().div_ceil(2) {
        let top = &pixels[2 * row];
        let bottom = pixels.get(2 * row + 1);
        for (col, up) in top.iter().enumerate() {
            let (cx, cy) = (x + col as u16, y + row as u16);
            if cx >= area.right() || cy >= area.bottom() {
                continue;
            }
            let down = bottom.and_then(|b| b.get(col)).copied().flatten();
            let cell = &mut buffer[(cx, cy)];
            match (*up, down) {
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
}

/// The logo at (x, y): the icon (when `icon`) and the wordmark.
fn logo(frame: &mut Frame<'_>, x: u16, y: u16, icon: bool, ink: Color, depth: Depth) {
    let mut left = x;
    if icon {
        let pixels: Vec<Vec<Option<Color>>> = ICON
            .iter()
            .map(|row| {
                row.bytes()
                    .map(|b| match b {
                        b'G' => Some(green(depth)),
                        b'D' => Some(screen_colour(depth)),
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        paint(frame, x, y, &pixels);
        let area = frame.buffer_mut().area;
        for (row, col, glyph) in ICON_TEXT {
            let (cx, cy) = (x + col, y + row);
            if cx < area.right() && cy < area.bottom() {
                frame.buffer_mut()[(cx, cy)].set_symbol(glyph).set_style(
                    Style::default()
                        .fg(brand((134, 239, 172), Color::LightGreen, depth))
                        .bg(screen_colour(depth))
                        .add_modifier(Modifier::BOLD),
                );
            }
        }
        left += ICON_WIDTH + 2;
    }
    let pixels: Vec<Vec<Option<Color>>> = wordmark()
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|p| p.map(|note| if note { green(depth) } else { ink }))
                .collect()
        })
        .collect();
    paint(frame, left, y, &pixels);
}

/// (command, English, Vietnamese): the ways to begin, also clickable.
const START: [(&str, &str, &str); 4] = [
    ("new-prompt", "New AI prompt", "Prompt AI mới"),
    ("open", "Open a file", "Mở một file"),
    ("new", "New document", "Tài liệu mới"),
    ("open-recent", "Recent files", "File gần đây"),
];

/// (key command or "", title EN, title VI, detail EN, detail VI)
const HIGHLIGHTS: [(&str, &str, &str, &str, &str); 6] = [
    (
        "copy-prompt",
        "AI prompts",
        "Prompt AI",
        "templates, {{variables}}, one-key copy",
        "mẫu, {{biến}}, chèn file, chép một phím",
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

const BUTTON: u16 = 36;

pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, area: Rect, theme: Theme) {
    let vi = app.config.language == Locale::Vi;
    let depth = if app.config.ansi_colors {
        Depth::Ansi
    } else if app.config.basic_colors {
        Depth::Cube
    } else {
        Depth::Rgb
    };
    let text = Style::default().fg(theme.text);
    let muted = Style::default().fg(theme.muted);
    let accent = Style::default().fg(theme.accent);
    let title = accent.add_modifier(Modifier::BOLD);
    let tagline = format!(
        "{} · v{}",
        if vi {
            "Soạn thảo nhanh, gọn ngay trong terminal"
        } else {
            "A fast, focused editor for your terminal"
        },
        env!("CARGO_PKG_VERSION")
    );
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
        let label = crate::workspace_render::clipped(label, room.saturating_sub(key_width + 5));
        let gap = room.saturating_sub(width(&label) as usize + key_width + 4);
        let prompt = *id == "new-prompt";
        let line = Line::from(vec![
            Span::styled(" ▸ ", accent),
            Span::styled(label, if prompt { title } else { text }),
            Span::raw(" ".repeat(gap)),
            Span::styled(format!("{key} "), accent),
        ]);
        frame.render_widget(
            Paragraph::new(line).style(Style::default().bg(theme.raised)),
            rect,
        );
        app.hits.actions.push((rect, id));
    };

    let word = wordmark_width();
    // Two blank columns at least on each side of the logo.
    let pixels = !app.config.no_color && area.width >= word + 4 && area.height >= 9;
    let icon = pixels && area.width >= word + ICON_WIDTH + 2 + 4;
    if pixels {
        // Logo, tagline, start buttons (two by two when wide), highlights.
        let two_columns = area.width >= 2 * BUTTON + 2 + 2;
        let button_rows = if two_columns { 2 } else { 4 };
        let core = LOGO_ROWS + 1 + 1 + button_rows;
        let rest = area.height.saturating_sub(core);
        let gap = u16::from(rest >= 9);
        let shown = if rest >= 4 {
            (rest - 2 - 2 * gap).min(HIGHLIGHTS.len() as u16)
        } else {
            0
        };
        let height = core + if shown > 0 { 1 + gap + 1 + shown } else { 0 } + gap;
        let mut y = area.y + area.height.saturating_sub(height) / 2;
        let logo_width = word + if icon { ICON_WIDTH + 2 } else { 0 };
        logo(
            frame,
            area.x + (area.width - logo_width) / 2,
            y,
            icon,
            theme.text,
            depth,
        );
        y += LOGO_ROWS + gap;
        frame.render_widget(
            Paragraph::new(crate::workspace_render::clipped(
                &tagline,
                area.width.saturating_sub(2) as usize,
            ))
            .style(muted)
            .alignment(Alignment::Center),
            Rect::new(area.x + 1, y, area.width.saturating_sub(2), 1),
        );
        y += 2;
        let block = if two_columns { 2 * BUTTON + 2 } else { BUTTON };
        let left = area.x + (area.width - block.min(area.width)) / 2;
        for (index, item) in buttons.iter().enumerate() {
            let (col, row) = if two_columns {
                (index as u16 % 2, index as u16 / 2)
            } else {
                (0, index as u16)
            };
            let rect = Rect::new(
                left + col * (BUTTON + 2),
                y + row,
                BUTTON.min(area.width),
                1,
            );
            if rect.bottom() <= area.bottom() {
                button(frame, app, rect, item);
            }
        }
        y += button_rows + 1 + gap;
        if shown > 0 {
            let list_width = area.width.saturating_sub(4).min(84);
            let list_left = area.x + (area.width - list_width) / 2;
            let heading = if vi { "NỔI BẬT" } else { "HIGHLIGHTS" };
            let rule = "─".repeat(list_width.saturating_sub(width(heading) + 1) as usize);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(heading, title),
                    Span::styled(format!(" {rule}"), Style::default().fg(theme.faint)),
                ])),
                Rect::new(list_left, y, list_width, 1),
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
                let row = Rect::new(list_left, y + 1 + index as u16, list_width, 1);
                if row.bottom() > area.bottom() {
                    break;
                }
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

    // Plain letters: the name, the tagline and the start buttons.
    if area.height >= 7 && area.width >= 30 {
        let block = area.width.min(BUTTON + 4);
        let x = area.x + (area.width - block) / 2;
        let rows = (3 + buttons.len() as u16).min(area.height);
        let top = area.y + area.height.saturating_sub(rows) / 2;
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("Guinea", text.add_modifier(Modifier::BOLD)),
                Span::styled("Note", title),
            ]))
            .alignment(Alignment::Center),
            Rect::new(area.x, top, area.width, 1),
        );
        frame.render_widget(
            Paragraph::new(crate::workspace_render::clipped(
                &tagline,
                area.width.saturating_sub(2) as usize,
            ))
            .style(muted)
            .alignment(Alignment::Center),
            Rect::new(area.x + 1, top + 1, area.width.saturating_sub(2), 1),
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
    fn letters_are_seven_pixels_and_the_wordmark_fits_80_columns() {
        for (ch, glyph) in LETTERS {
            assert!(glyph.iter().all(|r| r.len() == glyph[0].len()), "{ch}");
        }
        assert!(ICON.iter().all(|r| r.len() == ICON_WIDTH as usize));
        // Icon, gap and wordmark inside the 76 columns of an 80-column panel.
        assert!(wordmark_width() + 4 <= 76);
        assert_eq!(cube((34, 197, 94)), 41);
    }

    #[test]
    fn welcome_shows_the_logo_the_start_buttons_and_highlights() {
        for (language, heading, prompt) in [
            (Locale::Vi, "NỔI BẬT", "Prompt AI mới"),
            (Locale::En, "HIGHLIGHTS", "New AI prompt"),
        ] {
            let config = Config {
                language,
                no_color: false,
                ..Config::default()
            };
            let (text, app) = screen(config, 80, 24);
            assert!(text.contains(heading), "{text}");
            assert!(text.contains(prompt), "{text}");
            assert!(text.contains("Alt+Shift+P"), "{text}");
            // 80 columns hold the wordmark; the icon needs a wider panel.
            assert!(text.contains('▀') && !text.contains(">_"), "{text}");
            let (wide, _) = screen(
                Config {
                    language,
                    no_color: false,
                    ..Config::default()
                },
                120,
                30,
            );
            assert!(wide.contains('▀') && wide.contains(">_"), "{wide}");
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
        assert!(!text.contains('▀') && text.contains("GuineaNote"), "{text}");
        for (width, height) in [(30, 9), (44, 16), (60, 20), (120, 36), (220, 50)] {
            let config = Config {
                no_color: false,
                ..Config::default()
            };
            let (text, _) = screen(config, width, height);
            assert!(
                text.contains('▀') || text.contains("GuineaNote") || text.contains("GUINEA NOTE"),
                "{width}x{height}\n{text}"
            );
        }
    }
}
