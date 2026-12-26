//! Every kind of tab comes back as it was, however the editor ended: quit,
//! a killed terminal window, a second window, a quit before the previous
//! session was back.
use super::*;
use crate::review::ViewMode;
use guinea_core::TextBuffer;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// One user's folders, shared by the editors a test starts.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    fn session(&self) -> PathBuf {
        self.path("session.toml")
    }
    fn prompt(&self, name: &str) -> PathBuf {
        self.path("prompts").join(format!("{name}.prompt.md"))
    }
    /// Starts an editor the way `run` does, without waiting for anything.
    fn begin(&self, files: Vec<PathBuf>, readonly: bool, config: Config) -> App {
        let mut app = crate::session::start(files, readonly, config, Some(&self.session()));
        app.preferences.path = Some(self.path("preferences.toml"));
        app.recovery = crate::recovery::Recovery::start_at(Some(self.path("recovery")));
        app
    }
    fn open_with(&self, files: Vec<PathBuf>) -> App {
        let mut app = self.begin(files, false, Config::default());
        settle(&mut app);
        app
    }
    fn open(&self) -> App {
        self.open_with(Vec::new())
    }
    /// Quits with Ctrl+Q; hot exit must not ask anything.
    fn quit(&self, mut app: App) {
        app.command("quit");
        assert!(app.modal.is_none(), "{}", app.message);
        self.exit(app);
    }
    fn exit(&self, mut app: App) {
        assert!(app.exit, "{}", app.message);
        crate::session::leave(&mut app, &self.session());
        app.recovery.finish().unwrap();
    }
    /// The terminal window is closed (or the process killed) a moment after
    /// the last change: drafts and the session are what the workers wrote.
    fn kill(&self, mut app: App) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.recovery.busy()
            || app
                .tabs
                .iter()
                .any(|t| t.document.is_dirty() && app.recovery_draft_is_old(t.document.id))
        {
            app.poll_jobs();
            assert!(Instant::now() < deadline, "no checkpoint");
            thread::sleep(Duration::from_millis(5));
        }
        let mut live = app.session_file.take().unwrap();
        live.flush(&app);
        app.recovery.abandon();
    }
}

impl App {
    fn recovery_draft_is_old(&self, id: u64) -> bool {
        self.draft_of(id)
            .is_none_or(|draft| self.loaded_drafts.contains(&draft) || !draft.is_file())
    }
}

/// Polls until the files, the drafts and the session are all back.
fn settle(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.poll_jobs();
        if !app.busy() && app.queued.is_empty() && !app.recovery.busy() && app.session.is_none() {
            app.poll_jobs();
            return;
        }
        assert!(Instant::now() < deadline, "restore timed out");
        thread::sleep(Duration::from_millis(2));
    }
}

fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.handle(Event::Key(KeyEvent::new(code, modifiers)));
}

/// Alt+Shift+P, Blank, then `text`.
fn new_prompt(app: &mut App, text: &str) {
    press(
        app,
        KeyCode::Char('P'),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    );
    press(app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.is_prompt_tab(app.active));
    if !text.is_empty() {
        app.handle(Event::Paste(text.into()));
    }
}

fn set_value(app: &mut App, name: &str, value: &str) {
    let id = app.tabs[app.active].id;
    app.prompt_values
        .insert(id, BTreeMap::from([(name.into(), value.into())]));
    app.prompt_values_revision += 1;
}

/// (title, text, prompt tab, unsaved) of every tab.
fn shown(app: &App) -> Vec<(String, String, bool, bool)> {
    (0..app.tabs.len())
        .map(|i| {
            let tab = &app.tabs[i];
            (
                tab.title(Locale::En),
                tab.document.text(),
                app.is_prompt_tab(i),
                tab.document.is_dirty(),
            )
        })
        .collect()
}

fn row(title: &str, text: &str, prompt: bool, unsaved: bool) -> (String, String, bool, bool) {
    (title.into(), text.into(), prompt, unsaved)
}

#[test]
fn a_blank_prompt_comes_back_after_quitting_and_after_a_closed_window() {
    for killed in [false, true] {
        let home = Home::new();
        let mut app = home.open();
        new_prompt(&mut app, "");
        if killed {
            home.kill(app);
        } else {
            home.quit(app);
        }
        let mut app = home.open();
        assert_eq!(
            shown(&app),
            [row("prompt-1.prompt.md", "", true, false)],
            "killed: {killed}"
        );
        assert_eq!(app.message, "Previous session reopened: 1 tab(s)");
        assert!(!home.prompt("prompt-1").exists(), "nothing was written");
        // Its name stays taken, and it saves where it was going to be.
        new_prompt(&mut app, "hai");
        assert_eq!(app.tabs[1].title(Locale::En), "prompt-2.prompt.md");
        app.active = 0;
        app.handle(Event::Paste("một".into()));
        app.command("save");
        settle(&mut app);
        assert_eq!(
            std::fs::read_to_string(home.prompt("prompt-1")).unwrap(),
            "một",
            "{}",
            app.message
        );
        home.quit(app);
        assert_eq!(
            shown(&home.open()),
            [
                row("prompt-1.prompt.md", "một", true, false),
                row("prompt-2.prompt.md", "hai", true, true),
            ]
        );
    }
}

#[test]
fn a_prompt_keeps_its_text_values_caret_and_view_however_the_editor_ends() {
    for killed in [false, true] {
        let home = Home::new();
        let mut app = home.open();
        new_prompt(&mut app, "Viết cho {{ai_đó}} e\u{301}x\ndòng hai");
        set_value(&mut app, "ai_đó", "chị \"Lan\"\n👩‍💻");
        app.tabs[app.active].review.mode = ViewMode::Split;
        home.settled_checkpoint(&mut app);
        // Moving the caret changes nothing in the draft.
        app.submit(InputKind::GoToLine, "1:3".into());
        if killed {
            home.kill(app);
        } else {
            home.quit(app);
        }
        let mut app = home.open();
        assert_eq!(
            shown(&app),
            [row(
                "prompt-1.prompt.md",
                "Viết cho {{ai_đó}} e\u{301}x\ndòng hai",
                true,
                true
            )],
            "killed: {killed}"
        );
        assert_eq!(app.document().position(), (0, 2));
        assert_eq!(app.tabs[0].review.mode, ViewMode::Split);
        let values = &app.prompt_values[&app.tabs[0].id];
        assert_eq!(values["ai_đó"], "chị \"Lan\"\n👩‍💻");
        let stats = app.prompt_stats().unwrap();
        assert_eq!((stats.variables, stats.missing), (1, 0));
        app.command("save");
        settle(&mut app);
        assert!(home.prompt("prompt-1").is_file(), "{}", app.message);
        // Saved: a clean file tab now, still with its values.
        home.quit(app);
        let app = home.open();
        assert!(app.is_prompt_tab(0) && !app.document().is_dirty());
        assert_eq!(app.prompt_values[&app.tabs[0].id]["ai_đó"], values_text());
    }
}

fn values_text() -> &'static str {
    "chị \"Lan\"\n👩‍💻"
}

impl Home {
    fn settled_checkpoint(&self, app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.draft_of(app.document().id).is_none() || app.recovery.busy() {
            app.poll_jobs();
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_closed_window_brings_every_tab_back_in_order_and_on_its_file() {
    let home = Home::new();
    let (edited, clean) = (home.path("edited.txt"), home.path("clean.csv"));
    std::fs::write(&edited, "gốc\r\n").unwrap();
    std::fs::write(&clean, "a,b\n1,2\n").unwrap();
    let mut app = home.open_with(vec![edited.clone(), clean]);
    app.active = 0;
    app.handle(Event::Paste("mới ".into()));
    app.new_blank();
    app.handle(Event::Paste("ghi chú".into()));
    new_prompt(&mut app, "prompt");
    app.new_blank(); // Nothing to bring back.
    app.active = 2;
    let untitled = app.tabs[2].title(Locale::En);
    home.kill(app);

    let mut app = home.open();
    assert_eq!(
        shown(&app),
        [
            row("edited.txt", "mới gốc\r\n", false, true),
            row("clean.csv", "a,b\n1,2\n", false, false),
            row(&untitled, "ghi chú", false, true),
            row("prompt-1.prompt.md", "prompt", true, true),
        ]
    );
    assert_eq!(app.active, 2);
    assert_eq!(
        app.message,
        "Previous session reopened: 4 tab(s), 3 unsaved"
    );
    // The next Untitled does not repeat a restored number.
    app.new_blank();
    assert_ne!(app.tabs[4].title(Locale::En), untitled);
    // Ctrl+S still refuses a file that changed after the window closed.
    std::fs::write(&edited, "nơi khác").unwrap();
    app.active = 0;
    app.command("save");
    settle(&mut app);
    assert_eq!(std::fs::read_to_string(&edited).unwrap(), "nơi khác");
    assert!(app.document().is_dirty());
    // Killed again right after: the drafts have moved to a new store.
    home.kill(app);
    assert_eq!(shown(&home.open()).len(), 4);
}

#[test]
fn without_a_session_file_a_recovered_prompt_is_still_a_prompt() {
    let home = Home::new();
    let saved = home.path("saved.prompt.md");
    std::fs::write(&saved, "trên đĩa").unwrap();
    let mut app = home.open_with(vec![saved.clone()]);
    app.handle(Event::Paste("sửa ".into()));
    new_prompt(&mut app, "chưa lưu {{x}}");
    home.kill(app);
    std::fs::remove_file(home.session()).unwrap();

    let mut app = home.open();
    let mut tabs = shown(&app);
    tabs.sort();
    assert_eq!(
        tabs,
        [
            row("prompt-1.prompt.md", "chưa lưu {{x}}", true, true),
            row("saved.prompt.md", "sửa trên đĩa", true, true),
        ],
        "both prompts, no empty start tab"
    );
    let of = |app: &App, name: &str| {
        app.tabs
            .iter()
            .position(|t| t.title(Locale::En) == name)
            .unwrap()
    };
    // Never written before: it goes on as that file.
    app.active = of(&app, "prompt-1.prompt.md");
    app.command("save");
    settle(&mut app);
    assert!(home.prompt("prompt-1").is_file(), "{}", app.message);
    // One with a file on disk still asks where to save.
    app.active = of(&app, "saved.prompt.md");
    assert!(app.document().path.is_none());
    app.command("save");
    assert!(matches!(app.modal, Some(Modal::FilePicker(_))));
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), "trên đĩa");
}

#[test]
fn a_second_window_that_quits_last_does_not_orphan_the_first_ones_prompt() {
    let home = Home::new();
    let note = home.path("note.txt");
    std::fs::write(&note, "x").unwrap();
    let mut first = home.open();
    let second = home.open_with(vec![note]);
    new_prompt(&mut first, "việc {{a}}");
    set_value(&mut first, "a", "1");
    home.quit(first);
    home.quit(second);
    let app = home.open();
    assert_eq!(
        shown(&app),
        [
            row("note.txt", "x", false, false),
            row("prompt-1.prompt.md", "việc {{a}}", true, true),
        ]
    );
    assert_eq!(app.prompt_values[&app.tabs[1].id]["a"], "1");
    // Closing the tab for good forgets it.
    let mut app = app;
    app.close_at(1);
    home.quit(app);
    assert_eq!(shown(&home.open()).len(), 1);
}

#[test]
fn a_window_still_open_keeps_its_drafts_and_is_not_reported_as_missing() {
    let home = Home::new();
    let mut first = home.open();
    new_prompt(&mut first, "đang mở");
    home.settled_checkpoint(&mut first);
    let mut live = first.session_file.take().unwrap();
    live.flush(&first);
    let second = home.open();
    assert_eq!(shown(&second), [row("Untitled 1", "", false, false)]);
    assert!(!second.message.contains("skipped"), "{}", second.message);
    home.quit(second);
    // The first window crashes later: the session still names its draft.
    first.recovery.abandon();
    assert_eq!(
        shown(&home.open()),
        [row("prompt-1.prompt.md", "đang mở", true, true)]
    );
}

#[test]
fn files_named_at_start_open_beside_the_kept_prompt() {
    let home = Home::new();
    let note = home.path("note.txt");
    std::fs::write(&note, "x").unwrap();
    let mut app = home.open();
    new_prompt(&mut app, "giữ");
    home.quit(app);
    let app = home.open_with(vec![note]);
    let mut tabs = shown(&app);
    tabs.sort();
    assert_eq!(
        tabs,
        [
            row("note.txt", "x", false, false),
            row("prompt-1.prompt.md", "giữ", true, true),
        ]
    );
}

#[test]
fn a_discarded_prompt_does_not_come_back() {
    let home = Home::new();
    let mut app = home.open();
    app.config.hot_exit = false;
    new_prompt(&mut app, "bỏ");
    home.settled_checkpoint(&mut app);
    app.command("quit");
    assert!(matches!(app.modal, Some(Modal::Confirm { .. })));
    press(&mut app, KeyCode::Char('d'), KeyModifiers::NONE);
    assert!(app.exit);
    crate::session::leave(&mut app, &home.session());
    app.recovery.finish().unwrap();
    drop(app);
    let app = home.open();
    assert_eq!(shown(&app), [row("Untitled 1", "", false, false)]);
    assert!(!app.message.contains("skipped"), "{}", app.message);
}

#[test]
fn an_ai_answer_comes_back_as_the_answer_of_its_prompt() {
    let home = Home::new();
    let mut app = home.open();
    new_prompt(&mut app, "hỏi");
    let prompt = app.tabs[0].id;
    for (name, text) in [("prompt-1", "# Đáp"), ("sửa", "đã sửa")] {
        let mut document = Document::from_text("");
        document.insert(text).unwrap();
        let mut tab = Tab::new(document);
        tab.title_override = Some(format!("AI · {name}"));
        tab.review.mode = ViewMode::Review;
        let answer = crate::session::Answer {
            name: name.into(),
            model: "m".into(),
            prompt: None,
            untouched: true,
            context: "translate".into(),
            took: Some(3.5),
        };
        local_ai::restore_answer(&mut tab, answer);
        tab.local_ai.as_mut().unwrap().source = Some(prompt);
        app.tabs.push(tab);
    }
    app.tabs[2].document.insert("!").unwrap(); // Edited since it came.
    // The answer is stored before its prompt.
    app.tabs.swap(0, 1);
    app.active = 0;
    home.quit(app);

    let app = home.open();
    assert_eq!(
        shown(&app),
        [
            row("AI · prompt-1", "# Đáp", false, true),
            row("prompt-1.prompt.md", "hỏi", true, true),
            row("AI · sửa", "đã sửa!", false, true),
        ]
    );
    assert_eq!(app.active, 0);
    assert_eq!(app.tabs[0].review.mode, ViewMode::Review);
    assert_eq!(
        document_language(&app.tabs[0].document),
        guinea_syntax::Language::Markdown
    );
    let first = app.tabs[0].local_ai.as_ref().unwrap();
    assert_eq!(first.source, Some(app.tabs[1].id));
    assert!(!first.running);
    assert_eq!(first.finished, Some(app.tabs[0].document.revision()));
    let second = app.tabs[2].local_ai.as_ref().unwrap();
    assert_eq!(second.source, Some(app.tabs[1].id));
    assert_eq!(second.finished, None, "an edited answer is not overwritten");
}

#[test]
fn quitting_before_everything_is_back_loses_nothing() {
    let home = Home::new();
    let files: Vec<PathBuf> = (0..4)
        .map(|n| {
            let path = home.path(&format!("f{n}.prompt.md"));
            std::fs::write(&path, format!("{n}")).unwrap();
            path
        })
        .collect();
    let mut app = home.open_with(files);
    app.active = 1;
    new_prompt(&mut app, "chưa lưu");
    new_prompt(&mut app, "");
    app.active = 2;
    let before = shown(&app);
    home.quit(app);
    // Quit at once: neither the files nor the drafts have arrived.
    let mut app = home.begin(Vec::new(), false, Config::default());
    app.keep_and_exit();
    home.exit(app);
    // Quit after the first file only, with something typed meanwhile.
    let mut app = home.begin(Vec::new(), false, Config::default());
    app.poll_jobs();
    app.start_workers();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.tabs.iter().any(|t| t.document.text() == "0") {
        app.poll_jobs();
        assert!(Instant::now() < deadline);
    }
    app.new_blank();
    app.document_mut().insert("gõ vội").unwrap();
    app.keep_and_exit();
    home.exit(app);
    let mut app = home.open();
    assert_eq!(app.active, 2);
    let last = app.tabs.pop().unwrap();
    assert_eq!(last.document.text(), "gõ vội");
    assert_eq!(shown(&app), before);
}

#[test]
fn a_read_only_launch_keeps_the_unsaved_tabs_it_found() {
    let home = Home::new();
    let mut app = home.open();
    new_prompt(&mut app, "giữ");
    home.quit(app);
    let mut app = home.begin(Vec::new(), true, Config::default());
    settle(&mut app);
    assert!(app.document().readonly);
    home.quit(app);
    assert_eq!(
        shown(&home.open()),
        [row("prompt-1.prompt.md", "giữ", true, true)]
    );
}

#[test]
fn older_and_damaged_sessions_still_open() {
    let home = Home::new();
    let file = home.path("a.prompt.md");
    std::fs::write(&file, "x").unwrap();
    std::fs::write(
        home.session(),
        format!(
            "version = 2\nactive = 0\nactive_tab = 0\n[[files]]\npath = {:?}\nline = 0\ncolumn = 1\nat = 0\n",
            file.to_str().unwrap()
        ),
    )
    .unwrap();
    let app = home.open();
    assert_eq!(shown(&app), [row("a.prompt.md", "x", true, false)]);
    assert_eq!(app.document().position(), (0, 1));
    drop(app);
    std::fs::write(home.session(), "version = [").unwrap();
    assert_eq!(shown(&home.open()), [row("Untitled 1", "", false, false)]);
}

#[test]
fn the_session_file_follows_the_tabs_without_writing_when_nothing_changed() {
    let home = Home::new();
    let mut app = home.open();
    new_prompt(&mut app, "");
    let mut live = app.session_file.take().unwrap();
    live.flush(&app);
    let first = std::fs::read_to_string(home.session()).unwrap();
    assert!(first.contains("prompt-1.prompt.md"), "{first}");
    std::fs::remove_file(home.session()).unwrap();
    live.flush(&app);
    assert!(!home.session().exists(), "unchanged tabs are not rewritten");
    app.close_at(0);
    live.flush(&app);
    assert!(
        !std::fs::read_to_string(home.session())
            .unwrap()
            .contains("prompt-1")
    );
    assert!(Path::new(&home.session()).is_file());
    assert_eq!(app.document().buffer().len_chars(), 0);
}
