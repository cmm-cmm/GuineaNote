use super::*;
use crate::config::Config;
use ratatui::{Terminal, backend::TestBackend};

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}
fn ch(c: char) -> Event {
    key(KeyCode::Char(c))
}
fn more_key() -> Event {
    Event::Key(KeyEvent::new(
        KeyCode::Char('W'),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ))
}
fn click(button: MouseButton, column: u16, row: u16) -> Event {
    Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(button),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}
fn drain(a: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        a.poll_jobs();
        if !a.busy() && a.queued.is_empty() && a.after_save.is_none() {
            return;
        }
        assert!(Instant::now() < deadline, "worker timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}
/// An app with tabs "a", "b" …; a capital letter is an unsaved one.
fn app(names: &str) -> App {
    let mut a = App::new(vec![], false, Config::default());
    a.tabs.clear();
    for name in names.chars() {
        let mut tab = Tab::new(Document::default());
        tab.title_override = Some(name.to_lowercase().to_string());
        if name.is_uppercase() {
            tab.document.insert("chưa lưu").unwrap();
        }
        a.tabs.push(tab);
    }
    a
}
fn names(a: &App) -> String {
    let name = |t: &Tab| match t.review_source {
        Some(_) => "[review]".to_string(),
        None => t.title(Locale::En),
    };
    a.tabs.iter().map(name).collect()
}
fn asks(a: &App) -> Option<(&CloseMany, &[Choice], usize)> {
    match &a.modal {
        Some(Modal::Confirm {
            action: Action::CloseMany(many),
            choices,
            selected,
            ..
        }) => Some((many, choices, *selected)),
        _ => None,
    }
}

#[test]
fn each_command_closes_its_side_at_once_when_everything_is_saved() {
    for (command, left) in [
        ("close-others", "c"),
        ("close-left", "cde"),
        ("close-right", "abc"),
    ] {
        let mut a = app("abcde");
        a.active = 2;
        a.command(command);
        assert!(a.modal.is_none(), "{command} has nothing to ask");
        assert_eq!(names(&a), left, "{command}");
        assert_eq!(a.tabs[a.active].title(Locale::En), "c", "{command}");
        assert!(a.message.starts_with("Closed "), "{}", a.message);
    }
    for command in ["close-saved", "close-all"] {
        let mut a = app("abc");
        a.command(command);
        assert_eq!(a.tabs.len(), 1, "a blank tab replaces them");
        assert_eq!(a.document().text(), "");
    }
}

#[test]
fn commands_with_nothing_to_close_say_why() {
    for (tabs, active, command, why) in [
        ("ab", 0, "close-left", "No tabs to close on the left"),
        ("ab", 1, "close-right", "No tabs to close on the right"),
        ("a", 0, "close-others", "No other tabs to close"),
        ("A", 0, "close-saved", "No saved tabs to close"),
    ] {
        let mut a = app(tabs);
        a.active = active;
        assert_eq!(a.unavailable(command), Some(why));
        a.command(command);
        assert_eq!(a.message, why);
        assert_eq!(names(&a), tabs.to_lowercase());
    }
}

#[test]
fn an_unsaved_tab_is_asked_about_before_any_tab_closes() {
    for command in ["close-others", "close-left", "close-right", "close-all"] {
        let mut a = app("aBcDe");
        a.active = 2;
        a.command(command);
        let (many, choices, selected) = asks(&a).expect(command);
        assert!(!many.unsaved.is_empty());
        assert_eq!(names(&a), "abcde", "{command}: nothing closed yet");
        // Untitled tabs cannot be saved without a name; keeping them is
        // the focused answer.
        assert_eq!(choices, [Choice::Keep, Choice::Accept, Choice::Cancel]);
        assert_eq!(selected, 0);
        a.handle(key(KeyCode::Esc));
        assert_eq!(names(&a), "abcde", "{command}: Esc closes nothing");
        assert!(a.modal.is_none());
    }
}

#[test]
fn keep_closes_only_the_saved_tabs_and_dont_save_closes_them_all() {
    let mut a = app("aBcDe");
    a.active = 4;
    a.command("close-left");
    a.handle(key(KeyCode::Enter));
    assert_eq!(names(&a), "bde");
    assert_eq!(a.tabs[a.active].title(Locale::En), "e");
    assert_eq!(a.message, "Closed 2 tabs · kept 2 unsaved");
    assert_eq!(a.tabs[0].document.text(), "chưa lưu");

    a.command("close-left");
    // Only unsaved ones are left there: keeping them would close nothing.
    let (_, choices, selected) = asks(&a).unwrap();
    assert_eq!(choices, [Choice::Accept, Choice::Cancel]);
    assert_eq!(selected, 1, "Cancel is focused");
    a.handle(ch('d'));
    assert_eq!(names(&a), "e");
}

#[test]
fn close_saved_keeps_unsaved_tabs_with_their_review_and_never_asks() {
    let mut a = app("aBc");
    a.active = 1;
    a.command("review-tab");
    assert_eq!(a.tabs.len(), 4);
    a.command("close-saved");
    assert!(a.modal.is_none());
    assert_eq!(names(&a), "b[review]");
    assert!(a.tabs[a.active].review_source.is_some());
    assert_eq!(a.unavailable("close-saved"), Some("No saved tabs to close"));
}

#[test]
fn a_review_tab_keeps_its_source_and_closes_with_it() {
    let mut a = app("abc");
    a.active = 0;
    a.command("review-tab");
    // From the review: the others go, the tab it shows stays.
    a.command("close-others");
    assert_eq!(names(&a), "a[review]");
    assert_eq!(a.active, 1);

    let mut a = app("abc");
    a.active = 0;
    a.command("review-tab");
    a.active = 1;
    a.command("close-left");
    assert_eq!(names(&a), "bc", "the review of a closed tab goes with it");
}

#[test]
fn save_and_close_writes_each_file_first_and_returns_to_the_tab_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = ["một.txt", "hai.txt", "ba.txt", "bốn.txt"]
        .iter()
        .map(|name| dir.path().join(name))
        .collect();
    for path in &paths {
        std::fs::write(path, "cũ\r\n").unwrap();
    }
    let mut a = App::new(paths.clone(), false, Config::default());
    drain(&mut a);
    for index in [0, 2] {
        a.active = index;
        a.handle(Event::Paste("mới ".into()));
    }
    a.active = 3;
    let used = a.tabs[3].id;
    a.command("close-others");
    let (_, choices, selected) = asks(&a).unwrap();
    assert_eq!(
        choices,
        [Choice::Save, Choice::Keep, Choice::Accept, Choice::Cancel]
    );
    assert_eq!(selected, 0);
    a.handle(ch('s'));
    drain(&mut a);
    assert_eq!(a.tabs.len(), 1);
    assert_eq!(a.tabs[a.active].id, used);
    assert_eq!(a.message, "Closed 3 tabs");
    assert_eq!(std::fs::read_to_string(&paths[0]).unwrap(), "mới cũ\r\n");
    assert_eq!(std::fs::read_to_string(&paths[1]).unwrap(), "cũ\r\n");
    assert_eq!(std::fs::read_to_string(&paths[2]).unwrap(), "mới cũ\r\n");
}

#[test]
fn a_failed_save_or_esc_closes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = ["1.txt", "2.txt", "3.txt"]
        .iter()
        .map(|name| dir.path().join(name))
        .collect();
    for path in &paths {
        std::fs::write(path, "x").unwrap();
    }
    let mut a = App::new(paths.clone(), false, Config::default());
    drain(&mut a);
    a.active = 0;
    a.handle(Event::Paste("mine ".into()));
    // Changed by another program: saving over it is refused.
    std::fs::write(&paths[0], "someone else wrote this").unwrap();
    a.active = 2;
    a.command("close-left");
    a.handle(ch('s'));
    drain(&mut a);
    assert_eq!(a.tabs.len(), 3, "{}", a.message);
    assert!(a.tabs[0].document.is_dirty());
    assert!(a.closing.is_none());
    assert_eq!(
        std::fs::read_to_string(&paths[0]).unwrap(),
        "someone else wrote this"
    );
    // Esc while it saves: the save ends, the tabs stay.
    a.modal = None;
    a.active = 1;
    a.handle(Event::Paste("y".into()));
    a.active = 2;
    a.close_set(CloseSet::Left, 2);
    let many = asks(&a).unwrap().0.clone();
    a.modal = None;
    let only = CloseMany {
        tabs: vec![many.tabs[1]],
        unsaved: vec![many.tabs[1]],
        ..many
    };
    a.confirm_choice(Action::CloseMany(only), Choice::Save);
    assert!(a.saving);
    a.handle(key(KeyCode::Esc));
    drain(&mut a);
    assert_eq!(a.tabs.len(), 3);
    assert!(a.closing.is_none());
}

#[test]
fn a_tab_that_changes_while_the_question_is_open_is_kept() {
    let mut a = app("aBc");
    a.active = 2;
    a.command("close-left");
    a.tabs[0].document.insert("đến sau").unwrap();
    a.handle(ch('d'));
    assert_eq!(names(&a), "ac", "only the named unsaved tab was given up");
    assert_eq!(a.tabs[0].document.text(), "đến sau");
}

#[test]
fn an_answer_still_streaming_counts_as_unsaved_and_an_agent_tab_stays() {
    let mut a = app("abcd");
    a.active = 1;
    local_ai::fake_streaming(
        &mut a,
        local_ai::AiPhase::Answering,
        Duration::from_millis(500),
    );
    a.tabs[2].ai_action = Some("analyze".into());
    a.active = 3;
    a.command("close-left");
    let many = asks(&a).unwrap().0.clone();
    assert_eq!(many.tabs, [a.tabs[0].id, a.tabs[1].id], "not the Agent's");
    assert_eq!(a.unsaved_names(&many), ["b (AI is answering)"]);
    a.handle(ch('k'));
    assert_eq!(names(&a), "bcd");
    assert!(a.tabs[0].ai_running(), "it streams on");
    a.command("close-left");
    a.handle(ch('d'));
    assert_eq!(names(&a), "cd");
    assert_eq!(
        a.unavailable("close-left"),
        Some("No tabs to close on the left")
    );
}

#[test]
fn the_menu_opens_by_key_right_click_and_from_the_manager() {
    let mut a = app("aBcde");
    a.active = 2;
    let mut t = Terminal::new(TestBackend::new(110, 30)).unwrap();
    let mut draw = |a: &mut App| {
        t.draw(|f| crate::render::draw(f, a)).unwrap();
        let b = t.backend().buffer().clone();
        (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| b[(x, y)].symbol().to_string())
                    .collect::<String>()
                    + "\n"
            })
            .collect::<String>()
    };
    // Alt+Shift+W: this tab's menu, on the first row for several tabs.
    a.handle(more_key());
    let Some(Modal::TabMenu(menu)) = a.modal else {
        panic!("menu expected")
    };
    assert_eq!(menu.selected, 1);
    let shown = draw(&mut a);
    assert!(shown.contains("4 tabs · 1 unsaved"), "{shown}");
    a.handle(more_key());
    assert!(a.modal.is_none(), "the same key closes it");
    // Right-click another tab: the menu is about that one, and the active
    // tab does not change until a row is chosen.
    draw(&mut a);
    let (rect, _) = *a.hits.tabs.iter().find(|(_, i)| *i == 3).unwrap();
    a.handle(click(MouseButton::Right, rect.x + 1, rect.y));
    assert_eq!(a.active, 2);
    draw(&mut a);
    let row = |a: &App, n: usize| {
        let at = a
            .hits
            .modal_actions
            .iter()
            .find(|(_, id)| *id == MENU_CLICKS[n])
            .unwrap()
            .0;
        (at.x + 2, at.y)
    };
    let (x, y) = row(&a, 3);
    a.handle(click(MouseButton::Left, x, y));
    assert_eq!(names(&a), "abcd", "closed what is right of the clicked tab");
    // A click elsewhere closes the menu and does nothing else.
    draw(&mut a);
    a.handle(click(MouseButton::Right, rect.x + 1, rect.y));
    draw(&mut a);
    a.handle(click(MouseButton::Left, 100, 28));
    assert!(a.modal.is_none());
    assert_eq!(names(&a), "abcd");
    // From the manager the menu is about the chosen tab.
    a.active = 0;
    a.command("tabs");
    a.handle(key(KeyCode::End));
    a.handle(more_key());
    let Some(Modal::TabMenu(menu)) = a.modal else {
        panic!("menu expected")
    };
    assert_eq!(menu.tab, a.tabs[3].id);
    a.handle(ch('4'));
    assert!(a.modal.is_some(), "nothing is right of the last tab");
    a.handle(ch('3'));
    a.handle(ch('k'));
    assert_eq!(names(&a), "bd");
    assert_eq!(a.tabs[a.active].title(Locale::En), "d");
}

#[test]
fn the_question_names_the_tabs_and_shows_every_button_at_any_size() {
    for locale in [Locale::En, Locale::Vi] {
        for (width, height) in [(30, 9), (44, 16), (60, 20), (80, 24), (120, 36)] {
            let mut a = app("ABCDe");
            a.config.language = locale;
            for tab in &mut a.tabs {
                tab.document.path = Some(format!("tệp-{}.txt", tab.id).into());
            }
            a.active = 4;
            a.tabs.push(Tab::new(Document::default()));
            a.command("close-others");
            assert_eq!(asks(&a).unwrap().1.len(), 4);
            let mut t = Terminal::new(TestBackend::new(width, height)).unwrap();
            t.draw(|f| crate::render::draw(f, &mut a)).unwrap();
            let buffer = t.backend().buffer();
            for id in ["confirm-save", "confirm-keep", "confirm-accept", "cancel"] {
                let rect = a
                    .hits
                    .modal_actions
                    .iter()
                    .find(|(_, action)| *action == id)
                    .unwrap_or_else(|| panic!("{id} at {width}x{height}"))
                    .0;
                let text: String = (rect.y..rect.bottom())
                    .flat_map(|y| (rect.x..rect.right()).map(move |x| (x, y)))
                    .map(|at| buffer[at].symbol())
                    .collect();
                assert!(
                    !text.contains('…') && text.chars().any(char::is_alphabetic),
                    "{id} at {width}x{height}: {text}"
                );
            }
        }
    }
}

#[test]
fn closing_one_answer_still_arriving_asks_and_only_then_stops_it() {
    use crate::app::local_ai::{AiPhase, fake_streaming};
    // By Ctrl+W, the tab's own x (or F12) and the first row of its menu;
    // also before the first word has arrived.
    let ways: [fn(&mut App); 3] = [
        |a| a.command("close"),
        |a| a.request_close_tab(1),
        |a| {
            a.handle(more_key());
            a.handle(ch('1'));
        },
    ];
    for close in ways {
        for phase in [AiPhase::Waiting, AiPhase::Thinking, AiPhase::Answering] {
            let mut a = app("ab");
            a.active = 1;
            fake_streaming(&mut a, phase, Duration::from_millis(500));
            close(&mut a);
            let Some(Modal::Confirm { choices, .. }) = &a.modal else {
                panic!("{phase:?}: closed without a question");
            };
            assert_eq!(*choices, [Choice::Accept, Choice::Cancel]);
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            terminal
                .draw(|frame| crate::render::draw(frame, &mut a))
                .unwrap();
            let shown = format!("{:?}", terminal.backend().buffer());
            assert!(shown.contains("AI IS ANSWERING"), "{shown}");
            a.handle(key(KeyCode::Esc));
            assert_eq!(names(&a), "ab");
            assert!(!a.message.contains("Cancelling"), "the answer goes on");
            assert!(a.tabs[1].ai_running() && a.ai_job.is_some());
            close(&mut a);
            a.handle(ch('d'));
            assert_eq!(names(&a), "a");
            a.poll_jobs();
            assert!(a.ai_job.is_none(), "stopped with its tab");
        }
    }
}
