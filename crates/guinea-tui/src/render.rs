use guinea_core::coordinates::display_grapheme;
use guinea_syntax::{HighlightSpan, TokenKind};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{app::App, theme::Theme};

pub(crate) fn safe(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { '�' } else { ch })
        .collect()
}

/// Scalars of a line lexed for highlighting; beyond, text renders plain.
const HIGHLIGHT_SCALARS: usize = 16_384;

/// Highlights of one line's prefix, kept across the wrapped rows of a frame
/// so a long line is lexed once instead of once per row.
pub(crate) struct LineHighlights {
    line: usize,
    revision: u64,
    /// Scalars lexed from the line start.
    end: usize,
    spans: Vec<HighlightSpan>,
}

/// Lex from a known line origin, then clip spans to the visible scalar range.
/// Unknown context beyond the budget renders plain text rather than false colors.
///
/// `ahead` lexes that many scalars past the window too (bounded by the line
/// and the budget) and keeps the result in `cache`: wrapped rows of the same
/// line then reuse it. With `ahead` 0 only the prefix through the window is
/// lexed, as before.
pub(crate) fn source_highlights(
    document: &guinea_core::Document,
    line: usize,
    window: &guinea_core::LineWindow,
    language: guinea_syntax::Language,
    state: guinea_syntax::LineState,
    ahead: usize,
    cache: &mut Option<LineHighlights>,
) -> Option<guinea_syntax::Highlights> {
    use guinea_core::TextBuffer;
    let origin = document.buffer().line_to_char(line).ok()?;
    let offset = window.char_start.checked_sub(origin)?;
    let visible = window.text.chars().count();
    let need = offset.saturating_add(visible);
    if need > HIGHLIGHT_SCALARS {
        return None;
    }
    let revision = document.revision();
    let cached = cache
        .as_ref()
        .is_some_and(|c| c.line == line && c.revision == revision && c.end >= need);
    if !cached {
        let line_end = if line + 1 < document.buffer().len_lines() {
            document.buffer().line_to_char(line + 1).ok()?
        } else {
            document.buffer().len_chars()
        };
        let end = need
            .saturating_add(ahead)
            .min(HIGHLIGHT_SCALARS)
            .min(line_end - origin)
            .max(need);
        let prefix = document.buffer().slice(origin..origin + end).ok()?;
        let prefix = if end > need {
            // Lexed past the window: leave out the line break itself.
            prefix.trim_end_matches(['\r', '\n'])
        } else {
            prefix.as_str()
        };
        let (highlights, _) =
            guinea_syntax::BasicSyntax.highlight_line_from(language, prefix, revision, state);
        *cache = Some(LineHighlights {
            line,
            revision,
            end: prefix.chars().count().max(need),
            spans: highlights.spans,
        });
    }
    // Spans are sorted and disjoint: skip to the first one that reaches the
    // window instead of clipping every span of the line for each row.
    let spans = &cache.as_ref()?.spans;
    let first = spans.partition_point(|span| span.chars.end <= offset);
    let spans = spans[first..]
        .iter()
        .take_while(|span| span.chars.start < need)
        .filter_map(|span| {
            let start = span.chars.start.max(offset);
            let end = span.chars.end.min(need);
            (start < end).then(|| HighlightSpan {
                chars: start - offset..end - offset,
                ..span.clone()
            })
        })
        .collect();
    Some(guinea_syntax::Highlights { revision, spans })
}

// Lex only the prefix needed for this viewport. Starting at byte zero keeps
// the line-local string/comment context correct while avoiding hidden suffixes.
#[cfg(test)]
pub(crate) fn prefix_through_cell(text: &str, right: usize, tab_width: usize) -> &str {
    let mut cell = 0;
    let mut end = 0;
    for (byte, grapheme) in guinea_core::coordinates::clusters(text) {
        if cell >= right {
            break;
        }
        cell += display_grapheme(grapheme, cell, tab_width).1;
        end = byte + grapheme.len();
    }
    &text[..end]
}

/// Clip by terminal cells, padding any partially clipped wide grapheme. Never
/// emit half of an emoji/CJK cluster, nor a raw terminal control sequence.
#[cfg(test)]
fn visible_line(
    text: &str,
    start_char: usize,
    selection: std::ops::Range<usize>,
    left: usize,
    width: usize,
    tab_width: usize,
) -> Line<'static> {
    styled_line(
        text,
        start_char,
        selection,
        left,
        width,
        tab_width,
        LinePaint {
            cell_start: 0,
            theme: Theme::new(false),
            highlights: &[],
            marks: &[],
            tint: None,
        },
    )
}

pub(crate) struct LinePaint<'a> {
    pub cell_start: usize,
    pub theme: Theme,
    pub highlights: &'a [HighlightSpan],
    /// Absolute scalar ranges painted over syntax colors (selection wins).
    pub marks: &'a [(std::ops::Range<usize>, Mark)],
    /// Text colour of the whole line (compare tab), instead of the theme's.
    pub tint: Option<ratatui::style::Color>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Another occurrence of the selected word (smart highlighting).
    Occurrence,
    /// The bracket at the caret or its match.
    Bracket,
    /// A Mark All match (Notepad++ "Find Mark Style").
    Found,
    /// The changed part of a line in the compare tab.
    Changed,
    /// Another caret's selection (several carets).
    Selected,
    /// Another caret (several carets): the cell it sits on.
    Caret,
}

/// The colour and weight of one syntax token.
pub(crate) fn token_style(kind: TokenKind, theme: Theme) -> Style {
    let base = Style::default();
    match kind {
        TokenKind::Keyword => base.fg(theme.keyword).add_modifier(Modifier::BOLD),
        TokenKind::String => base.fg(theme.accent),
        TokenKind::Number | TokenKind::Constant => base.fg(theme.warm),
        TokenKind::Comment => base.fg(theme.muted).add_modifier(Modifier::ITALIC),
        TokenKind::Heading => base.fg(theme.accent).add_modifier(Modifier::BOLD),
        TokenKind::Key => base.fg(theme.key),
        TokenKind::Property => base.fg(theme.secondary),
        TokenKind::Function => base.fg(theme.secondary).add_modifier(Modifier::BOLD),
        TokenKind::Type => base.fg(theme.warm).add_modifier(Modifier::ITALIC),
        TokenKind::Operator => base.fg(theme.warm),
        TokenKind::Punctuation => base.fg(theme.muted),
        TokenKind::Attribute => base.fg(theme.keyword).add_modifier(Modifier::ITALIC),
        TokenKind::Escape => base.fg(theme.warm).add_modifier(Modifier::BOLD),
    }
}

pub(crate) fn styled_line(
    text: &str,
    start_char: usize,
    selection: std::ops::Range<usize>,
    left: usize,
    width: usize,
    tab_width: usize,
    paint: LinePaint<'_>,
) -> Line<'static> {
    // Adjacent graphemes with the same style share one span: fewer spans
    // and allocations per row, and the same cells on screen (see `joins`).
    let mut spans = Vec::new();
    let mut run = String::new();
    let mut run_style = Style::default();
    let mut run_verbatim = false;
    let mut cell = paint.cell_start;
    let mut char_idx = start_char;
    let mut token_idx = 0;
    for (_, g) in guinea_core::coordinates::clusters(text) {
        let count = g.chars().count();
        // Printable ASCII is shown as is: no allocation for most code.
        let (display, cells) = match g.as_bytes() {
            [b' '..=b'~'] => (std::borrow::Cow::Borrowed(g), 1),
            _ => {
                let (display, cells) = display_grapheme(g, cell, tab_width);
                (std::borrow::Cow::Owned(display), cells)
            }
        };
        let next = cell + cells;
        if cell >= left + width {
            break;
        }
        if next > left {
            let visible_start = cell.max(left);
            let visible_end = next.min(left + width);
            let output = if cell < left || next > left + width {
                std::borrow::Cow::Owned(" ".repeat(visible_end - visible_start))
            } else {
                display
            };
            let relative = char_idx - start_char;
            while paint
                .highlights
                .get(token_idx)
                .is_some_and(|span| span.chars.end <= relative)
            {
                token_idx += 1;
            }
            let token = paint
                .highlights
                .get(token_idx)
                .filter(|span| span.chars.contains(&relative));
            let base = paint.tint.unwrap_or(paint.theme.text);
            let mut style = token.map_or(Style::default().fg(base), |span| {
                token_style(span.kind, paint.theme)
            });
            match paint
                .marks
                .iter()
                .find(|(range, _)| range.contains(&char_idx))
                .map(|(_, mark)| *mark)
            {
                Some(Mark::Occurrence) => {
                    style = style
                        .bg(paint.theme.occurrence)
                        .add_modifier(Modifier::BOLD);
                }
                Some(Mark::Bracket) => {
                    style = style
                        .fg(paint.theme.canvas)
                        .bg(paint.theme.accent)
                        .add_modifier(Modifier::BOLD);
                }
                // Reversed warm-on-canvas: a warm background in colour, and
                // reverse video once NO_COLOR resets every colour.
                Some(Mark::Found) => {
                    style = style
                        .fg(paint.theme.warm)
                        .bg(paint.theme.canvas)
                        .add_modifier(Modifier::REVERSED);
                }
                // Reverse video: readable in colour and with NO_COLOR.
                Some(Mark::Changed) => {
                    style = style
                        .fg(base)
                        .bg(paint.theme.canvas)
                        .add_modifier(Modifier::REVERSED | Modifier::BOLD);
                }
                Some(Mark::Selected) => {
                    style = style.bg(paint.theme.line).fg(paint.theme.text);
                }
                // Reverse video, like the terminal's own block cursor.
                Some(Mark::Caret) => {
                    style = style.fg(paint.theme.text).add_modifier(Modifier::REVERSED);
                }
                None => {}
            }
            if char_idx < selection.end && char_idx + count > selection.start {
                style = style.bg(paint.theme.line).fg(paint.theme.text);
            }
            let verbatim = output == g;
            if joins(&run, run_verbatim, &output, verbatim) && style == run_style {
                run.push_str(&output);
            } else {
                if !run.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut run), run_style));
                }
                run.push_str(&output);
                run_style = style;
            }
            run_verbatim = verbatim;
        }
        cell = next;
        char_idx += count;
    }
    if !run.is_empty() {
        spans.push(Span::styled(run, run_style));
    }
    // Another caret at the end of the line sits on the cell after the text.
    if (left..left + width).contains(&cell)
        && paint
            .marks
            .iter()
            .any(|(range, mark)| *mark == Mark::Caret && range.start == char_idx)
    {
        spans.push(Span::styled(
            " ",
            Style::default()
                .fg(paint.theme.text)
                .add_modifier(Modifier::REVERSED),
        ));
    }
    Line::from(spans)
}

/// Whether `next` can extend the span text `run` without changing how the
/// terminal splits it into graphemes. Graphemes copied verbatim from the line
/// are a slice of it between grapheme boundaries, which segment the same way;
/// an ASCII character after an ASCII character is always a boundary (display
/// text never holds CR or LF). Anything else starts a new span.
fn joins(run: &str, run_verbatim: bool, next: &str, next_verbatim: bool) -> bool {
    if run.is_empty() {
        return false;
    }
    (run_verbatim && next_verbatim)
        || (run.as_bytes().last().is_some_and(u8::is_ascii)
            && next.as_bytes().first().is_some_and(u8::is_ascii))
}

pub fn draw(frame: &mut Frame<'_>, app: &mut App) {
    crate::workspace_render::draw(frame, app);
    if app.config.no_color {
        for cell in &mut frame.buffer_mut().content {
            cell.set_fg(ratatui::style::Color::Reset)
                .set_bg(ratatui::style::Color::Reset);
        }
    } else if app.config.ansi_colors {
        let theme = app.theme();
        for cell in &mut frame.buffer_mut().content {
            cell.set_fg(ansi_color(cell.fg, theme, false));
            cell.set_bg(ansi_color(cell.bg, theme, true));
        }
    }
}
fn ansi_color(
    color: ratatui::style::Color,
    theme: Theme,
    background: bool,
) -> ratatui::style::Color {
    use ratatui::style::Color;
    if color == theme.canvas || color == theme.panel {
        Color::Black
    } else if color == theme.raised {
        Color::DarkGray
    } else if color == theme.accent || color == theme.secondary || color == theme.keyword {
        if background {
            Color::Green
        } else {
            Color::LightGreen
        }
    } else if color == theme.key {
        if background {
            Color::Cyan
        } else {
            Color::LightCyan
        }
    } else if color == theme.occurrence {
        if background { Color::Blue } else { Color::Cyan }
    } else if color == theme.warm || color == theme.line {
        Color::Yellow
    } else if color == theme.danger {
        Color::Red
    } else if color == theme.faint {
        Color::DarkGray
    } else if color == theme.muted {
        Color::Gray
    } else if matches!(color, Color::Rgb(..) | Color::Indexed(_)) {
        if background {
            Color::Black
        } else {
            Color::White
        }
    } else {
        color
    }
}

/// Paints one row the way `Paragraph::new(line).style(base)` does. A row of
/// standalone scalars (ASCII, Latin and Vietnamese letters, box drawing),
/// which covers most source lines and the gutter, is written a cell per
/// scalar without segmenting graphemes; any other row goes through
/// `Paragraph`.
pub(crate) fn paint_row(frame: &mut Frame<'_>, line: Line<'_>, base: Style, area: Rect) {
    let plain = matches!(line.alignment, None | Some(Alignment::Left))
        && line.spans.iter().all(|span| {
            span.content
                .chars()
                .all(guinea_core::coordinates::standalone)
        });
    if !plain {
        frame.render_widget(Paragraph::new(line).style(base), area);
        return;
    }
    let buffer = frame.buffer_mut();
    let area = area.intersection(buffer.area);
    if area.is_empty() {
        return;
    }
    buffer.set_style(area, base);
    let mut x = area.x;
    for span in &line.spans {
        let style = line.style.patch(span.style);
        for (at, ch) in span.content.char_indices() {
            if x >= area.right() {
                return;
            }
            buffer[(x, area.y)]
                .set_symbol(&span.content[at..at + ch.len_utf8()])
                .set_style(style);
            x += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;
    #[test]
    fn joined_spans_paint_the_same_cells_as_one_span_per_grapheme() {
        use ratatui::{buffer::Buffer, layout::Rect, widgets::Widget};
        let text = "let x = \"Tiếng Việt\";\t// 中文 e\u{301} a\u{200b}b \u{1b}c 🙂!";
        let highlights = [
            HighlightSpan {
                chars: 0..3,
                kind: TokenKind::Keyword,
            },
            HighlightSpan {
                chars: 8..20,
                kind: TokenKind::String,
            },
        ];
        for (left, width, selection) in [(0, 60, 0..0), (2, 21, 5..12), (13, 9, 0..40)] {
            let line = styled_line(
                text,
                0,
                selection,
                left,
                width,
                4,
                LinePaint {
                    cell_start: 0,
                    theme: Theme::new(false),
                    highlights: &highlights,
                    marks: &[],
                    tint: None,
                },
            );
            let split = Line::from(
                line.spans
                    .iter()
                    .flat_map(|span| {
                        // One piece per displayed grapheme, as before joining.
                        // A zero-width mark only appears after its `◌`.
                        let mut pieces: Vec<String> = Vec::new();
                        for g in span.content.graphemes(true) {
                            match pieces.last_mut() {
                                Some(last) if Span::raw(g).width() == 0 => last.push_str(g),
                                _ => pieces.push(g.to_string()),
                            }
                        }
                        pieces
                            .into_iter()
                            .map(|g| Span::styled(g, span.style))
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>(),
            );
            let area = Rect::new(0, 0, width as u16, 1);
            let (mut joined, mut single) = (Buffer::empty(area), Buffer::empty(area));
            line.clone().render(area, &mut joined);
            split.render(area, &mut single);
            assert_eq!(joined, single, "left {left} width {width}");
        }
        // Plain ASCII in one style is one span, not one per character.
        assert_eq!(
            visible_line("hello world", 0, 0..0, 0, 20, 4).spans.len(),
            1
        );
    }
    #[test]
    fn painted_rows_match_paragraph_cell_for_cell() {
        use ratatui::{Terminal, backend::TestBackend, style::Color, widgets::Paragraph};
        let red = Style::default().fg(Color::Red);
        let blue = Style::default().fg(Color::Blue).bg(Color::Yellow);
        let rows: Vec<Line<'static>> = vec![
            Line::from(vec![
                Span::styled("  12 ", red),
                Span::styled("│", blue),
                Span::raw(" "),
            ]),
            Line::from(vec![Span::styled("fn main() { let x = 1; }", red)]),
            Line::from(vec![Span::styled("═▌┃━ ascii ▓", blue)]).style(red),
            Line::from(vec![Span::raw("e\u{301}x 中文 👍🏽 tab\tend")]),
            Line::from(vec![Span::raw("◆ bookmark ◽ wide shape")]),
            Line::from(vec![
                Span::styled("Nguyễn Văn Ă, đ", red),
                Span::raw(" ơ\u{301}"),
            ]),
            Line::from(vec![Span::raw(
                ('\u{a0}'..='\u{24f}')
                    .chain('\u{1e00}'..='\u{1eff}')
                    .chain('\u{2500}'..='\u{259f}')
                    .collect::<String>(),
            )]),
            Line::from(vec![Span::raw("")]),
            Line::from("centered").alignment(Alignment::Center),
        ];
        let base = Style::default().bg(Color::Blue);
        for line in rows {
            for width in [0u16, 1, 3, 7, 30, 700] {
                let area = Rect::new(2, 1, width, 1);
                let mut fast = Terminal::new(TestBackend::new(710, 3)).unwrap();
                let mut slow = Terminal::new(TestBackend::new(710, 3)).unwrap();
                fast.draw(|frame| super::paint_row(frame, line.clone(), base, area))
                    .unwrap();
                slow.draw(|frame| {
                    frame.render_widget(Paragraph::new(line.clone()).style(base), area)
                })
                .unwrap();
                assert_eq!(
                    fast.backend().buffer(),
                    slow.backend().buffer(),
                    "{line:?} width {width}"
                );
            }
        }
    }
    #[test]
    fn unified_search_keeps_both_fields_and_focused_actions_visible_without_mouse() {
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            for size in [(30, 9), (40, 28), (80, 24), (148, 42)] {
                let mut app = App::new(
                    vec![],
                    false,
                    Config {
                        language: locale,
                        mouse: false,
                        ..Config::default()
                    },
                );
                let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                for command in ["find", "replace"] {
                    app.command(command);
                    if let Some(crate::app::Modal::Search(search)) = app.modal.as_mut() {
                        search.query = "query".into();
                        search.replacement = "replacement".into();
                        search.focus = 7;
                    }
                    terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                    let content = terminal
                        .backend()
                        .buffer()
                        .content()
                        .iter()
                        .map(|cell| cell.symbol())
                        .collect::<String>();
                    assert!(content.contains("query"), "{size:?}");
                    assert!(content.contains("replacement"), "{size:?}");
                    assert!(
                        content.contains(if locale == crate::i18n::Locale::En {
                            "Searching"
                        } else {
                            "Đang tìm"
                        }),
                        "Search status hidden at {size:?}"
                    );
                    assert!(
                        content.contains(if locale == crate::i18n::Locale::En {
                            "Replace all"
                        } else {
                            "Thay tất cả"
                        }),
                        "{size:?}"
                    );
                    for (rect, _) in &app.hits.modal_actions {
                        assert!(rect.right() <= size.0 && rect.bottom() <= size.1);
                    }
                }
            }
        }
    }

    #[test]
    fn split_editor_shows_two_tabs_and_keys_go_to_the_focused_side() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let mut app = App::new(vec![], false, Config::default());
        app.handle(Event::Paste("alpha left".into()));
        app.command("new");
        app.handle(Event::Paste("beta right".into()));
        let mut terminal = Terminal::new(TestBackend::new(120, 24)).unwrap();
        app.command("split-editor");
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let rows = screen(&terminal).join("\n");
        assert!(
            rows.contains("beta right") && rows.contains("alpha left"),
            "{rows}"
        );
        // The focused tab (beta) is on the left, the other on the right.
        let row = screen(&terminal)
            .into_iter()
            .find(|r| r.contains("beta right"))
            .unwrap();
        assert!(row.find("beta right") < row.find("alpha left"), "{row}");
        // Alt+W focuses the other side; typing goes there.
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('w'),
            KeyModifiers::ALT,
        )));
        assert_eq!(app.document().text(), "alpha left");
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('!'),
            KeyModifiers::NONE,
        )));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let row = screen(&terminal)
            .into_iter()
            .find(|r| r.contains("beta right"))
            .unwrap();
        // The tabs keep their sides.
        assert!(row.find("beta right") < row.find("alpha left!"), "{row}");
        // A click on the other side focuses it.
        let other = app.hits.other_pane;
        app.handle(Event::Mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: other.x + 3,
            row: other.y + 2,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.document().text(), "beta right");
        // Switching the focused side to the other side's tab moves the focus.
        app.command("prev");
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.document().text(), "alpha left!");
        assert!(app.split.is_some());
        // The same command closes the split; one tab cannot split.
        app.command("split-editor");
        assert!(app.split.is_none());
        let mut single = App::new(vec![], false, Config::default());
        single.command("split-editor");
        assert!(single.split.is_none());
        assert!(single.message.contains("second tab"), "{}", single.message);
    }

    fn screen(terminal: &Terminal<TestBackend>) -> Vec<String> {
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    fn review_grid_app(locale: crate::i18n::Locale, text: &str, name: &str) -> App {
        let mut app = App::new(
            vec![],
            false,
            Config {
                language: locale,
                ..Config::default()
            },
        );
        app.tabs[0].document.path = Some(name.into());
        app.tabs[0].document.insert(text).unwrap();
        app.command("review-tab");
        app
    }

    fn settle_review(app: &mut App, terminal: &mut Terminal<TestBackend>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            terminal.draw(|frame| draw(frame, app)).unwrap();
            app.poll_jobs();
            let review = &app.tabs[app.active].review;
            // Too small to show a review body: nothing to wait for.
            if review.width == 0 || (review.ready() && !review.busy() && !review.ordering()) {
                terminal.draw(|frame| draw(frame, app)).unwrap();
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "review did not settle: ready {} busy {} ordering {} width {}\n{}",
                review.ready(),
                review.busy(),
                review.ordering(),
                review.width,
                screen(terminal).join("\n")
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn data_grid_renders_sticky_header_cursor_and_record_panel_at_every_size() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let csv = "name;city;score;joined\nAn Nguyễn;Hà Nội;9,5;2026-01-02\nBình;Huế;;2025-12-31\n界 Chi;Đà Nẵng;7;2024-06-30\n";
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            let vi = locale == crate::i18n::Locale::Vi;
            for size in [(30, 9), (50, 14), (80, 24), (120, 32)] {
                let mut app = review_grid_app(locale, csv, "people.csv");
                let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                settle_review(&mut app, &mut terminal);
                let text = screen(&terminal).join("\n");
                if app.tabs[app.active].review.grid().is_none() {
                    assert!(size.1 < 10, "{locale:?} {size:?}:\n{text}");
                    continue;
                }
                if size.1 >= 14 {
                    assert!(text.contains("CSV · "), "{locale:?} {size:?}:\n{text}");
                    assert!(text.contains("name"), "{locale:?} {size:?}:\n{text}");
                    assert!(text.contains("An Ngu"), "{locale:?} {size:?}:\n{text}");
                }
                // Move to the score column, sort descending, open the record.
                for key in [KeyCode::Right, KeyCode::Right] {
                    app.handle(Event::Key(KeyEvent::new(key, KeyModifiers::NONE)));
                }
                for _ in 0..2 {
                    app.handle(Event::Key(KeyEvent::new(
                        KeyCode::Char('s'),
                        KeyModifiers::NONE,
                    )));
                }
                app.handle(Event::Key(KeyEvent::new(
                    KeyCode::Enter,
                    KeyModifiers::NONE,
                )));
                settle_review(&mut app, &mut terminal);
                let text = screen(&terminal).join("\n");
                let review = &app.tabs[app.active].review;
                assert_eq!(review.query.sort, Some((2, true)));
                assert_eq!(
                    review.view_row(0),
                    0,
                    "9,5 is a number in a ; file: An first"
                );
                if size.0 >= 50 && size.1 >= 14 {
                    assert!(
                        text.contains(if vi { "BẢN GHI" } else { "RECORD" }),
                        "{locale:?} {size:?}:\n{text}"
                    );
                    assert!(
                        text.contains(if vi { "CỘT score" } else { "COLUMN score" }),
                        "{locale:?} {size:?}:\n{text}"
                    );
                }
                if std::env::var_os("GRID_PREVIEW").is_some() {
                    println!("{locale:?} {size:?}\n{text}\n");
                }
            }
        }
    }

    #[test]
    fn recent_files_list_renders_at_every_size_in_both_languages() {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("Việt kept.md");
        std::fs::write(&kept, "x").unwrap();
        let gone = dir.path().join("gone.txt");
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            for size in [(30, 9), (40, 28), (80, 24), (106, 30)] {
                let mut app = App::new(
                    vec![],
                    false,
                    Config {
                        language: locale,
                        ..Config::default()
                    },
                );
                app.recent.touch(&gone);
                app.recent.touch(&kept);
                app.command("open-recent");
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while matches!(&app.modal, Some(crate::app::Modal::FilePicker(p)) if p.busy()) {
                    app.poll_jobs();
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let text = screen(&terminal).join("\n");
                let vi = locale == crate::i18n::Locale::Vi;
                assert!(
                    text.contains(if vi {
                        "FILE GẦN ĐÂY"
                    } else {
                        "RECENT FILES"
                    }),
                    "{locale:?} {size:?}:\n{text}"
                );
                if size.0 >= 80 {
                    assert!(text.contains("Việt kept.md"), "{size:?}:\n{text}");
                    let missing = if vi { "Không còn" } else { "Missing" };
                    assert!(
                        text.lines()
                            .any(|row| row.contains("gone.txt") && row.contains(missing)),
                        "{size:?}:\n{text}"
                    );
                }
            }
        }
    }

    #[test]
    fn file_details_show_whole_labels_and_fields_at_every_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("việt.md");
        std::fs::write(&path, "Việt\r\n").unwrap();
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            for size in [(30, 9), (40, 28), (80, 24), (100, 30)] {
                let mut app = App::new(
                    vec![],
                    false,
                    Config {
                        language: locale,
                        ..Config::default()
                    },
                );
                app.tabs[0].document = guinea_io::open(&path, false, u64::MAX).unwrap();
                app.command("file-info");
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while let Some(crate::app::Modal::FileInfo(info)) = app.modal.as_mut()
                    && info.details.is_none()
                {
                    info.poll();
                    assert!(
                        std::time::Instant::now() < deadline,
                        "details never arrived"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let rows = screen(&terminal);
                let text = rows.join("\n");
                let first = if locale == crate::i18n::Locale::En {
                    "Full path"
                } else {
                    "Đường dẫn"
                };
                assert!(text.contains(first), "{locale:?} {size:?}:\n{text}");
                // The dialog title follows its corner directly.
                assert!(
                    rows.iter().any(|row| row.contains("╭ ")
                        && (row.contains("FILE") || row.contains("THÔNG TIN"))),
                    "{size:?}:\n{text}"
                );
                assert!(!text.contains("╭  ─"), "{size:?}:\n{text}");
                if size.0 >= 80 {
                    // Scroll to the end: the longest labels are shown whole.
                    if let Some(crate::app::Modal::FileInfo(info)) = app.modal.as_mut() {
                        info.top = info.details.as_ref().unwrap().fields.len() - 4;
                    }
                    terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                    let text = screen(&terminal).join("\n");
                    let (label, value) = if locale == crate::i18n::Locale::En {
                        ("Matches last open/save", "Yes")
                    } else {
                        ("Đĩa khớp lần mở/lưu", "Có")
                    };
                    assert!(text.contains(label), "{locale:?} {size:?}:\n{text}");
                    assert!(text.contains(value), "{locale:?} {size:?}:\n{text}");
                    if let Some(crate::app::Modal::FileInfo(info)) = app.modal.as_mut() {
                        info.top = 0;
                        let undo = info
                            .details
                            .as_ref()
                            .unwrap()
                            .fields
                            .iter()
                            .position(|f| f.en == "Undo / Redo steps")
                            .unwrap();
                        info.top = undo;
                    }
                    terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                    let text = screen(&terminal).join("\n");
                    let undo = if locale == crate::i18n::Locale::En {
                        "Undo / Redo steps"
                    } else {
                        "Số bước Hoàn tác / Làm lại"
                    };
                    assert!(text.contains(undo), "{locale:?} {size:?}:\n{text}");
                }
            }
        }
    }

    #[test]
    fn header_fits_the_version_beside_main_actions() {
        for (locale, full, compact) in [
            (
                crate::i18n::Locale::En,
                [
                    "Open file ^O",
                    "Find/Replace ^F",
                    "Review F8",
                    "Settings F9",
                    "Info F10",
                ],
                ["Open ^O", "Find ^F", "View F8", "Settings F9", "Info F10"],
            ),
            (
                crate::i18n::Locale::Vi,
                [
                    "Mở file ^O",
                    "Tìm/Thay ^F",
                    "Xem trước F8",
                    "Thiết lập F9",
                    "Chi tiết F10",
                ],
                ["Mở ^O", "Tìm ^F", "Xem F8", "Thiết lập F9", "Chi tiết F10"],
            ),
        ] {
            let mut app = App::new(
                vec![],
                false,
                Config {
                    language: locale,
                    ..Config::default()
                },
            );
            let title = concat!("Guinea Note v", env!("CARGO_PKG_VERSION"));
            for (width, labels) in [(120, full), (80, compact)] {
                let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let rows = screen(&terminal);
                let header = &rows[0];
                assert!(
                    header.ends_with(&format!("{title} ")),
                    "{locale:?}: {header}"
                );
                assert!(!rows[1].contains("Guinea Note"));
                for label in labels {
                    assert!(header.contains(label), "{locale:?}: {header}");
                }
            }
            let mut terminal = Terminal::new(TestBackend::new(30, 9)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let rows = screen(&terminal);
            assert!(!rows[0].contains("Guinea Note") && rows[0].contains("^O"));
        }
    }

    #[test]
    fn data_review_colours_keys_and_shows_errors_in_context() {
        use crate::i18n::Locale;
        for locale in [Locale::En, Locale::Vi] {
            let en = locale == Locale::En;
            for (width, height) in [(80, 24), (40, 12), (30, 9)] {
                // Valid YAML: keys in the key colour, values typed.
                let mut app = review_grid_app(locale, "tên: Việt\nport: 8080\n", "a.yaml");
                app.config.ansi_colors = false;
                app.config.no_color = false;
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                settle_review(&mut app, &mut terminal);
                let theme = crate::theme::Theme::new(app.config.basic_colors);
                let buffer = terminal.backend().buffer();
                let coloured = |symbol: &str, colour| {
                    buffer
                        .content
                        .iter()
                        .any(|cell| cell.symbol() == symbol && cell.fg == colour)
                };
                // Smaller sizes only show the review header rows.
                if height >= 24 {
                    assert!(coloured("p", theme.key), "{}", screen(&terminal).join("\n"));
                    assert!(coloured("8", theme.warm));
                    assert!(coloured("V", theme.accent));
                    // 16-colour terminals keep keys apart from values too.
                    app.config.ansi_colors = true;
                    terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                    let buffer = terminal.backend().buffer();
                    let ansi = |symbol: &str, colour| {
                        buffer
                            .content
                            .iter()
                            .any(|cell| cell.symbol() == symbol && cell.fg == colour)
                    };
                    assert!(ansi("p", ratatui::style::Color::LightCyan));
                    assert!(ansi("V", ratatui::style::Color::LightGreen));
                }
                // Invalid TOML: message, location and the marked source line.
                let mut app = review_grid_app(locale, "[a]\nx = 1\ny = \nz = 2\n", "bad.toml");
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                settle_review(&mut app, &mut terminal);
                let text = screen(&terminal).join("\n");
                assert!(!text.contains('\u{1b}'));
                if width >= 40 {
                    assert!(app.tabs[app.active].review.error());
                    assert!(text.contains("⚠ TOML"), "{text}");
                }
                if height >= 24 {
                    assert!(
                        text.contains(if en {
                            "Line 3, column 5"
                        } else {
                            "Dòng 3, cột 5"
                        }),
                        "{text}"
                    );
                    assert!(text.contains("▶ 3 │ y ="), "{text}");
                }
            }
        }
    }

    #[test]
    fn find_hints_keep_escape_and_review_cards_are_padded_at_80_columns() {
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            let en = locale == crate::i18n::Locale::En;
            let mut app = App::new(
                vec![],
                false,
                Config {
                    language: locale,
                    ..Config::default()
                },
            );
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            app.command("find");
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let text = screen(&terminal).join(
                "
",
            );
            assert!(
                text.contains(if en { "Esc Close" } else { "Esc Đóng" }),
                "{text}"
            );
            // No replacement preview before there is a query.
            assert!(
                !text.contains(if en {
                    "(empty: delete)"
                } else {
                    "(trống: xóa)"
                }),
                "{text}"
            );
            app.modal = None;
            app.command("preview");
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let text = screen(&terminal).join(
                "
",
            );
            let description = if en {
                "│ Source + review"
            } else {
                "│ Nguồn + bản xem"
            };
            assert!(text.contains(description), "{text}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn open_file_dialog_shows_folders_without_the_verbatim_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(vec![], false, Config::default());
        app.root = dir.path().canonicalize().unwrap();
        assert!(app.root.to_string_lossy().starts_with(r"\\?\"));
        app.command("open");
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let text = screen(&terminal).join("\n");
        assert!(!text.contains(r"\\?\"), "{text}");
        // The folder shows as a path to read (`C: › Users › … › folder`),
        // ending in the folder itself.
        let folder = app.root.file_name().unwrap().to_string_lossy().into_owned();
        assert!(text.contains(&format!("› {folder}")), "{text}");
    }

    #[test]
    fn keyboard_guide_scrolls_to_the_last_line_in_a_small_terminal() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            let mut app = App::new(
                vec![],
                false,
                Config {
                    language: locale,
                    ..Config::default()
                },
            );
            let mut terminal = Terminal::new(TestBackend::new(30, 9)).unwrap();
            app.command("help");
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            assert!(app.help_rows > app.help_height);
            app.handle(Event::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let content = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(content.contains(if locale == crate::i18n::Locale::En {
                "recovery"
            } else {
                "nháp"
            }));
            assert!(app.help_scroll > 0);
            app.handle(Event::Key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)));
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            assert_eq!(app.help_scroll, 0);
        }
    }
    #[test]
    fn caret_stays_visible_while_a_save_runs_and_typing_is_allowed() {
        use crossterm::event::Event;
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(vec![], false, Config::default());
        app.tabs[0].document.insert("draft").unwrap();
        app.tabs[0].document.path = Some(dir.path().join("note.txt"));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let before = terminal.get_cursor_position().unwrap();
        // The save is announced but its worker has not started: edits continue.
        app.command("save");
        assert!(app.busy());
        app.handle(Event::Paste("xy".into()));
        assert_eq!(app.document().text(), "draftxy");
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let after = terminal.get_cursor_position().unwrap();
        assert_eq!(
            (after.x, after.y),
            (before.x + 2, before.y),
            "the caret must follow typing during a save"
        );
    }

    #[test]
    fn split_without_room_for_two_panes_is_read_only_until_it_fits_again() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        let screen = |terminal: &Terminal<TestBackend>| {
            terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        let mut app = App::new(vec![], false, Config::default());
        app.tabs[0].document.insert("# Title").unwrap();
        app.tabs[0].document.path = Some("note.md".into());
        app.command("split");
        // Before the first frame the layout is unknown: split stays editable.
        app.handle(Event::Paste("!".into()));
        assert_eq!(app.document().text(), "# Title!");
        let mut terminal = Terminal::new(TestBackend::new(70, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.hits.editor_text.is_empty() && !app.hits.review.is_empty());
        app.handle(Event::Paste("blind".into()));
        app.handle(key(KeyCode::Char('x')));
        app.handle(key(KeyCode::Backspace));
        app.handle(key(KeyCode::Enter));
        app.command("undo");
        assert_eq!(
            app.document().text(),
            "# Title!",
            "typing must not edit a source that is not on screen"
        );
        assert!(app.message.contains("read-only"), "{}", app.message);
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(screen(&terminal).contains(" REVIEW "));
        assert!(!screen(&terminal).contains(" EDIT "));
        // The hint on screen says Esc returns to the source; it must.
        app.handle(key(KeyCode::Esc));
        assert_eq!(app.tabs[0].review.mode, crate::review::ViewMode::Source);
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        app.handle(Event::Paste("?".into()));
        assert_eq!(app.document().text(), "# Title!?");
        // With room for both panes, split is an editor again.
        app.command("split");
        terminal.backend_mut().resize(120, 30);
        terminal.autoresize().unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(!app.hits.editor_text.is_empty() && !app.hits.review.is_empty());
        app.handle(Event::Paste(" ok".into()));
        assert_eq!(app.document().text(), "# Title!? ok");
        assert!(screen(&terminal).contains(" EDIT "));
    }

    #[test]
    fn ansi_palette_project_and_command_dialogs_fit_small_viewports() {
        for size in [(80, 24), (40, 12), (30, 9)] {
            let mut app = App::new(
                vec![],
                false,
                Config {
                    ansi_colors: true,
                    no_color: false,
                    ..Config::default()
                },
            );
            app.tabs[0].document.insert("text").unwrap();
            let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
            for command in ["open-path", "save-as", "goto", "help"] {
                app.command(command);
                terminal.draw(|f| draw(f, &mut app)).unwrap();
                for cell in terminal.backend().buffer().content() {
                    assert!(!matches!(
                        cell.fg,
                        ratatui::style::Color::Rgb(..) | ratatui::style::Color::Indexed(_)
                    ));
                    assert!(!matches!(
                        cell.bg,
                        ratatui::style::Color::Rgb(..) | ratatui::style::Color::Indexed(_)
                    ));
                }
            }
            app.modal = None;
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let normal = app.hits.editor_text.height;
            app.command("focus-mode");
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            assert!(app.hits.editor_text.height >= normal);
        }
    }
    #[test]
    fn clipped_syntax_uses_real_string_context_and_falls_back_when_unknown() {
        let document = guinea_core::Document::from_text("let value = \"true + 42\";");
        let window = document.line_window(0, 13, 8, 4).unwrap();
        let result = source_highlights(
            &document,
            0,
            &window,
            guinea_syntax::Language::Rust,
            Default::default(),
            0,
            &mut None,
        )
        .unwrap();
        assert!(!result.spans.is_empty());
        assert!(result.spans.iter().all(|s| s.kind == TokenKind::String));
        let document = guinea_core::Document::from_text(&format!("{}true", " ".repeat(17000)));
        let window = document.line_window(0, 17000, 4, 4).unwrap();
        assert!(
            source_highlights(
                &document,
                0,
                &window,
                guinea_syntax::Language::Rust,
                Default::default(),
                0,
                &mut None,
            )
            .is_none()
        );
    }

    #[test]
    fn wrapped_rows_of_one_line_share_one_lex_and_follow_edits() {
        let text = format!("let s = \"{}\"; let n = 42;\nnext", "a".repeat(100));
        let mut document = guinea_core::Document::from_text(&text);
        let rust = guinea_syntax::Language::Rust;
        let mut cache = None;
        let row = |document: &guinea_core::Document, start, cache: &mut _| {
            let window = document.line_window(0, start, 30, 4).unwrap();
            source_highlights(
                document,
                0,
                &window,
                rust,
                Default::default(),
                usize::MAX,
                cache,
            )
            .unwrap()
        };
        let inside = row(&document, 30, &mut cache);
        assert!(inside.spans.iter().all(|s| s.kind == TokenKind::String));
        let lexed = cache.as_ref().map(|c: &LineHighlights| c.end);
        // The last row reuses the lex made for the first one.
        let last = row(&document, 100, &mut cache);
        assert_eq!(cache.as_ref().map(|c| c.end), lexed);
        assert!(last.spans.iter().any(|s| s.kind == TokenKind::Number));
        assert_eq!(
            last.spans,
            source_highlights(
                &document,
                0,
                &document.line_window(0, 100, 30, 4).unwrap(),
                rust,
                Default::default(),
                0,
                &mut None,
            )
            .unwrap()
            .spans
        );
        // An edit changes the revision, so the next row lexes again.
        document.insert("x").unwrap();
        let after = row(&document, 100, &mut cache);
        assert_eq!(after.revision, document.revision());
    }

    #[test]
    fn command_palette_descriptions_start_in_one_column() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            let mut app = App::new(
                vec![],
                false,
                Config {
                    language: locale,
                    ..Config::default()
                },
            );
            app.command("commands");
            for ch in "lines".chars() {
                app.handle(Event::Key(KeyEvent::new(
                    KeyCode::Char(ch),
                    KeyModifiers::NONE,
                )));
            }
            let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let rows = app.hits.commands.clone();
            assert!(rows.len() > 3, "{locale:?}: {} rows", rows.len());
            assert!(rows.iter().any(|(_, id)| id.len() > 16));
            let starts: Vec<u16> = rows
                .iter()
                .map(|(rect, id)| {
                    let buffer = terminal.backend().buffer();
                    (rect.x + id.len() as u16..rect.right())
                        .find(|&x| buffer[(x, rect.y)].symbol() != " ")
                        .unwrap()
                })
                .collect();
            assert!(
                starts.windows(2).all(|w| w[0] == w[1]),
                "{locale:?}: {starts:?}"
            );
            // A long description is shortened rather than losing its key.
            let Some((rect, _)) = rows.iter().find(|(_, id)| *id == "word-wrap") else {
                assert_eq!(locale, crate::i18n::Locale::Vi, "word-wrap matches lines");
                continue;
            };
            let text: String = (rect.x..rect.right())
                .map(|x| {
                    terminal.backend().buffer()[(x, rect.y)]
                        .symbol()
                        .to_string()
                })
                .collect();
            assert!(text.trim_end().ends_with("Alt+Z"), "{locale:?}: {text}");
        }
    }

    #[test]
    fn monochrome_resets_colors_in_source_and_dialog_cells() {
        let mut app = App::new(
            vec![],
            false,
            Config {
                no_color: true,
                ..Config::default()
            },
        );
        app.tabs[0].document.insert("let value = 42;").unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
        for settings in [false, true] {
            if settings {
                app.command("settings");
            }
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            for cell in terminal.backend().buffer().content() {
                assert_eq!(cell.fg, ratatui::style::Color::Reset);
                assert_eq!(cell.bg, ratatui::style::Color::Reset);
            }
        }
    }

    fn mouse_event(
        kind: crossterm::event::MouseEventKind,
        x: u16,
        y: u16,
    ) -> crossterm::event::Event {
        crossterm::event::Event::Mouse(crossterm::event::MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        })
    }
    #[test]
    fn confirmation_buttons_cancel_by_default_and_close_the_clicked_inactive_tab() {
        use crossterm::event::{
            Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind,
        };
        let mut app = App::new(vec![], false, Config::default());
        app.tabs[0].document.path = Some("alpha.txt".into());
        app.tabs[0].document.insert("draft").unwrap();
        app.command("new");
        app.tabs[1].document.path = Some("beta.json".into());
        let active = app.document().id;
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        for discard in [false, true] {
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let rect = app.hits.tabs.iter().find(|(_, i)| *i == 0).unwrap().0;
            app.handle(mouse_event(
                MouseEventKind::Down(MouseButton::Middle),
                rect.x + 2,
                rect.y,
            ));
            assert!(matches!(
                app.modal,
                Some(crate::app::Modal::Confirm { selected: 0, .. })
            ));
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let accept = app
                .hits
                .modal_actions
                .iter()
                .find(|(_, a)| *a == "confirm-accept")
                .unwrap()
                .0;
            let outside = app
                .hits
                .actions
                .iter()
                .find(|(_, a)| *a == "new")
                .unwrap()
                .0;
            app.handle(mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                outside.x,
                outside.y,
            ));
            assert_eq!(
                app.tabs.len(),
                2,
                "Dialog must block clicks on the workspace"
            );
            if discard {
                app.handle(mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    accept.x + 1,
                    accept.y + 1,
                ));
            } else {
                // Save is focused (Enter would save); Esc keeps the tab.
                app.handle(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
            }
            assert!(app.modal.is_none());
            assert_eq!(app.document().id, active);
            assert_eq!(app.tabs.len(), if discard { 1 } else { 2 });
        }
    }
    #[test]
    fn mouse_drag_selects_whole_unicode_clusters_and_wheel_preserves_caret() {
        use crossterm::event::{
            Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind,
        };
        let mut app = App::new(vec![], false, Config::default());
        app.tabs[0]
            .document
            .insert(&format!(
                "a界e\u{301}👩‍💻z\n{}",
                (1..80).map(|n| format!("line{n}\n")).collect::<String>()
            ))
            .unwrap();
        app.tabs[0].document.select(0, 0).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let rect = app.hits.editor_text;
        app.handle(mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            rect.x + 1,
            rect.y,
        ));
        app.handle(mouse_event(
            MouseEventKind::Drag(MouseButton::Left),
            rect.x + 7,
            rect.y,
        ));
        app.handle(mouse_event(
            MouseEventKind::Up(MouseButton::Left),
            rect.x + 7,
            rect.y,
        ));
        assert_eq!(app.document().selected_text(), "界e\u{301}👩‍💻z");
        let cursor = app.document().cursor();
        app.handle(mouse_event(MouseEventKind::ScrollDown, rect.x + 3, rect.y));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        assert_eq!(app.tabs[0].top, 3);
        assert_eq!(app.document().cursor(), cursor);
        app.handle(Event::Key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        assert_eq!(app.tabs[0].top, 0);
        let nav = app
            .hits
            .actions
            .iter()
            .find(|(_, a)| *a == "tabs")
            .unwrap()
            .0;
        // Tab controls live in the top header row above the dedicated full-width tab strip.
        assert!(
            app.hits
                .tabs
                .iter()
                .all(|(r, _)| r.y > nav.y && !r.intersects(nav))
        );
        let status = terminal.backend().buffer();
        let row = (0..status.area.height)
            .find(|&y| {
                (0..status.area.width)
                    .map(|x| status[(x, y)].symbol())
                    .collect::<String>()
                    .contains("Ln 1, Col")
            })
            .unwrap();
        let utf8 = (0..status.area.width)
            .find(|&x| status[(x, row)].symbol() == "U")
            .unwrap();
        assert!(
            utf8 > status.area.width / 2,
            "Encoding belongs to the right status group"
        );
    }
    #[test]
    fn small_dialog_buttons_stay_inside_and_tabs_require_a_real_double_click() {
        use crossterm::event::{MouseButton, MouseEventKind};
        for command in [
            "settings", "preview", "open", "tabs", "info", "save-as", "help", "close",
        ] {
            let mut app = App::new(vec![], false, Config::default());
            app.tabs[0].document.insert("draft").unwrap();
            app.command(command);
            let mut terminal = Terminal::new(TestBackend::new(30, 9)).unwrap();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            for (r, _) in &app.hits.modal_actions {
                assert!(
                    r.x >= app.hits.modal.x
                        && r.right() <= app.hits.modal.right()
                        && r.y >= app.hits.modal.y
                        && r.bottom() <= app.hits.modal.bottom(),
                    "{command}: button {r:?} outside {:?}",
                    app.hits.modal
                );
            }
        }
        let mut app = App::new(vec![], false, Config::default());
        app.command("new");
        app.command("tabs");
        let mut terminal = Terminal::new(TestBackend::new(110, 32)).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let list = match &app.modal {
            Some(crate::app::Modal::Tabs(m)) => m.list,
            _ => unreachable!(),
        };
        app.handle(mouse_event(MouseEventKind::ScrollDown, 0, 0));
        app.handle(mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            list.x + 2,
            list.y + 4,
        ));
        assert!(matches!(&app.modal,Some(crate::app::Modal::Tabs(m)) if m.selected==1));
        app.handle(mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            list.x + 2,
            list.y,
        ));
        assert!(app.modal.is_some());
        app.handle(mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            list.x + 2,
            list.y,
        ));
        assert!(app.modal.is_none());
        assert_eq!(app.active, 0);
    }
    #[test]
    fn ai_context_and_manager_details_follow_linked_review_and_locale() {
        let mut app = App::new(vec![], false, Config::default());
        app.tabs[0].document.insert("{\"name\":\"Việt\"}").unwrap();
        app.tabs[0].document.path = Some("data.json".into());
        app.tabs[0].ai_action = Some("analyze".into());
        app.tabs[0].document.readonly = true;
        app.command("review-tab");
        let mut terminal = Terminal::new(TestBackend::new(148, 42)).unwrap();
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            app.config.language = locale;
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let screen = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>();
            assert!(screen.contains(if locale == crate::i18n::Locale::En {
                "AI · Analyzing"
            } else {
                "AI · Đang phân tích"
            }));
            assert!(screen.contains(if locale == crate::i18n::Locale::En {
                "AI · READ ONLY"
            } else {
                "AI · CHỈ ĐỌC"
            }));
            assert!(
                app.hits.tab_closes.is_empty(),
                "Leased tabs must not expose an enabled close target"
            );
            app.command("tabs");
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let screen = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>();
            assert!(screen.contains("JSON · 17 B"));
            assert!(screen.contains(if locale == crate::i18n::Locale::En {
                "Other tabs remain editable"
            } else {
                "Các thẻ khác vẫn chỉnh sửa được"
            }));
            app.handle(crossterm::event::Event::Key(
                crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Esc,
                    crossterm::event::KeyModifiers::NONE,
                ),
            ));
        }
    }
    #[test]
    fn new_dialogs_are_visible_and_safe_when_resized() {
        let mut app = App::new(vec![], false, Config::default());
        for command in ["settings", "preview", "info", "open", "tabs"] {
            app.command(command);
            let mut terminal = Terminal::new(TestBackend::new(110, 32)).unwrap();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            for (width, height) in [(50, 14), (30, 9), (110, 32)] {
                terminal.backend_mut().resize(width, height);
                terminal.autoresize().unwrap();
                terminal.draw(|f| draw(f, &mut app)).unwrap();
            }
            assert!(app.modal.is_some());
        }
    }
    use crate::config::Config;
    use guinea_syntax::{BasicSyntax, Language, SyntaxProvider};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn overflowing_tabs_keep_count_active_and_close_hit_regions_correct() {
        use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut app = App::new(vec![], false, Config::default());
        for index in 0..25 {
            app.tabs[app.active].document.path =
                Some(format!("directory-{index}/same-long-name.md").into());
            app.command("new");
        }
        let mut terminal = Terminal::new(TestBackend::new(110, 30)).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        assert!(
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>()
                .contains("Tabs 26/26")
        );
        assert!(app.hits.tabs.iter().any(|(_, index)| *index == app.active));
        assert!(app.hits.tabs.len() < app.tabs.len());
        let active_id = app.document().id;
        let (rect, index) = app
            .hits
            .tab_closes
            .iter()
            .find(|(_, i)| *i != app.active)
            .copied()
            .unwrap();
        let closed_id = app.tabs[index].document.id;
        app.handle(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.document().id, active_id);
        assert!(!app.tabs.iter().any(|t| t.document.id == closed_id));
        for locale in [crate::i18n::Locale::Vi, crate::i18n::Locale::En] {
            app.config.language = locale;
            for (width, height) in [(30, 9), (50, 14), (110, 30)] {
                terminal.backend_mut().resize(width, height);
                terminal.autoresize().unwrap();
                terminal.draw(|f| draw(f, &mut app)).unwrap();
                assert!(app.hits.actions.iter().any(|(_, action)| *action == "tabs"));
            }
        }
    }

    #[test]
    fn main_menu_is_separated_from_tab_management_and_click_regions() {
        use crate::i18n::Locale;
        for locale in [Locale::En, Locale::Vi] {
            for welcome in [true, false] {
                for (width, height) in [(30, 9), (40, 12), (60, 14), (80, 24), (148, 42)] {
                    let mut app = App::new(vec![], false, Config::default());
                    app.config.language = locale;
                    if !welcome {
                        app.tabs[0].document.path = Some("note.rs".into());
                    }
                    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                    terminal.draw(|f| draw(f, &mut app)).unwrap();
                    let menu = app
                        .hits
                        .actions
                        .iter()
                        .find(|(_, a)| *a == "open")
                        .unwrap()
                        .0;
                    let controls = app
                        .hits
                        .actions
                        .iter()
                        .find(|(_, a)| *a == "new")
                        .unwrap()
                        .0;
                    assert!(!menu.intersects(controls));
                    assert_eq!(menu.y, 0);
                    assert_eq!(menu.height, 1);
                    let separate_controls = height >= 16 || (welcome && height >= 14);
                    // From 20 rows a blank spacer keeps the two menus apart.
                    let spacer = u16::from(height >= 20);
                    let divider_y = menu.bottom() + u16::from(separate_controls) + spacer;
                    for x in 0..width {
                        assert_eq!(terminal.backend().buffer()[(x, divider_y)].symbol(), "─");
                    }
                    // A separate controls row leaves the entire strip for open tabs.
                    if separate_controls {
                        assert_eq!(controls.y, menu.bottom() + spacer, "{width}x{height}");
                        if spacer == 1 {
                            for x in 0..width {
                                assert_eq!(
                                    terminal.backend().buffer()[(x, menu.bottom())].symbol(),
                                    " ",
                                    "{width}x{height}: the spacer row stays blank"
                                );
                            }
                        }
                        for (r, _) in &app.hits.tabs {
                            assert_eq!(r.y, divider_y + 1, "{width}x{height}");
                        }
                    } else {
                        assert_eq!(controls.y, divider_y + 1, "{width}x{height}");
                        for (r, _) in &app.hits.tabs {
                            assert_eq!(r.y, controls.y);
                            assert!(r.right() <= controls.x, "{width}x{height}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn tabs_keep_neighbors_and_active_file_visible() {
        let mut app = App::new(vec![], false, Config::default());
        app.tabs[0].document.path = Some("README.md".into());
        app.command("new");
        app.tabs[1].document.path = Some("main.rs".into());
        let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(
            app.hits
                .tabs
                .iter()
                .map(|(_, index)| *index)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        terminal.backend_mut().resize(50, 10);
        terminal.autoresize().unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.hits.editor.width > 20);
    }

    #[test]
    fn status_keeps_global_cancellation_feedback_visible() {
        let mut app = App::new(vec![], false, Config::default());
        app.message = "Cancelled".into();
        let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(screen.contains("Cancelled"));
    }

    #[test]
    fn syntax_prefix_stops_at_viewport_without_splitting_graphemes() {
        let text = format!("let 界\t👩‍💻{}", "x".repeat(1024 * 1024));
        assert_eq!(prefix_through_cell(&text, 5, 4), "let 界");
        assert_eq!(prefix_through_cell(&text, 9, 4), "let 界\t👩‍💻");
        assert!(prefix_through_cell(&text, 80, 4).len() < 100);
        let prefix = prefix_through_cell("let s = \"// remains a string\"; // comment", 18, 4);
        let spans = BasicSyntax.highlight_line(Language::Rust, prefix, 0).spans;
        assert!(spans.iter().any(|span| span.kind == TokenKind::String));
        assert!(!spans.iter().any(|span| span.kind == TokenKind::Comment));
    }

    #[test]
    fn cell_clipping_never_splits_wide_cluster_or_emits_controls() {
        let line = visible_line("界👩‍💻\t\u{1b}", 0, 0..0, 1, 7, 4);
        let text = line
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>();
        assert_eq!(text, " 👩‍💻    ");
        let line = visible_line("\u{1b}", 0, 0..0, 0, 10, 4);
        assert_eq!(line.spans[0].content, "�");
    }

    #[test]
    fn renders_unicode_viewport_and_handles_tiny_resize() {
        let mut app = App::new(vec![], false, Config::default());
        app.handle(crossterm::event::Event::Paste(
            "Việt 👩‍💻\t界\nsecond line".into(),
        ));
        app.tabs[0].document.path = Some(std::path::PathBuf::from(
            "long directory name/longer directory name/visible-position.txt",
        ));
        let mut terminal = Terminal::new(TestBackend::new(60, 10)).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let screen = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert!(screen.contains("UTF-8"));
        assert!(screen.contains("Ln 2, Col"));
        assert!(screen.contains("second line"));
        terminal.backend_mut().resize(2, 1);
        terminal.autoresize().unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
    }

    #[test]
    fn up_down_wait_for_the_long_line_index_and_keep_input_order() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let unit = "Việt e\u{301} 界 👩‍💻 ";
        let long = unit.repeat(2 * 1024 * 1024 / unit.len());
        let text = format!("{long}\nshort\nlast");
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        let mut app = App::new(
            vec![],
            false,
            Config {
                mouse: false,
                ..Config::default()
            },
        );
        app.tabs[0].document = guinea_core::Document::from_text(&text);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        app.handle(key(KeyCode::End));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.caret_layout_pending() && app.layout.busy());
        let end = app.document().cursor();
        // Down waits for the index instead of counting the line now.
        app.handle(key(KeyCode::Down));
        app.handle(key(KeyCode::Down));
        assert_eq!(app.document().cursor(), end, "queued, not applied yet");
        assert_eq!(app.message, "Indexing the long line… the caret follows");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.document().cursor() == end {
            assert!(
                std::time::Instant::now() < deadline,
                "queued moves never applied"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.poll_jobs();
        }
        assert_eq!(app.document().position(), (2, 4), "two lines down, clamped");
        // Another key before the index lands applies queued moves first.
        app.handle(key(KeyCode::Up));
        app.handle(key(KeyCode::Up));
        assert_eq!(app.document().cursor_line(), 0);
        let mut app2 = App::new(vec![], false, Config::default());
        app2.tabs[0].document = guinea_core::Document::from_text(&text);
        terminal.draw(|frame| draw(frame, &mut app2)).unwrap();
        app2.handle(key(KeyCode::End));
        terminal.draw(|frame| draw(frame, &mut app2)).unwrap();
        app2.handle(key(KeyCode::Down));
        app2.handle(Event::Paste("X".into()));
        assert_eq!(
            app2.document().cursor_line(),
            1,
            "Down applied before the paste"
        );
        assert!(app2.document().text().ends_with("\nshortX\nlast"));
    }

    #[test]
    fn first_end_on_unindexed_long_line_renders_without_blocking_then_settles() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let unit = "Việt e\u{301} 界 👩‍💻 ";
        let text = unit.repeat(2 * 1024 * 1024 / unit.len());
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            let mut app = App::new(
                vec![],
                false,
                Config {
                    language: locale,
                    mouse: false,
                    ..Config::default()
                },
            );
            app.tabs[0].document = guinea_core::Document::from_text(&text);
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            app.handle(Event::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
            assert!(app.caret_layout_pending());
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            assert!(app.layout.busy(), "End must index on the layout worker");
            let screen = |terminal: &Terminal<TestBackend>| {
                terminal
                    .backend()
                    .buffer()
                    .content()
                    .iter()
                    .map(|cell| cell.symbol())
                    .collect::<String>()
            };
            let pending = screen(&terminal);
            assert!(pending.contains(if locale == crate::i18n::Locale::En {
                "Col …"
            } else {
                "Cột …"
            }));
            assert!(pending.contains("界"), "caret window shows nearby text");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while app.layout.busy() {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
                app.poll_jobs();
            }
            assert!(!app.caret_layout_pending());
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let expected = app.document().position().1 + 1;
            assert_eq!(expected, text.graphemes(true).count() + 1);
            let settled = screen(&terminal);
            assert!(
                settled.contains(&format!("{expected} ")),
                "exact column after indexing"
            );
        }
    }

    /// Every clickable region must run something real: main-window actions
    /// are commands the dispatcher knows, dialog actions are handled by the
    /// dialog mouse code, and F2 rows are keymap commands. Checked at the
    /// supported sizes, in both languages, for welcome/editor/focus states
    /// and with every dialog open.
    #[test]
    fn every_clickable_region_maps_to_a_handled_action() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let mouse_code = concat!(include_str!("mouse_app.rs"), include_str!("search_app.rs"));
        let mut main_actions = std::collections::BTreeSet::new();
        let mut modal_actions = std::collections::BTreeSet::new();
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            for size in [(30, 9), (56, 20), (80, 24), (100, 28), (148, 42)] {
                for state in 0..3 {
                    let mut app = App::new(
                        vec![],
                        false,
                        Config {
                            language: locale,
                            ..Config::default()
                        },
                    );
                    if state > 0 {
                        app.handle(Event::Paste("Việt e\u{301} 👩‍💻\nline two".into()));
                        app.command("new");
                    }
                    if state == 2 {
                        app.command("focus-mode");
                    }
                    let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                    terminal.draw(|f| draw(f, &mut app)).unwrap();
                    main_actions.extend(app.hits.actions.iter().map(|(_, id)| *id));
                    for open in [
                        "find",
                        "tabs",
                        "settings",
                        "preview",
                        "help",
                        "open",
                        "goto",
                        "file-info",
                        "commands",
                        "quit",
                    ] {
                        app.modal = None;
                        app.command(open);
                        terminal.draw(|f| draw(f, &mut app)).unwrap();
                        modal_actions.extend(app.hits.modal_actions.iter().map(|(_, id)| *id));
                        for (_, id) in &app.hits.commands {
                            assert!(crate::commands::find(id).is_some(), "F2 row {id}");
                        }
                    }
                    app.handle(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
                }
            }
        }
        assert!(main_actions.contains("open") && main_actions.contains("tabs"));
        for id in &main_actions {
            let mut app = App::new(vec![], false, Config::default());
            app.command(id);
            assert!(
                !app.message.contains("Unknown command"),
                "main-window button {id} runs no command"
            );
        }
        assert!(
            modal_actions.contains("cancel") && modal_actions.contains("search-query"),
            "{modal_actions:?} {main_actions:?}"
        );
        for id in &modal_actions {
            assert!(
                mouse_code.contains(&format!("\"{id}\"")),
                "dialog button {id} has no mouse handler"
            );
        }
    }

    #[test]
    fn mark_all_matches_are_painted_in_visible_lines() {
        use crossterm::event::Event;
        use ratatui::style::Modifier;
        let config = Config {
            ansi_colors: false,
            no_color: false,
            ..Config::default()
        };
        let mut app = App::new(vec![], false, config);
        app.handle(Event::Paste("x Việt y\nviệt Việt\n".into()));
        let active = app.active;
        let _ = app.tabs[active].document.select(2, 6);
        app.command("mark-all");
        // Move the caret away so the selection paint does not hide the mark.
        let _ = app.tabs[active].document.select(0, 0);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let editor = app.hits.editor_text;
        let reversed = |x: u16, y: u16| {
            terminal.backend().buffer()[(editor.x + x, editor.y + y)]
                .modifier
                .contains(Modifier::REVERSED)
        };
        assert!(reversed(2, 0) && reversed(5, 0), "first “Việt”");
        assert!(!reversed(0, 0) && !reversed(6, 0));
        assert!(!reversed(0, 1), "case-sensitive: “việt” is not marked");
        assert!(reversed(5, 1) && reversed(8, 1));
        app.command("mark-clear");
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let reversed = |x: u16, y: u16| {
            terminal.backend().buffer()[(editor.x + x, editor.y + y)]
                .modifier
                .contains(Modifier::REVERSED)
        };
        assert!(!reversed(2, 0));
    }

    #[test]
    fn find_in_files_dialog_fits_every_size_in_both_languages() {
        for language in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            for (w, h) in [(30, 9), (50, 14), (80, 24), (120, 32)] {
                let config = Config {
                    language,
                    ..Config::default()
                };
                let mut app = App::new(vec![], false, config);
                app.command("find-in-files");
                app.handle(crossterm::event::Event::Paste("needle".into()));
                let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
                terminal.draw(|f| draw(f, &mut app)).unwrap();
                let text = screen(&terminal).join("\n");
                if std::env::var_os("FIND_PREVIEW").is_some() {
                    println!("{w}x{h} {language:?}\n{text}\n");
                }
                assert!(text.contains("needle"), "{w}x{h} query visible\n{text}");
                let title = if language == crate::i18n::Locale::Vi {
                    "TÌM TRONG NHIỀU FILE"
                } else {
                    "FIND IN FILES"
                };
                if w >= 50 {
                    assert!(text.contains(title), "{w}x{h}\n{text}");
                    let button = if language == crate::i18n::Locale::Vi {
                        "Tìm tất cả"
                    } else {
                        "Find All"
                    };
                    assert!(text.contains(button), "{w}x{h}\n{text}");
                }
                assert!(app.hits.modal_actions.iter().any(|(_, a)| *a == "files-go"));
            }
        }
    }

    #[test]
    fn change_history_marks_unsaved_and_saved_lines_in_both_languages() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        for language in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            let config = Config {
                ansi_colors: false,
                no_color: false,
                language,
                ..Config::default()
            };
            let mut app = App::new(vec![], false, config);
            app.handle(Event::Paste("một\nhai\nba".into()));
            let mut terminal = Terminal::new(TestBackend::new(60, 14)).unwrap();
            let marker = |terminal: &Terminal<TestBackend>, app: &App, line: u16| {
                let editor = app.hits.editor_text;
                let cell = &terminal.backend().buffer()[(editor.x - 2, editor.y + line)];
                (cell.symbol().to_string(), cell.fg)
            };
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let theme = crate::theme::Theme::new(app.config.basic_colors);
            // Typed into an untitled tab: every line differs from the disk.
            assert_eq!(marker(&terminal, &app, 0), ("▌".into(), theme.warm));
            // After a save the lines are changed since opening, but saved.
            let active = app.active;
            app.tabs[active].document.mark_saved();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            assert_eq!(marker(&terminal, &app, 2), ("┃".into(), theme.accent));
            // Typing on line 2 makes only that line unsaved again.
            app.handle(Event::Key(KeyEvent::new(
                KeyCode::Char('x'),
                KeyModifiers::NONE,
            )));
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            assert_eq!(marker(&terminal, &app, 2).0, "▌");
            assert_eq!(marker(&terminal, &app, 0).0, "┃");
            // F2 change-prev jumps to the previous changed block.
            app.command("change-prev");
            assert_eq!(
                app.document().cursor_line(),
                0,
                "the block opened at line 0"
            );
            // Turned off, the separator is plain again.
            app.config.change_history = false;
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            assert_eq!(marker(&terminal, &app, 0).0, "│");
            app.command("change-next");
            assert!(app.message.contains("change_history = false"));
        }
    }

    #[test]
    fn word_completion_popup_fits_beside_the_caret_at_every_size_in_both_languages() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        for language in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            for (width, height, bottom) in [
                (30, 9, false),
                (50, 14, true),
                (80, 24, false),
                (120, 32, true),
            ] {
                let config = Config {
                    ansi_colors: false,
                    no_color: false,
                    language,
                    ..Config::default()
                };
                let mut app = App::new(vec![], false, config);
                let mut text = String::from("tiếng_việt tiếp_tục tiết_kiệm\n");
                if bottom {
                    text.push_str(&"filler\n".repeat(60));
                }
                text.push_str("ti");
                app.handle(Event::Paste(text));
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal.draw(|f| draw(f, &mut app)).unwrap();
                app.handle(Event::Key(KeyEvent::new(
                    KeyCode::Char(' '),
                    KeyModifiers::CONTROL,
                )));
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while app.completion.as_ref().is_some_and(|p| p.job.is_some()) {
                    app.poll_jobs();
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                terminal.draw(|f| draw(f, &mut app)).unwrap();
                let buffer = terminal.backend().buffer().clone();
                let body = app.hits.editor;
                let rows: Vec<String> = (0..height)
                    .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
                    .collect();
                if std::env::var_os("COMPLETE_PREVIEW").is_some() {
                    eprintln!("{language:?} {width}x{height}\n{}", rows.join("\n"));
                }
                let found = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.contains("tiếp_tục") && row.contains('│'))
                    .map(|(y, _)| y as u16)
                    .collect::<Vec<_>>();
                assert!(
                    !found.is_empty(),
                    "{language:?} {width}x{height}: popup shows"
                );
                let caret_y =
                    body.y + (app.document().cursor_line() - app.tabs[app.active].top) as u16;
                for y in found {
                    assert_ne!(y, caret_y, "the caret line stays visible");
                }
                assert!(
                    rows.iter().any(|row| row.contains("/3")),
                    "{language:?} {width}x{height}: count"
                );
                let _ = bottom;
            }
        }
    }

    #[test]
    fn compare_tab_colours_removed_added_and_changed_text_in_both_languages() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        use ratatui::style::Modifier;
        for language in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            for (width, height) in [(30, 9), (60, 16), (100, 30)] {
                let config = Config {
                    ansi_colors: false,
                    no_color: false,
                    language,
                    ..Config::default()
                };
                let mut app = App::new(vec![], false, config);
                app.handle(Event::Paste("xin chào\nthế giới\n".into()));
                app.handle(Event::Key(KeyEvent::new(
                    KeyCode::Char('n'),
                    KeyModifiers::CONTROL,
                )));
                app.handle(Event::Paste("xin chào\nViệt Nam\n".into()));
                app.command("compare-tabs");
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while app.tabs[app.active].compare.is_none() {
                    app.poll_jobs();
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal.draw(|f| draw(f, &mut app)).unwrap();
                let buffer = terminal.backend().buffer().clone();
                let theme = crate::theme::Theme::new(app.config.basic_colors);
                let text = app.hits.editor_text;
                let rows: Vec<String> = (text.y..text.bottom())
                    .map(|y| {
                        (text.x..text.right())
                            .map(|x| buffer[(x, y)].symbol())
                            .collect()
                    })
                    .collect();
                if std::env::var_os("COMPARE_PREVIEW").is_some() {
                    let all: Vec<String> = (0..height)
                        .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
                        .collect();
                    eprintln!("{language:?} {width}x{height}\n{}", all.join("\n"));
                }
                // The caret starts on the change header; the rows below it
                // are the removed and added lines (a 30×9 editor shows one row).
                if rows.len() < 3 {
                    assert!(
                        rows.iter().any(|r| r.contains("@@")),
                        "{language:?} {width}x{height}"
                    );
                    continue;
                }
                let removed = rows
                    .iter()
                    .position(|r| r.contains("− "))
                    .expect("removed row");
                let added = rows
                    .iter()
                    .position(|r| r.contains("+ "))
                    .expect("added row");
                let cell = |row: usize, needle: &str| {
                    let x = rows[row]
                        .find(needle)
                        .map(|b| rows[row][..b].chars().count())
                        .unwrap();
                    buffer[(text.x + x as u16, text.y + row as u16)].clone()
                };
                let changed = cell(removed, "−");
                assert_eq!(changed.fg, theme.danger, "{language:?} {width}x{height}");
                assert_eq!(cell(added, "+").fg, theme.accent);
                // In wide windows the changed words are visible and reversed.
                if width >= 60 {
                    let marked = cell(removed, "thế");
                    assert!(marked.modifier.contains(Modifier::REVERSED));
                    assert!(!cell(added, "+").modifier.contains(Modifier::REVERSED));
                    assert!(cell(added, "Việt").modifier.contains(Modifier::REVERSED));
                }
            }
        }
    }

    #[test]
    fn bookmarks_smart_highlight_and_brackets_are_painted() {
        use crossterm::event::{
            Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        use ratatui::style::Modifier;
        // The palette assertions below need the colour theme, whatever TERM
        // or NO_COLOR the test runs under (TERM=linux selects ANSI-16).
        let config = Config {
            ansi_colors: false,
            no_color: false,
            ..Config::default()
        };
        let mut app = App::new(vec![], false, config);
        app.handle(Event::Paste(
            "let total = f(total);\ntotal += 1;\nnext".into(),
        ));
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::F(2),
            KeyModifiers::CONTROL,
        )));
        assert!(app.document().is_bookmarked(2));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let editor = app.hits.editor_text;
        let row = |terminal: &Terminal<TestBackend>, y: u16| {
            (0..80)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(
            row(&terminal, editor.y + 2).contains('◆'),
            "bookmark gutter marker"
        );
        // Select the first "total": the other two visible ones get background fill (no underline).
        let active = app.active;
        let _ = app.tabs[active].document.select(4, 9);
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let theme = app.theme();
        let cell_bg = |terminal: &Terminal<TestBackend>, x: u16, y: u16| {
            terminal.backend().buffer()[(x, y)].bg
        };
        let underlined = |terminal: &Terminal<TestBackend>, x: u16, y: u16| {
            terminal.backend().buffer()[(x, y)]
                .modifier
                .contains(Modifier::UNDERLINED)
        };
        assert_eq!(
            cell_bg(&terminal, editor.x + 14, editor.y),
            theme.occurrence,
            "second total gets occurrence background"
        );
        assert!(
            !underlined(&terminal, editor.x + 14, editor.y),
            "second total is not underlined"
        );
        assert_eq!(
            cell_bg(&terminal, editor.x, editor.y + 1),
            theme.occurrence,
            "third total gets occurrence background"
        );
        assert_eq!(
            cell_bg(&terminal, editor.x + 4, editor.y),
            theme.line,
            "selection itself keeps selection fill"
        );
        // The caret before "(" highlights the bracket pair.
        let _ = app.tabs[active].document.select(13, 13);
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let theme = crate::theme::Theme::new(app.config.basic_colors);
        assert_eq!(
            terminal.backend().buffer()[(editor.x + 13, editor.y)].bg,
            theme.accent
        );
        assert_eq!(
            terminal.backend().buffer()[(editor.x + 19, editor.y)].bg,
            theme.accent
        );
        // Clicking the line number toggles the bookmark of that line.
        app.handle(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: editor.x - 2,
            row: editor.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(app.document().is_bookmarked(0));
        app.handle(Event::Key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT)));
        assert_eq!(app.document().cursor_line(), 2);
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::F(2),
            KeyModifiers::SHIFT,
        )));
        assert_eq!(app.document().cursor_line(), 0);
    }

    #[test]
    fn interface_draws_only_characters_of_the_default_terminal_font() {
        // No icon-font (private use area) glyphs anywhere: the terminal's
        // default font draws every character of the interface.
        let private = |text: &str| {
            text.chars()
                .any(|c| matches!(c as u32, 0xe000..=0xf8ff | 0xf0000..=0x10ffff))
        };
        for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
            let mut app = App::new(
                vec![],
                false,
                Config {
                    language: locale,
                    ..Config::default()
                },
            );
            for width in [80, 132] {
                let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let rows = screen(&terminal);
                assert!(!private(&rows.join("\n")), "{locale:?} {width}");
                let header = rows.iter().find(|row| row.contains("^O")).unwrap();
                assert!(!header.contains(['▀', '▄', '█']));
                assert!(!header.contains(['⌂', '◊', '►', '☼', '♦', '?', '»']));
                for key in ["^F", "F8", "F9", "F10"] {
                    assert!(
                        header.contains(key),
                        "{locale:?}: missing {key} in {header}"
                    );
                }
                assert!(!header.contains("F1 ") && !header.contains("F2 "));
                let shortcuts = &rows[rows.len() - 2];
                let help = format!("F1 {}", locale.tr("Help"));
                let commands = format!("F2 {}", locale.tr("Commands"));
                assert!(shortcuts.contains(&help) && shortcuts.trim_end().ends_with(&commands));
                assert!(shortcuts.find(&help).unwrap() > width as usize / 2);
                assert!(rows.last().unwrap().contains("UTF-8"));
                for command in ["tabs", "settings", "help", "open"] {
                    app.command(command);
                    terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                    let dialog = screen(&terminal).join("\n");
                    assert!(!private(&dialog), "{locale:?} {width} {command}: {dialog}");
                    app.modal = None;
                }
            }
        }
    }

    #[test]
    fn smart_highlight_paints_non_word_selection_across_themes_and_counts_occurrences() {
        for theme_name in crate::theme::ThemeName::ALL {
            let config = Config {
                theme: theme_name,
                ansi_colors: false,
                no_color: false,
                ..Config::default()
            };
            let mut app = App::new(vec![], false, config);
            app.handle(crossterm::event::Event::Paste(
                "use guinea-tui and guinea-tui again".into(),
            ));
            let active = app.active;
            let _ = app.tabs[active].document.select(4, 14);
            let mut terminal = Terminal::new(TestBackend::new(110, 24)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let theme = app.theme();
            let editor = app.hits.editor_text;
            assert_eq!(
                terminal.backend().buffer()[(editor.x + 19, editor.y)].bg,
                theme.occurrence,
                "{theme_name:?}: second literal match gets occurrence background"
            );
            assert!(
                !terminal.backend().buffer()[(editor.x + 19, editor.y)]
                    .modifier
                    .contains(Modifier::UNDERLINED),
                "{theme_name:?}: smart highlight must not underline"
            );
            assert_eq!(app.visible_occurrences, 1);
            let full = screen(&terminal).join("\n");
            assert!(
                full.contains("SEL 10 · 2×"),
                "{theme_name:?}: status bar shows match count: {full}"
            );
        }
    }

    #[test]
    fn a_growing_review_keeps_the_last_line_in_view_until_the_reader_scrolls_up() {
        let mut app = App::new(vec![], false, Config::default());
        let active = app.active;
        app.tabs[active].document = guinea_core::Document::from_text("");
        app.tabs[active].document.name_hint = Some("answer.md".into());
        app.tabs[active].review.mode = crate::review::ViewMode::Review;
        app.tabs[active].review.follow_end = true;
        let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
        let settle = |app: &mut App, terminal: &mut Terminal<TestBackend>| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                terminal.draw(|frame| draw(frame, app)).unwrap();
                let active = app.active;
                let lang = app.config.language;
                let theme = app.theme();
                if !app.tabs[active]
                    .review
                    .needs_poll(&app.tabs[active].document, lang)
                {
                    break;
                }
                let tab = &mut app.tabs[active];
                tab.review.poll(&tab.document, theme, lang);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            terminal.draw(|frame| draw(frame, app)).unwrap();
        };
        let grow = |app: &mut App, from: usize, to: usize| {
            let doc = &mut app.tabs[app.active].document;
            for n in from..to {
                let end = guinea_core::TextBuffer::len_chars(doc.buffer());
                doc.replace_range(end..end, &format!("Paragraph {n}\n\n"))
                    .unwrap();
            }
        };
        grow(&mut app, 0, 60);
        settle(&mut app, &mut terminal);
        let full = screen(&terminal).join("\n");
        assert!(full.contains("Paragraph 59"), "follows the end:\n{full}");
        grow(&mut app, 60, 80);
        settle(&mut app, &mut terminal);
        let full = screen(&terminal).join("\n");
        assert!(full.contains("Paragraph 79"), "keeps following:\n{full}");
        // The reader scrolls up: new text no longer moves the view.
        app.tabs[active].review.top = 0;
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        grow(&mut app, 80, 90);
        settle(&mut app, &mut terminal);
        let full = screen(&terminal).join("\n");
        assert!(
            full.contains("Paragraph 0"),
            "stays where the reader is:\n{full}"
        );
        assert!(
            !full.contains("Paragraph 89"),
            "stays where the reader is:\n{full}"
        );
    }

    #[test]
    fn structured_review_panel_shows_visual_header_and_active_mode_pills() {
        let cases = [
            (
                "data.json",
                r#"[{"id":1,"name":"Alpha"}]"#,
                "JSON DATA VIEWER",
                "Formatted",
                "Tree",
                "Table",
            ),
            (
                "stack.yaml",
                "- name: api\n  port: 8080\n",
                "YAML DATA VIEWER",
                "Formatted",
                "Tree",
                "Table",
            ),
            (
                "scores.csv",
                "id,score\n1,9.5\n",
                "CSV DATA VIEWER",
                "Table",
                "Cards",
                "",
            ),
            (
                "books.xml",
                "<catalog><book>A</book></catalog>",
                "XML DATA VIEWER",
                "Structure",
                "Tree",
                "Table",
            ),
        ];
        for (filename, content, title, pill1, pill2, pill3) in cases {
            let mut app = App::new(vec![], false, Config::default());
            let active = app.active;
            app.tabs[active].document = guinea_core::Document::from_text(content);
            app.tabs[active].document.path = Some(std::path::PathBuf::from(filename));
            app.tabs[active].untitled = 0;
            app.tabs[active].review.mode = crate::review::ViewMode::Review;
            app.tabs[active].review.outline_visible = true;

            let mut terminal = Terminal::new(TestBackend::new(120, 28)).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let active = app.active;
                let lang = app.config.language;
                let theme = app.theme();
                let doc = &app.tabs[active].document;
                if !app.tabs[active].review.needs_poll(doc, lang) {
                    break;
                }
                let tab = &mut app.tabs[active];
                tab.review.poll(&tab.document, theme, lang);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let full = screen(&terminal).join("\n");
            assert!(full.contains(title), "{filename} missing {title}:\n{full}");
            assert!(full.contains(pill1), "{filename} missing {pill1}:\n{full}");
            assert!(full.contains(pill2), "{filename} missing {pill2}:\n{full}");
            if !pill3.is_empty() {
                assert!(full.contains(pill3), "{filename} missing {pill3}:\n{full}");
            }
        }
    }

    #[test]
    fn split_view_has_close_button_f8_close_option_and_synced_scrolling() {
        use crossterm::event::{
            Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        // 1. Markdown Split view: synced scrolling tracks editor scroll and preserves manual review scroll.
        let mut md = String::new();
        for i in 1..=60 {
            md.push_str(&format!("## Section {i}\n\nParagraph {i} body text.\n\n"));
        }
        let mut app = App::new(vec![], false, Config::default());
        app.tabs[0].document = guinea_core::Document::from_text(&md);
        app.tabs[0].document.path = Some(std::path::PathBuf::from("long.md"));
        app.tabs[0].untitled = 0;
        app.command("split");

        let mut terminal = Terminal::new(TestBackend::new(120, 26)).unwrap();
        let settle = |terminal: &mut Terminal<TestBackend>, app: &mut App| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                terminal.draw(|frame| draw(frame, app)).unwrap();
                let active = app.active;
                let lang = app.config.language;
                let theme = app.theme();
                let doc = &app.tabs[active].document;
                if !app.tabs[active].review.needs_poll(doc, lang) {
                    break;
                }
                let tab = &mut app.tabs[active];
                tab.review.poll(&tab.document, theme, lang);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            terminal.draw(|frame| draw(frame, app)).unwrap();
        };

        settle(&mut terminal, &mut app);
        assert_eq!(app.tabs[0].review.top, 0);
        let full = screen(&terminal).join("\n");
        assert!(
            full.contains("× Close"),
            "Split header must show × Close:\n{full}"
        );

        // Scroll editor down via Ctrl+End (moves to bottom of file): preview must scroll down too.
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::End,
            KeyModifiers::CONTROL,
        )));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.tabs[0].top > 100, "editor scrolled down");
        assert!(
            app.tabs[0].review.top > 100,
            "Markdown Split review must scroll with editor, got top={}",
            app.tabs[0].review.top
        );
        let synced_top = app.tabs[0].review.top;

        // Direct mouse wheel up over the review pane scrolls it independently without snapping back.
        let rev_hit = app.hits.review;
        app.handle(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: rev_hit.x + 2,
            row: rev_hit.y + 2,
            modifiers: KeyModifiers::NONE,
        }));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(
            app.tabs[0].review.top < synced_top,
            "manual review scroll should stay until editor moves"
        );

        // Scroll editor back to top: preview snaps back to top.
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Home,
            KeyModifiers::CONTROL,
        )));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.tabs[0].top, 0);
        assert_eq!(app.tabs[0].review.top, 0);

        // Clicking × Close on the Split review panel closes Split view, and
        // both Split panes align their content start row identically (`editor.y == review.y`).
        let tab_y = app.hits.tab_strip.y;
        assert_eq!(
            app.hits.editor.y, app.hits.review.y,
            "Split editor and review content must start on the exact same row"
        );
        let close_rect = app
            .hits
            .actions
            .iter()
            .find(|(_, cmd)| *cmd == "source")
            .map(|(rect, _)| *rect)
            .expect("Split view must register clickable source/close button");
        assert!(
            close_rect.y > tab_y,
            "× Close (y={}) must sit below the tab strip (y={tab_y})",
            close_rect.y
        );
        assert!(
            full.contains("× Close Shift+F8"),
            "Split header must advertise Shift+F8 close shortcut:\n{full}"
        );
        // The last row is the status bar (no duplicated bottom shortcut menu).
        let rows = screen(&terminal);
        let last_row = rows.last().unwrap();
        assert!(
            last_row.contains("EDIT") && last_row.contains("Ln 1, Col 1"),
            "Status bar should be the bottom row without duplicated footer menu:\n{full}"
        );
        app.handle(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: close_rect.x + 1,
            row: close_rect.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(app.tabs[0].review.mode, crate::review::ViewMode::Source);

        // Shift+F8 and Alt+F8 close Split view directly from the keyboard.
        for modifiers in [KeyModifiers::SHIFT, KeyModifiers::ALT] {
            app.command("split");
            assert_eq!(app.tabs[0].review.mode, crate::review::ViewMode::Split);
            app.handle(Event::Key(KeyEvent::new(KeyCode::F(8), modifiers)));
            assert_eq!(
                app.tabs[0].review.mode,
                crate::review::ViewMode::Source,
                "{modifiers:?}+F8 must close Split view"
            );
        }

        // Re-open Split view, then close via F8 -> 3.
        app.command("split");
        assert_eq!(app.tabs[0].review.mode, crate::review::ViewMode::Split);
        app.handle(Event::Key(KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE)));
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let modal_screen = screen(&terminal).join("\n");
        assert!(
            modal_screen.contains("Close view") && modal_screen.contains("Shift+F8"),
            "F8 Review Options must include Close view and Shift+F8:\n{modal_screen}"
        );
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('3'),
            KeyModifiers::NONE,
        )));
        assert_eq!(app.tabs[0].review.mode, crate::review::ViewMode::Source);

        // 2. CSV Split view (Data Grid): scrolling editor scrolls the grid rows too.
        let mut csv = String::from("id,name\n");
        for i in 1..=120 {
            csv.push_str(&format!("{i},row_{i}\n"));
        }
        let mut csv_app = App::new(vec![], false, Config::default());
        csv_app.tabs[0].document = guinea_core::Document::from_text(&csv);
        csv_app.tabs[0].document.path = Some(std::path::PathBuf::from("rows.csv"));
        csv_app.tabs[0].untitled = 0;
        csv_app.command("split");
        settle(&mut terminal, &mut csv_app);
        assert_eq!(csv_app.tabs[0].review.top, 0);
        csv_app.handle(Event::Key(KeyEvent::new(
            KeyCode::End,
            KeyModifiers::CONTROL,
        )));
        terminal.draw(|frame| draw(frame, &mut csv_app)).unwrap();
        assert!(
            csv_app.tabs[0].review.top > 50,
            "CSV Split grid must scroll with editor, got top={}",
            csv_app.tabs[0].review.top
        );
    }

    #[test]
    fn header_tab_controls_full_width_tabs_and_aligned_split_panes_work_across_themes() {
        for theme_name in crate::theme::ThemeName::ALL {
            for locale in [crate::i18n::Locale::En, crate::i18n::Locale::Vi] {
                let mut app = App::new(
                    vec![],
                    false,
                    Config {
                        language: locale,
                        theme: theme_name,
                        ansi_colors: false,
                        no_color: false,
                        ..Config::default()
                    },
                );
                app.tabs[0].document = guinea_core::Document::from_text("# Title\n\nBody\n");
                app.tabs[0].document.path = Some(std::path::PathBuf::from("notes.md"));
                app.tabs[0].untitled = 0;
                app.command("split");

                let mut terminal = Terminal::new(TestBackend::new(120, 28)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let rows = screen(&terminal);
                let title = concat!("Guinea Note v", env!("CARGO_PKG_VERSION"));
                assert!(rows[0].ends_with(&format!("{title} ")));
                assert!(
                    !rows[..3]
                        .iter()
                        .any(|row| row.contains("G/") || row.contains("notes.md"))
                );
                // A blank row separates the main menu from tab management.
                assert!(
                    rows[1].trim().is_empty(),
                    "{theme_name:?} {locale:?}: spacer row must be blank:\n{}",
                    rows[1]
                );
                assert!(
                    rows[2].contains("1/1") && !rows[2].contains("Guinea Note"),
                    "{theme_name:?} {locale:?}: third row must hold tab controls:\n{}",
                    rows[2]
                );
                let new_btn = app
                    .hits
                    .actions
                    .iter()
                    .find(|(_, cmd)| *cmd == "new")
                    .map(|(rect, _)| *rect)
                    .expect("new tab button registered");
                assert_eq!(new_btn.y, 2, "tab controls must live below the spacer row");
                let tab_y = app.hits.tab_strip.y as usize;
                // Tab strip spans the full workspace width (no controls stealing half the row).
                assert_eq!(app.hits.tab_strip.width, 118);
                // Menu divider sits directly above the full-width tab strip.
                assert!(
                    rows[tab_y - 1].chars().all(|c| c == '─'),
                    "{theme_name:?} {locale:?}: menu divider missing:\n{}",
                    rows.join("\n")
                );
                // Split panes start content on the exact same row with a 1-cell gap between frames.
                assert_eq!(
                    app.hits.editor.y, app.hits.review.y,
                    "{theme_name:?} {locale:?}: Split editor and review content must align"
                );
                let pane_top_y = tab_y + 1;
                assert!(
                    rows[pane_top_y].contains("╮ ╭"),
                    "{theme_name:?} {locale:?}: split panes must have 1-cell gap:\n{}",
                    rows[pane_top_y]
                );
                let close_rect = app
                    .hits
                    .actions
                    .iter()
                    .find(|(_, cmd)| *cmd == "source")
                    .map(|(rect, _)| *rect)
                    .expect("close action registered");
                assert_eq!(close_rect.y as usize, pane_top_y);
                let expected_close = if locale == crate::i18n::Locale::Vi {
                    "× Đóng Shift+F8"
                } else {
                    "× Close Shift+F8"
                };
                assert!(
                    rows[close_rect.y as usize].contains(expected_close),
                    "{theme_name:?} {locale:?}: missing {expected_close}:\n{}",
                    rows[close_rect.y as usize]
                );
            }
        }
    }
}
