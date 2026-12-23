//! Word wrap and scrolling the editor without moving the caret.
use super::*;

const DEFAULT_LARGE_FILE: u64 = 10 * 1024 * 1024;

impl App {
    /// Remember view options for the next run (`view.toml`).
    pub(super) fn save_view(&mut self) {
        self.preferences
            .request_view(crate::preferences::ViewPrefs {
                wrap: Some(self.config.wrap),
                theme: (self.config.theme != crate::theme::ThemeName::Navy)
                    .then_some(self.config.theme),
                change_history: (!self.config.change_history).then_some(false),
                tab_wrap: self.config.tab_wrap.then_some(true),
                hot_exit: (!self.config.hot_exit).then_some(false),
                auto_pair: (!self.config.auto_pair).then_some(false),
                update_check: (!self.config.update_check).then_some(false),
                syntax: (!self.config.syntax).then_some(false),
                large_file_warning_bytes: (self.config.large_file_warning_bytes
                    != DEFAULT_LARGE_FILE)
                    .then_some(self.config.large_file_warning_bytes),
                mouse: (!self.next_launch.mouse).then_some(false),
                recovery: (!self.next_launch.recovery).then_some(false),
                session: (!self.next_launch.session).then_some(false),
                tab_width: (self.next_launch.tab_width != 4).then_some(self.next_launch.tab_width),
                clipboard: (self.next_launch.clipboard != crate::clipboard::Mode::Auto)
                    .then_some(self.next_launch.clipboard),
            });
    }

    pub(super) fn toggle_wrap(&mut self) {
        self.config.wrap = !self.config.wrap;
        for tab in &mut self.tabs {
            tab.top_row = 0;
            tab.left = 0;
            tab.wrap_goal = None;
            tab.follow_cursor = true;
        }
        self.save_view();
        self.message = if self.config.wrap {
            "Word wrap on: long lines continue on the next row"
        } else {
            "Word wrap off: long lines scroll sideways"
        }
        .into();
    }

    /// Scroll the active editor by `rows` screen rows; the caret stays put
    /// until the next caret movement brings it back into view.
    pub(crate) fn scroll_rows(&mut self, rows: isize) {
        let wrap = self.config.wrap && self.text_width > 0;
        let (width, tab_width) = (self.text_width, self.config.tab_width);
        let tab = &mut self.tabs[self.active];
        tab.follow_cursor = false;
        if wrap {
            let Tab {
                document,
                wrap_cache,
                top,
                top_row,
                ..
            } = tab;
            (*top, *top_row) = wrap_cache.step(document, (*top, *top_row), rows, width, tab_width);
        } else {
            let last = tab.document.buffer().len_lines().saturating_sub(1);
            tab.top = tab.top.saturating_add_signed(rows).min(last);
            tab.top_row = 0;
        }
        self.redraw = true;
    }

    /// Scroll sideways by `cells`; with word wrap every row already fits.
    pub(crate) fn scroll_columns(&mut self, cells: isize) {
        if self.config.wrap {
            self.message = "Word wrap is on: every row fits, nothing to scroll sideways".into();
            return;
        }
        let tab = &mut self.tabs[self.active];
        tab.follow_cursor = false;
        tab.left = tab.left.saturating_add_signed(cells);
        self.redraw = true;
    }

    /// Half a screen sideways, the step of the scroll-left/right actions.
    pub(super) fn half_width(&self) -> isize {
        (self.text_width.max(2) / 2) as isize
    }

    /// Show `line` at the top of the editor.
    pub(crate) fn scroll_to_line(&mut self, line: usize) {
        let tab = &mut self.tabs[self.active];
        let last = tab.document.buffer().len_lines().saturating_sub(1);
        tab.top = line.min(last);
        tab.top_row = 0;
        tab.follow_cursor = false;
        self.redraw = true;
    }

    /// Up/Down by the rows on screen when word wrap is on, keeping the goal
    /// column across rows of different length. `false`: use logical lines
    /// (wrap off, no frame yet, or the caret line is still being indexed).
    pub(super) fn move_visual(&mut self, down: bool, extend: bool, count: usize) -> bool {
        let width = self.text_width;
        if !self.config.wrap || width == 0 || self.reading() || self.caret_layout_pending() {
            return false;
        }
        let tab_width = self.config.tab_width;
        let Tab {
            document,
            wrap_cache,
            wrap_goal,
            ..
        } = &mut self.tabs[self.active];
        for _ in 0..count {
            let cursor = document.cursor();
            let line = document.cursor_line();
            let cell = document.cursor_cell(tab_width);
            let (row, row_cell) = {
                let rows = wrap_cache.rows(document, line, width, tab_width);
                let row = rows.row_of(cursor, Some(cell), width);
                (row, rows.cell(row, width))
            };
            let x = match *wrap_goal {
                Some((at, x)) if at == cursor => x,
                _ => cell.saturating_sub(row_cell),
            };
            let delta = if down { 1 } else { -1 };
            let (target_line, target_row) =
                wrap_cache.step(document, (line, row), delta, width, tab_width);
            let target = if (target_line, target_row) == (line, row) {
                // First or last row of the document: go to its start or end.
                if down {
                    document.buffer().len_chars()
                } else {
                    0
                }
            } else {
                let rows = wrap_cache.rows(document, target_line, width, tab_width);
                let last = rows.last(target_row);
                let start = rows.cell(target_row, width);
                match rows.window(document, target_line, target_row, width, tab_width) {
                    Some(window) => {
                        crate::wrap::char_at_cell(&window, start + x, tab_width, false, last)
                    }
                    None => document
                        .line_bounds(target_line)
                        .map_or(cursor, |r| r.start),
                }
            };
            let anchor = if extend {
                document.selection().anchor
            } else {
                target
            };
            if document.select(anchor, target).is_err() {
                break;
            }
            *wrap_goal = Some((target, x));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use crossterm::event::KeyEvent;
    use guinea_core::coordinates::grapheme_cells;
    use ratatui::{Terminal, backend::TestBackend};

    fn app_with(text: &str, config: Config) -> App {
        let mut app = App::new(vec![], false, config);
        app.tabs[0].document.insert(text).unwrap();
        app.tabs[0].document.select(0, 0).unwrap();
        app
    }

    fn draw(app: &mut App, terminal: &mut Terminal<TestBackend>) -> String {
        terminal
            .draw(|frame| crate::workspace_render::draw(frame, app))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    const LONG: &str = "Guinea Note wraps long lines at word boundaries; \
        tiếng Việt có dấu, 界界界 wide CJK, emoji 👩‍💻 and\ttabs stay whole. \
        The last words end here.";

    #[test]
    fn wrapped_rows_fit_the_width_and_lose_nothing_at_every_size() {
        for locale in [Locale::En, Locale::Vi] {
            for size in [(30, 9), (40, 12), (80, 24), (148, 42)] {
                let mut app = app_with(
                    &format!("{LONG}\nsecond line"),
                    Config {
                        language: locale,
                        wrap: true,
                        ..Config::default()
                    },
                );
                let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                let screen = draw(&mut app, &mut terminal);
                let width = app.text_width;
                let rows: Vec<_> = app.hits.rows.iter().filter(|r| r.line == 0).collect();
                assert!(
                    rows.len() > 1 || app.hits.editor_text.height < 2,
                    "{size:?}: the long line wraps"
                );
                let mut joined = String::new();
                for row in &rows {
                    let mut cell = row.window.cell_start;
                    let mut ink = 0;
                    for g in row.window.text.graphemes(true) {
                        cell += grapheme_cells(g, cell, 4);
                        if !g.chars().all(char::is_whitespace) {
                            ink = cell - row.left;
                        }
                    }
                    assert!(ink <= width, "{size:?}: {:?} overflows", row.window.text);
                    joined.push_str(&row.window.text);
                }
                if rows.last().is_some_and(|r| r.last) {
                    assert_eq!(joined, LONG, "{size:?}: rows cover the whole line");
                }
                let caret = terminal.get_cursor_position().unwrap();
                assert!(
                    app.hits.editor_text.contains(caret),
                    "{size:?}: caret shown"
                );
                assert!(
                    screen.contains(if locale == Locale::En {
                        "Wrap"
                    } else {
                        "Xuống dòng"
                    }) || size.0 < 80,
                    "{size:?}: status shows the wrap mode"
                );
                for rect in [app.hits.vscroll, app.hits.hscroll] {
                    assert!(rect.right() <= size.0 && rect.bottom() <= size.1);
                }
                assert!(
                    app.hits.hscroll.is_empty(),
                    "no sideways scrolling with wrap"
                );
            }
        }
    }

    #[test]
    fn up_and_down_follow_wrapped_rows_and_keep_the_goal_column() {
        let mut app = app_with(
            &format!("{LONG}\nshort\n{LONG}"),
            Config {
                wrap: true,
                ..Config::default()
            },
        );
        let mut terminal = Terminal::new(TestBackend::new(40, 20)).unwrap();
        draw(&mut app, &mut terminal);
        let width = app.text_width;
        let rows = crate::wrap::line_rows(app.document(), 0, width, 4);
        assert!(rows.len() >= 3);
        let crate::wrap::LineRows::Exact(list) = &rows else {
            panic!("short line wraps exactly");
        };
        // Caret three cells into row 0; Down keeps that column on row 1.
        app.tabs[0].document.select(3, 3).unwrap();
        app.handle(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.document().cursor_line(), 0, "still on the logical line");
        assert_eq!(app.document().cursor(), list[1].start + 3);
        app.handle(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.document().cursor(), list[2].start + 3);
        // Down through the last row reaches the next line; Up comes back.
        for _ in 2..rows.len() {
            app.handle(key(KeyCode::Down, KeyModifiers::NONE));
        }
        assert_eq!(app.document().cursor_line(), 1);
        assert_eq!(app.document().position(), (1, 3), "goal column kept");
        app.handle(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.document().cursor_line(), 0);
        let last = list.last().unwrap();
        assert!(app.document().cursor() >= last.start);
        // Shift extends, and the caret stays on screen.
        app.handle(key(KeyCode::Up, KeyModifiers::SHIFT));
        assert!(!app.document().selection().range().is_empty());
        draw(&mut app, &mut terminal);
        let caret = terminal.get_cursor_position().unwrap();
        assert!(app.hits.editor_text.contains(caret));
        // Without wrap the same keys move by logical lines.
        app.command("word-wrap");
        app.tabs[0].document.select(0, 0).unwrap();
        app.handle(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.document().cursor_line(), 1);
    }

    #[test]
    fn ctrl_arrows_scroll_without_moving_the_caret() {
        let text = (0..300)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        for wrap in [false, true] {
            let mut app = app_with(
                &text,
                Config {
                    wrap,
                    ..Config::default()
                },
            );
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            draw(&mut app, &mut terminal);
            for _ in 0..5 {
                app.handle(key(KeyCode::Down, KeyModifiers::CONTROL));
            }
            draw(&mut app, &mut terminal);
            assert_eq!(app.tabs[0].top, 5, "wrap {wrap}");
            assert_eq!(app.document().cursor(), 0, "the caret stays");
            app.handle(key(KeyCode::Up, KeyModifiers::CONTROL));
            draw(&mut app, &mut terminal);
            assert_eq!(app.tabs[0].top, 4);
            // Moving the caret brings it back into view.
            app.handle(key(KeyCode::Down, KeyModifiers::NONE));
            draw(&mut app, &mut terminal);
            assert!(app.tabs[0].top <= app.document().cursor_line());
            // Sideways keys scroll a long line, or explain why not with wrap.
            app.tabs[0].document.select(0, 0).unwrap();
            app.handle(Event::Paste("x".repeat(300)));
            app.tabs[0].document.select(0, 0).unwrap();
            draw(&mut app, &mut terminal);
            app.handle(key(KeyCode::PageDown, KeyModifiers::ALT));
            if wrap {
                assert_eq!(app.tabs[0].left, 0);
                assert!(app.message.contains("Word wrap is on"));
            } else {
                assert_eq!(app.tabs[0].left, app.text_width / 2);
                app.handle(key(KeyCode::PageUp, KeyModifiers::ALT));
                assert_eq!(app.tabs[0].left, 0);
            }
        }
    }

    #[test]
    fn clicks_select_words_and_lines_and_home_and_esc_follow_editors() {
        let mut app = app_with("    let tên_biến = 42;\nsecond line", Config::default());
        let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
        draw(&mut app, &mut terminal);
        let text = app.hits.editor_text;
        let row = app.hits.rows.iter().position(|r| r.line == 0).unwrap() as u16;
        // "tên_biến" starts at column 8 of the line.
        let (x, y) = (
            text.x + 10 - app.hits.rows[row as usize].left as u16,
            text.y + row,
        );
        let click = |app: &mut App, x, y| {
            app.handle(mouse(MouseEventKind::Down(MouseButton::Left), x, y));
            app.handle(mouse(MouseEventKind::Up(MouseButton::Left), x, y));
        };
        click(&mut app, x, y);
        assert!(
            app.document().selection().is_empty(),
            "one click places the caret"
        );
        click(&mut app, x, y);
        assert_eq!(app.document().selected_text(), "tên_biến", "double-click");
        click(&mut app, x, y);
        assert_eq!(
            app.document().selected_text(),
            "    let tên_biến = 42;\n",
            "triple-click"
        );
        click(&mut app, x, y);
        assert!(
            app.document().selection().is_empty(),
            "a fourth click starts over"
        );
        // A click on another cell is a new first click.
        click(&mut app, x + 1, y);
        click(&mut app, x, y);
        assert!(app.document().selection().is_empty());
        // Double-click then Esc drops the selection, keeping the caret.
        click(&mut app, x, y);
        assert_eq!(app.document().selected_text(), "tên_biến");
        let head = app.document().selection().head;
        app.handle(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.document().selection().is_empty());
        assert_eq!(app.document().cursor(), head);
        // Home: the code first, then the line start, then the code again.
        app.handle(key(KeyCode::Home, KeyModifiers::NONE));
        assert_eq!(app.document().cursor(), 4);
        app.handle(key(KeyCode::Home, KeyModifiers::NONE));
        assert_eq!(app.document().cursor(), 0);
        app.handle(key(KeyCode::Home, KeyModifiers::NONE));
        assert_eq!(app.document().cursor(), 4);
        // Shift+click extends and never counts as a double-click.
        app.handle(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: x,
            row: y,
            modifiers: KeyModifiers::SHIFT,
        }));
        assert_eq!(app.document().selection().anchor, 4);
        assert_eq!(app.document().cursor(), 10);
    }

    #[test]
    fn scrollbars_scroll_with_click_and_drag() {
        let mut text = (0..500).map(|i| format!("line {i}")).collect::<Vec<_>>();
        text[0] = "w".repeat(400);
        let mut app = app_with(
            &text.join("\n"),
            Config {
                ..Config::default()
            },
        );
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        let screen = draw(&mut app, &mut terminal);
        let (v, h) = (app.hits.vscroll, app.hits.hscroll);
        assert!(!v.is_empty() && !h.is_empty());
        assert!(screen.contains('┃') && screen.contains('━'), "thumbs drawn");
        // Bottom of the vertical track: the last page.
        app.handle(mouse(
            MouseEventKind::Down(MouseButton::Left),
            v.x,
            v.bottom() - 1,
        ));
        app.handle(mouse(
            MouseEventKind::Up(MouseButton::Left),
            v.x,
            v.bottom() - 1,
        ));
        assert_eq!(app.tabs[0].top, 500 - app.visible_lines);
        // Dragging from the top of the track back up.
        app.handle(mouse(MouseEventKind::Down(MouseButton::Left), v.x, v.y));
        assert_eq!(app.tabs[0].top, 0);
        app.handle(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            v.x,
            v.y + v.height / 2,
        ));
        let middle = app.tabs[0].top;
        assert!(middle > 100 && middle < 400, "{middle}");
        app.handle(mouse(MouseEventKind::Up(MouseButton::Left), v.x, v.y));
        assert_eq!(
            app.document().cursor(),
            0,
            "scrolling never moves the caret"
        );
        // Horizontal track: the right end shows the end of the long line.
        app.tabs[0].top = 0;
        draw(&mut app, &mut terminal);
        let h = app.hits.hscroll;
        app.handle(mouse(
            MouseEventKind::Down(MouseButton::Left),
            h.right() - 1,
            h.y,
        ));
        assert_eq!(app.tabs[0].left, 400 - app.text_width);
    }

    #[test]
    fn dragging_a_selection_scrolls_at_both_horizontal_edges_until_release() {
        let text = format!("{}\nnext line", "abc界e\u{301}\t".repeat(24));
        let mut app = app_with(&text, Config::default());
        let mut terminal = Terminal::new(TestBackend::new(50, 15)).unwrap();
        draw(&mut app, &mut terminal);
        let area = app.hits.editor_text;
        let right = area.right() - 1;
        let mut tick = Instant::now();
        app.handle(mouse(
            MouseEventKind::Down(MouseButton::Left),
            area.x,
            area.y,
        ));
        app.handle(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            right,
            area.y,
        ));
        tick += Duration::from_millis(100);
        app.poll_selection_scroll(tick);
        draw(&mut app, &mut terminal);
        let first_head = app.document().cursor();
        let first_left = app.tabs[0].left;
        assert!(first_left > 0);
        tick += Duration::from_millis(100);
        app.poll_selection_scroll(tick);
        draw(&mut app, &mut terminal);
        assert!(app.document().cursor() > first_head);
        assert!(app.tabs[0].left > first_left);
        assert_eq!(app.document().selection().anchor, 0);
        assert!(app.document().is_grapheme_boundary(app.document().cursor()));

        app.handle(mouse(MouseEventKind::Up(MouseButton::Left), right, area.y));
        let stopped = app.document().cursor();
        tick += Duration::from_millis(100);
        app.poll_selection_scroll(tick);
        assert_eq!(app.document().cursor(), stopped);
        assert!(app.selection_scroll.is_none());

        app.handle(mouse(
            MouseEventKind::Down(MouseButton::Left),
            right,
            area.y,
        ));
        let anchor = app.document().selection().anchor;
        app.handle(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            area.x,
            area.y,
        ));
        for _ in 0..10 {
            tick += Duration::from_millis(100);
            app.poll_selection_scroll(tick);
            draw(&mut app, &mut terminal);
        }
        assert_eq!(app.tabs[0].left, 0);
        assert_eq!(app.document().cursor(), 0);
        assert_eq!(app.document().selection().anchor, anchor);
        assert_eq!(app.document().text(), text);
    }

    #[test]
    fn gutter_clicks_on_wrapped_rows_bookmark_their_line() {
        let mut app = app_with(
            &format!("{LONG}\nnext"),
            Config {
                wrap: true,
                ..Config::default()
            },
        );
        let mut terminal = Terminal::new(TestBackend::new(50, 20)).unwrap();
        draw(&mut app, &mut terminal);
        let rows = app.hits.rows.iter().filter(|r| r.line == 0).count();
        let text = app.hits.editor_text;
        // The first row after the continuation rows of line 0 is line 1.
        app.handle(mouse(
            MouseEventKind::Down(MouseButton::Left),
            app.hits.editor.x,
            text.y + rows as u16,
        ));
        assert!(app.document().is_bookmarked(1));
        assert!(!app.document().is_bookmarked(0));
        // A click on a continuation row places the caret inside line 0.
        app.handle(mouse(
            MouseEventKind::Down(MouseButton::Left),
            text.x + 1,
            text.y + 1,
        ));
        assert_eq!(app.document().cursor_line(), 0);
        assert!(app.document().cursor() > 0);
    }

    #[test]
    fn very_long_lines_wrap_by_cells_and_keep_the_caret_visible() {
        let line = "0123456789".repeat(3_000);
        let mut app = app_with(
            &format!("{line}\nend"),
            Config {
                wrap: true,
                ..Config::default()
            },
        );
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        draw(&mut app, &mut terminal);
        let width = app.text_width;
        let first = &app.hits.rows[1];
        assert_eq!(first.line, 0);
        assert_eq!(first.left, width);
        assert_eq!(first.window.text, line[width..2 * width]);
        app.handle(key(KeyCode::End, KeyModifiers::NONE));
        draw(&mut app, &mut terminal);
        let caret = terminal.get_cursor_position().unwrap();
        assert!(app.hits.editor_text.contains(caret));
        let row = app.hits.rows[(caret.y - app.hits.editor_text.y) as usize]
            .window
            .text
            .clone();
        assert!(line.ends_with(&row), "the caret row shows the line end");
    }

    #[test]
    fn an_unindexed_multi_mib_line_shows_its_start_then_wraps_once_indexed() {
        // Six bytes per unit: about 1.8 MiB, past the long-line threshold.
        let line = "ab界 ".repeat(300_000);
        let mut app = app_with(
            &format!("{line}\nend"),
            Config {
                wrap: true,
                ..Config::default()
            },
        );
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        draw(&mut app, &mut terminal);
        let first = &app.hits.rows[0];
        assert!(first.clickable && first.window.text.starts_with("ab界"));
        assert!(app.layout.busy(), "the visible long line is being indexed");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.layout.busy() {
            app.layout.poll(&app.tabs);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        draw(&mut app, &mut terminal);
        let rows = app.hits.rows.iter().filter(|r| r.line == 0).count();
        assert_eq!(
            rows,
            app.hits.rows.len(),
            "the indexed line fills the screen"
        );
        assert!(rows > 1);
        assert_eq!(app.hits.rows[1].left, app.text_width);
    }

    #[test]
    fn settings_dialog_sets_wrap_and_language_only_on_apply() {
        use crate::app::SettingsForm;
        let mut app = app_with("text", Config::default());
        app.handle(key(KeyCode::F(9), KeyModifiers::NONE));
        // Tab to the Editor section (word wrap first), Space changes it;
        // Esc keeps everything.
        app.handle(key(KeyCode::Tab, KeyModifiers::NONE));
        app.handle(key(KeyCode::Char(' '), KeyModifiers::NONE));
        assert!(matches!(
            &app.modal,
            Some(Modal::Settings(SettingsForm {
                wrap: true,
                focus: SettingsForm::WRAP,
                ..
            }))
        ));
        assert!(!app.config.wrap, "nothing changes before Apply");
        app.handle(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.config.wrap && app.modal.is_none());
        // Change wrap, the change margin and the language, then Enter.
        app.handle(key(KeyCode::F(9), KeyModifiers::NONE));
        app.handle(key(KeyCode::Tab, KeyModifiers::NONE));
        app.handle(key(KeyCode::Right, KeyModifiers::NONE));
        app.handle(key(KeyCode::Down, KeyModifiers::NONE));
        app.handle(key(KeyCode::Right, KeyModifiers::NONE));
        app.handle(key(KeyCode::Char('1'), KeyModifiers::NONE));
        app.handle(key(KeyCode::Down, KeyModifiers::NONE));
        app.handle(key(KeyCode::Right, KeyModifiers::NONE));
        app.handle(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.modal.is_none());
        assert!(app.config.wrap);
        assert!(!app.config.change_history);
        assert_eq!(app.config.language, Locale::Vi);
        // The dialog opens with the current values; D restores defaults
        // (except the language) and 2 jumps to the Editor section.
        app.handle(key(KeyCode::F(9), KeyModifiers::NONE));
        assert!(matches!(
            &app.modal,
            Some(Modal::Settings(SettingsForm {
                language: Locale::Vi,
                wrap: true,
                history: false,
                tab_wrap: false,
                hot_exit: true,
                auto_pair: true,
                theme: crate::theme::ThemeName::Navy,
                focus: 0,
                ..
            }))
        ));
        app.handle(key(KeyCode::Char('d'), KeyModifiers::NONE));
        app.handle(key(KeyCode::Char('2'), KeyModifiers::NONE));
        assert!(matches!(
            &app.modal,
            Some(Modal::Settings(SettingsForm {
                language: Locale::Vi,
                wrap: false,
                history: true,
                focus: SettingsForm::WRAP,
                ..
            }))
        ));
    }

    #[test]
    fn settings_dialog_shows_and_clicks_wrap_at_every_size() {
        use crate::app::SettingsForm;
        for locale in [Locale::En, Locale::Vi] {
            for size in [(30, 9), (40, 14), (80, 24), (110, 32), (148, 42)] {
                let mut app = app_with(
                    "text",
                    Config {
                        language: locale,
                        ..Config::default()
                    },
                );
                let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                app.command("settings");
                // Word wrap is in the Editor section (2).
                app.handle(key(KeyCode::Char('2'), KeyModifiers::NONE));
                let screen = draw(&mut app, &mut terminal);
                let wrap = if locale == Locale::En {
                    "Word wrap"
                } else {
                    "Tự xuống dòng"
                };
                assert!(screen.contains(wrap), "{size:?}");
                assert!(
                    !screen.contains("Cu…") && !screen.contains("Tù…"),
                    "{size:?}: a theme choice cut mid-word: {screen}"
                );
                assert!(
                    !screen.contains("Text only") && !screen.contains("Chỉ chữ"),
                    "{size:?}: Settings has no font or icon option"
                );
                let actions = app.hits.modal_actions.clone();
                let full = actions.iter().any(|(_, a)| *a == "settings-wrap-on");
                let names: &[&str] = if full {
                    &[
                        "settings-wrap-on",
                        "settings-history-off",
                        "settings-tabwrap-on",
                        "settings-tabwidth-8",
                        "settings-defaults",
                        "settings-section-0",
                        "settings-section-3",
                    ]
                } else {
                    &["settings-row-4", "settings-row-5", "settings-section-2"]
                };
                for name in names.iter().chain(&["settings-apply", "cancel"]) {
                    let (rect, _) = actions
                        .iter()
                        .find(|(_, action)| action == name)
                        .unwrap_or_else(|| panic!("{size:?}: {name} missing"));
                    assert!(!rect.is_empty(), "{size:?}: {name} has no area");
                    assert!(rect.right() <= size.0 && rect.bottom() <= size.1);
                }
                for (i, (a, x)) in actions.iter().enumerate() {
                    for (b, y) in &actions[i + 1..] {
                        assert!(a.intersection(*b).is_empty(), "{size:?}: {x} overlaps {y}");
                    }
                }
                // Clicking word wrap on and then Apply turns it on.
                let click =
                    |rect: Rect| mouse(MouseEventKind::Down(MouseButton::Left), rect.x + 1, rect.y);
                let find = |name: &str| actions.iter().find(|(_, a)| *a == name).unwrap().0;
                app.handle(click(find(if full {
                    "settings-wrap-on"
                } else {
                    "settings-row-4"
                })));
                draw(&mut app, &mut terminal);
                let apply = app
                    .hits
                    .modal_actions
                    .iter()
                    .find(|(_, a)| *a == "settings-apply")
                    .unwrap()
                    .0;
                app.handle(click(apply));
                assert!(app.config.wrap, "{size:?}");
                assert!(app.modal.is_none());
                // The theme is clickable at every size: a chip per palette
                // when they fit, else a row that cycles.
                app.command("settings");
                draw(&mut app, &mut terminal);
                let target = if full {
                    "settings-theme-graphite"
                } else {
                    "settings-row-0"
                };
                let rect = app
                    .hits
                    .modal_actions
                    .iter()
                    .find(|(_, a)| *a == target)
                    .unwrap_or_else(|| panic!("{size:?}: no theme option"))
                    .0;
                app.handle(click(rect));
                let expected = crate::theme::ThemeName::Graphite;
                assert!(
                    matches!(app.modal, Some(Modal::Settings(SettingsForm { theme, focus: 0, .. })) if theme == expected),
                    "{size:?}"
                );
                app.handle(key(KeyCode::Esc, KeyModifiers::NONE));
                assert_eq!(app.config.theme, crate::theme::ThemeName::Navy, "{size:?}");
            }
        }
    }

    #[test]
    fn settings_local_ai_names_a_server_on_the_network_at_every_size() {
        // An IPv6 unique local address: CI runners have no route to it, so
        // the probe that F9 starts fails at once without sending anything.
        let endpoint = "http://[fd00::1]:9/v1";
        for locale in [Locale::En, Locale::Vi] {
            for size in [(30, 9), (80, 24), (148, 42)] {
                let mut config = Config {
                    language: locale,
                    ..Config::default()
                };
                config.ai.endpoint = endpoint.into();
                let mut app = app_with("text", config);
                let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                app.command("settings");
                app.handle(key(KeyCode::Char('4'), KeyModifiers::NONE));
                let screen = draw(&mut app, &mut terminal);
                if size.0 >= 148 {
                    assert!(screen.contains("fd00::1"), "{size:?}: {screen}");
                }
            }
        }
    }

    #[test]
    fn settings_theme_previews_until_apply_and_is_remembered() {
        use crate::theme::{Theme, ThemeName};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        let mut app = app_with("fn main() {}\n", Config::default());
        app.preferences.path = Some(path.clone());
        let mut terminal = Terminal::new(TestBackend::new(110, 32)).unwrap();
        app.handle(key(KeyCode::F(9), KeyModifiers::NONE));
        app.handle(key(KeyCode::Right, KeyModifiers::NONE));
        app.handle(key(KeyCode::Right, KeyModifiers::NONE));
        // The screen behind the dialog already uses the light palette.
        let light = Theme::of(ThemeName::Light, app.config.basic_colors);
        assert_eq!(app.theme(), light);
        draw(&mut app, &mut terminal);
        let message_corner = &terminal.backend().buffer()[(0, 30)];
        let status_corner = &terminal.backend().buffer()[(0, 31)];
        assert_eq!(
            message_corner.bg, light.canvas,
            "message row painted in the preview"
        );
        assert_eq!(
            status_corner.bg, light.accent,
            "status badge painted in the preview"
        );
        // Esc puts everything back.
        app.handle(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.config.theme, ThemeName::Navy);
        assert_eq!(
            app.theme(),
            Theme::of(ThemeName::Navy, app.config.basic_colors)
        );
        // Left from Navy wraps round to Custom, then High contrast; Enter
        // applies it.
        app.handle(key(KeyCode::F(9), KeyModifiers::NONE));
        app.handle(key(KeyCode::Left, KeyModifiers::NONE));
        app.handle(key(KeyCode::Left, KeyModifiers::NONE));
        app.handle(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.config.theme, ThemeName::Contrast);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.preferences.busy() {
            app.poll_jobs();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let view = std::fs::read_to_string(crate::preferences::view_path(&path)).unwrap();
        assert_eq!(view, "wrap = false\ntheme = \"contrast\"\n");
        // Back to the default palette and the margin off: view.toml keeps
        // only what differs from the defaults.
        app.handle(key(KeyCode::F(9), KeyModifiers::NONE));
        app.handle(key(KeyCode::Right, KeyModifiers::NONE));
        app.handle(key(KeyCode::Right, KeyModifiers::NONE));
        app.handle(key(KeyCode::Char('2'), KeyModifiers::NONE));
        app.handle(key(KeyCode::Down, KeyModifiers::NONE));
        app.handle(key(KeyCode::Char(' '), KeyModifiers::NONE));
        app.handle(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.config.theme, ThemeName::Navy);
        assert!(!app.config.change_history);
        while app.preferences.busy() {
            app.poll_jobs();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let view = std::fs::read_to_string(crate::preferences::view_path(&path)).unwrap();
        assert_eq!(view, "wrap = false\nchange_history = false\n");
    }

    #[test]
    fn every_theme_draws_the_workspace_and_dialogs_at_every_size() {
        use crate::theme::{Theme, ThemeName};
        for name in ThemeName::ALL {
            for basic in [false, true] {
                for size in [(30, 9), (80, 24), (148, 42)] {
                    let mut app = app_with(
                        "# Title\nfn main() { let x = 1; } // note\n",
                        Config {
                            theme: name,
                            basic_colors: basic,
                            ..Config::default()
                        },
                    );
                    let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
                    draw(&mut app, &mut terminal);
                    let palette = Theme::of(name, basic);
                    let buffer = terminal.backend().buffer();
                    let canvas = buffer
                        .content
                        .iter()
                        .filter(|c| c.bg == palette.canvas)
                        .count();
                    assert!(
                        canvas > 0,
                        "{name:?} {basic} {size:?}: canvas colour unused"
                    );
                    let foreign = buffer
                        .content
                        .iter()
                        .flat_map(|c| [c.fg, c.bg])
                        .filter(|color| {
                            !matches!(color, ratatui::style::Color::Reset)
                                && ![
                                    palette.canvas,
                                    palette.panel,
                                    palette.raised,
                                    palette.line,
                                    palette.text,
                                    palette.muted,
                                    palette.faint,
                                    palette.accent,
                                    palette.secondary,
                                    palette.warm,
                                    palette.keyword,
                                    palette.key,
                                    palette.danger,
                                ]
                                .contains(color)
                        })
                        .count();
                    assert_eq!(
                        foreign, 0,
                        "{name:?} {basic} {size:?}: colour outside the palette"
                    );
                    app.command("settings");
                    draw(&mut app, &mut terminal);
                }
            }
        }
    }

    #[test]
    fn view_toggles_are_remembered_in_their_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        let mut app = app_with("text", Config::default());
        app.config.language = Locale::Vi;
        app.preferences.path = Some(path.clone());
        app.command("word-wrap");
        assert!(app.config.wrap);
        assert_eq!(
            Locale::Vi.tr(&app.message),
            "Đã bật tự xuống dòng: dòng dài tiếp tục ở hàng dưới"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.preferences.busy() {
            app.poll_jobs();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(
            app.message.starts_with("Word wrap on"),
            "saving keeps the toggle's message: {}",
            app.message
        );
        let view: crate::preferences::ViewPrefs =
            toml::from_str(&std::fs::read_to_string(crate::preferences::view_path(&path)).unwrap())
                .unwrap();
        assert_eq!(view.wrap, Some(true));
        assert!(!path.exists(), "the language file is untouched");
        app.handle(key(KeyCode::Char('z'), KeyModifiers::ALT));
        assert!(!app.config.wrap);
    }
}
