//! New versions of Guinea Note: the daily check, the notice, and the
//! dialog (F2 `check-update`, F9 › About › U, a click on the version) that
//! starts an update.
//!
//! The check runs in a worker, at most once a day, two seconds after the
//! start, and only asks which version is out (`guinea-update`). It is
//! silent unless a newer one exists; `update_check = false` or F9 › About
//! turns it off. Updating itself happens after the editor has closed and
//! the terminal is restored (`src/update.rs`), so the editor only quits the
//! usual way, keeping unsaved tabs.
use super::*;
use guinea_update::{Curl, Error, Install, Version};
use std::{
    path::Path,
    sync::mpsc::TryRecvError,
    time::{SystemTime, UNIX_EPOCH},
};

const DAY: u64 = 24 * 60 * 60;

/// `update.toml` next to the preferences file: when the last successful
/// check was, and what it found.
fn state_path(preferences: &Path) -> PathBuf {
    preferences.with_file_name("update.toml")
}

fn state_text(checked: u64, latest: Version) -> String {
    format!("checked = {checked}\nlatest = \"{latest}\"\n")
}

/// The last check; a missing or damaged file means none.
fn read_state(path: &Path) -> Option<(u64, Version)> {
    let value: toml::Value = toml::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let checked = u64::try_from(value.get("checked")?.as_integer()?).ok()?;
    Some((checked, Version::parse(value.get("latest")?.as_str()?)?))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

type Answer = Result<Version, Error>;

/// What this copy knows about newer versions.
pub struct Updates {
    pub(crate) install: Install,
    pub(crate) current: Version,
    pub(crate) latest: Option<Version>,
    /// The last check asked for by the user failed.
    pub(crate) error: Option<Error>,
    /// A running check, and whether the user asked for it.
    job: Option<(Receiver<Answer>, bool)>,
    /// A newer version still to be named on the status line.
    announce: bool,
    /// Update once the editor has closed.
    pub(crate) on_exit: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            install: Install::Source,
            current: Version::current(),
            latest: None,
            error: None,
            job: None,
            announce: false,
            on_exit: false,
        }
    }
}

impl Updates {
    /// The version to offer, if it is newer than this one.
    pub(crate) fn newer(&self) -> Option<Version> {
        self.latest.filter(|latest| *latest > self.current)
    }

    /// A check the user is waiting for.
    pub(crate) fn asked(&self) -> bool {
        self.job.as_ref().is_some_and(|(_, asked)| *asked)
    }

    /// The dialog's "Latest" line, and whether it is good news.
    pub(crate) fn line(&self, vi: bool) -> (String, bool) {
        let t = |en: &str, vi_text: &str| if vi { vi_text } else { en }.to_string();
        if self.asked() {
            (t("checking…", "đang kiểm tra…"), true)
        } else if self.error.is_some() {
            (t("could not be checked", "không kiểm tra được"), false)
        } else if let Some(version) = self.newer() {
            (
                if vi {
                    format!("{version} · đã có bản mới")
                } else {
                    format!("{version} · a new version is out")
                },
                true,
            )
        } else if let Some(latest) = self.latest {
            (
                if vi {
                    format!("{latest} · bạn đang dùng bản mới nhất")
                } else {
                    format!("{latest} · you have the latest version")
                },
                true,
            )
        } else {
            (t("not checked yet", "chưa kiểm tra"), true)
        }
    }
}

/// The Update dialog. What it shows comes from [`Updates`].
#[derive(Debug, Clone, Default)]
pub struct UpdateDialog {
    /// Settings to go back to on Esc, when opened from F9.
    pub settings: Option<SettingsForm>,
    /// Why "Update now" did not start, or that the command was copied.
    pub note: Option<(String, bool)>,
}

impl App {
    /// At the start: what the last check found, and today's check.
    pub(crate) fn start_updates(&mut self) {
        self.updates.install = guinea_update::detect();
        if let Install::Archive(program) = &self.updates.install
            && cfg!(windows)
        {
            // The program an update replaced was still running then.
            let program = program.clone();
            std::thread::spawn(move || guinea_update::clean_up(&program));
        }
        let automatic = self.config.update_check
            && (guinea_update::OFFICIAL_BUILD || self.updates.install.from_npm());
        if !automatic {
            return;
        }
        let state = self
            .preferences
            .path
            .as_deref()
            .and_then(|path| read_state(&state_path(path)));
        if self.check_due(state, now()) {
            self.check_for_update(false);
        }
    }

    /// Takes the last check's answer; whether another one is due.
    fn check_due(&mut self, state: Option<(u64, Version)>, now: u64) -> bool {
        let Some((checked, latest)) = state else {
            return true;
        };
        self.updates.latest = Some(latest);
        self.updates.announce = self.updates.newer().is_some();
        // A clock set back must not stop the checks.
        checked > now || now - checked >= DAY
    }

    /// Asks for the latest version in a worker.
    fn check_for_update(&mut self, asked: bool) {
        let install = self.updates.install.clone();
        let state = self.preferences.path.as_deref().map(state_path);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if !asked {
                // Not while the first screen and files are being opened.
                std::thread::sleep(Duration::from_secs(2));
            }
            let answer = guinea_update::latest(&install, &Curl);
            if let (Ok(latest), Some(path)) = (&answer, state) {
                // Best effort: without it the next start only asks again.
                let _ = crate::preferences::save(&path, &state_text(now(), *latest));
            }
            let _ = tx.send(answer);
        });
        self.updates.error = None;
        self.updates.job = Some((rx, asked));
        self.redraw = true;
    }

    pub(super) fn poll_updates(&mut self) {
        if let Some((rx, asked)) = &self.updates.job {
            let asked = *asked;
            let answer = match rx.try_recv() {
                Ok(answer) => Some(answer),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(Error::Io("worker stopped".into()))),
            };
            if let Some(answer) = answer {
                self.updates.job = None;
                self.take_update_answer(answer, asked);
            }
        }
        // On the status line once nothing else is about to write there.
        if self.updates.announce
            && self.modal.is_none()
            && !self.busy()
            && self.queued.is_empty()
            && !self.recovery.busy()
        {
            self.updates.announce = false;
            if let Some(version) = self.updates.newer() {
                self.message = self.config.language.render(Msg::UpdateOut(version));
                self.redraw = true;
            }
        }
    }

    fn take_update_answer(&mut self, answer: Answer, asked: bool) {
        match answer {
            Ok(latest) => {
                let known = self.updates.newer();
                self.updates.latest = Some(latest);
                // The dialog already says it to the one who asked.
                self.updates.announce =
                    !asked && self.updates.newer().is_some() && self.updates.newer() != known;
                self.redraw = true;
            }
            // A daily check that fails says nothing; the next start retries.
            Err(error) if asked => {
                self.updates.error = Some(error);
                self.redraw = true;
            }
            Err(_) => {}
        }
    }

    /// F2 `check-update`: always asks again, also with an answer from today.
    pub(crate) fn open_update(&mut self, settings: Option<SettingsForm>) {
        self.check_for_update(true);
        self.modal = Some(Modal::Update(Box::new(UpdateDialog {
            settings,
            note: None,
        })));
        self.redraw = true;
    }

    pub(super) fn update_key(&mut self, mut dialog: Box<UpdateDialog>, key: KeyEvent) {
        self.redraw = true;
        match key.code {
            KeyCode::Esc | KeyCode::F(9) => {
                self.modal = dialog.settings.map(Modal::Settings);
                return;
            }
            KeyCode::Enter => return self.update_primary(dialog),
            KeyCode::Char('c' | 'C') if self.updates.newer().is_some() => {
                self.copy_update_command(&mut dialog)
            }
            KeyCode::Char('r' | 'R') if !self.updates.asked() => {
                dialog.note = None;
                self.check_for_update(true);
            }
            _ => {}
        }
        self.modal = Some(Modal::Update(dialog));
    }

    pub(super) fn update_click(&mut self, action: &str) {
        let Some(Modal::Update(dialog)) = self.modal.take() else {
            return;
        };
        let code = match action {
            "update-primary" => KeyCode::Enter,
            "update-copy" => KeyCode::Char('c'),
            "update-again" => KeyCode::Char('r'),
            _ => KeyCode::Esc,
        };
        self.update_key(dialog, KeyEvent::new(code, KeyModifiers::NONE));
    }

    /// Enter: update, copy the command, or close, whichever the dialog
    /// offers now.
    fn update_primary(&mut self, mut dialog: Box<UpdateDialog>) {
        if self.updates.asked() {
            self.modal = Some(Modal::Update(dialog));
        } else if self.updates.newer().is_none() {
            self.modal = dialog.settings.map(Modal::Settings);
        } else if !self.updates.install.updates_itself() {
            self.copy_update_command(&mut dialog);
            self.modal = Some(Modal::Update(dialog));
        } else if let Err(reason) = self.quit_to_update() {
            dialog.note = Some((self.config.language.tr(reason).into_owned(), false));
            self.modal = Some(Modal::Update(dialog));
        }
    }

    /// Quits for an update, but only when nothing has to be asked: every
    /// tab is saved, or kept for the next start by hot exit.
    fn quit_to_update(&mut self) -> Result<(), &'static str> {
        if self.busy() || self.ai_job.is_some() {
            return Err("Something is still running; update when it is done");
        }
        let unsaved = self
            .tabs
            .iter()
            .any(|t| t.review_source.is_none() && t.document.is_dirty());
        if unsaved && !self.can_keep_unsaved() {
            return Err("Save or close the unsaved tabs first, then update");
        }
        self.updates.on_exit = true;
        self.command("quit");
        // Refused (an AI app is editing …) or a question after all.
        if !self.exit && !self.quit_after_settings {
            self.updates.on_exit = false;
        }
        Ok(())
    }

    fn copy_update_command(&mut self, dialog: &mut UpdateDialog) {
        let Some(version) = self.updates.newer() else {
            return;
        };
        // The dialog shows the same: what is new, or the command to run.
        let text = if self.updates.install.updates_itself() {
            version.page()
        } else {
            self.updates.install.command(version)
        };
        let copied = self.clipboard.copy_out(text);
        let vi = self.config.language == Locale::Vi;
        let note = match (copied, vi) {
            (crate::clipboard::Copied::System, true) => "Đã chép vào bộ nhớ tạm",
            (crate::clipboard::Copied::System, false) => "Copied to the clipboard",
            (crate::clipboard::Copied::Osc52, true) => "Đã chép qua terminal (OSC 52)",
            (crate::clipboard::Copied::Osc52, false) => "Copied through the terminal (OSC 52)",
            (_, true) => "Đã chép vào bộ nhớ nội bộ",
            (_, false) => "Copied to the internal clipboard",
        };
        dialog.note = Some((note.into(), true));
    }
}

/// For the layout audit and tests: a finished check.
#[cfg(test)]
pub(crate) fn fake_check(app: &mut App, install: Install, latest: Result<Version, Error>) {
    app.updates = Updates {
        install,
        current: Version(0, 4, 3),
        ..Updates::default()
    };
    match latest {
        Ok(latest) => app.updates.latest = Some(latest),
        Err(error) => app.updates.error = Some(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new(Vec::new(), false, Config::default());
        app.updates.current = Version(0, 4, 3);
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
    }

    fn dialog(app: &mut App, install: Install, latest: Result<Version, Error>) {
        fake_check(app, install, latest);
        app.modal = Some(Modal::Update(Box::default()));
    }

    fn note(app: &App) -> Option<&(String, bool)> {
        match &app.modal {
            Some(Modal::Update(dialog)) => dialog.note.as_ref(),
            _ => None,
        }
    }

    #[test]
    fn one_check_a_day_and_the_last_answer_is_used_until_then() {
        let newer = Version(0, 5, 0);
        let mut a = app();
        assert!(a.check_due(None, 1000));
        assert!(!a.check_due(Some((1000, newer)), 1000 + DAY - 1));
        assert_eq!(a.updates.newer(), Some(newer));
        assert!(a.check_due(Some((1000, newer)), 1000 + DAY));
        assert!(a.check_due(Some((5000, newer)), 1000), "clock set back");
        // The state left by an update: this is that version now.
        let mut a = app();
        assert!(!a.check_due(Some((1000, Version(0, 4, 3))), 1001));
        assert!(a.updates.newer().is_none() && !a.updates.announce);
    }

    #[test]
    fn the_state_file_round_trips_and_a_damaged_one_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = state_path(&dir.path().join("preferences.toml"));
        assert_eq!(read_state(&path), None);
        std::fs::write(&path, state_text(42, Version(1, 2, 3))).unwrap();
        assert_eq!(read_state(&path), Some((42, Version(1, 2, 3))));
        for damaged in [
            "",
            "checked = -1\nlatest = \"1.2.3\"",
            "checked = 1\nlatest = \"new\"",
            "][",
        ] {
            std::fs::write(&path, damaged).unwrap();
            assert_eq!(read_state(&path), None, "{damaged}");
        }
    }

    #[test]
    fn a_new_version_is_named_once_and_a_failed_daily_check_is_silent() {
        let mut a = app();
        a.message = "before".into();
        a.take_update_answer(Err(Error::Offline), false);
        a.poll_updates();
        assert_eq!(a.message, "before");
        assert!(a.updates.error.is_none());
        a.take_update_answer(Ok(Version(0, 4, 3)), false);
        a.poll_updates();
        assert_eq!(a.message, "before");
        a.take_update_answer(Ok(Version(0, 5, 0)), false);
        a.modal = Some(Modal::Help);
        a.poll_updates();
        assert_eq!(a.message, "before", "waits for the dialog");
        a.modal = None;
        a.poll_updates();
        assert!(a.message.contains("0.5.0"), "{}", a.message);
        a.message = "after".into();
        a.take_update_answer(Ok(Version(0, 5, 0)), false);
        a.poll_updates();
        assert_eq!(a.message, "after");
    }

    #[test]
    fn enter_quits_to_update_only_when_no_text_can_be_lost() {
        let newer = Ok(Version(0, 5, 0));
        let mut a = app();
        dialog(&mut a, Install::NpmGlobal, newer.clone());
        press(&mut a, KeyCode::Enter);
        assert!(a.exit && a.updates.on_exit);
        // Unsaved text and no hot exit (no session here): refused.
        let mut a = app();
        a.document_mut().insert("draft").unwrap();
        assert!(!a.can_keep_unsaved());
        dialog(&mut a, Install::NpmGlobal, newer.clone());
        press(&mut a, KeyCode::Enter);
        assert!(!a.exit && !a.updates.on_exit);
        assert!(note(&a).is_some_and(|(text, ok)| text.contains("Save") && !ok));
        // A quit after that is a plain quit.
        press(&mut a, KeyCode::Esc);
        assert!(a.modal.is_none());
        a.document_mut().undo().unwrap();
        a.command("quit");
        assert!(a.exit && !a.updates.on_exit);
    }

    #[test]
    fn copies_that_cannot_update_themselves_give_the_command() {
        let mut a = app();
        dialog(&mut a, Install::Source, Ok(Version(0, 5, 0)));
        press(&mut a, KeyCode::Enter);
        assert!(!a.exit && note(&a).is_some_and(|(_, ok)| *ok));
        assert!(
            matches!(a.clipboard.paste(), crate::clipboard::Paste::Ready(text) if text.contains("--tag v0.5.0"))
        );
        // Nothing newer: Enter closes, C has nothing to copy.
        let mut a = app();
        dialog(&mut a, Install::Source, Ok(Version(0, 4, 3)));
        press(&mut a, KeyCode::Char('c'));
        assert!(note(&a).is_none());
        press(&mut a, KeyCode::Enter);
        assert!(a.modal.is_none() && !a.exit);
    }

    #[test]
    fn escape_goes_back_to_settings_with_its_choices() {
        let mut a = app();
        let mut form = SettingsForm::of(&a);
        form.wrap = true;
        form.focus = SettingsForm::UPDATE_CHECK;
        fake_check(&mut a, Install::NpmGlobal, Err(Error::Offline));
        a.modal = Some(Modal::Update(Box::new(UpdateDialog {
            settings: Some(form),
            note: None,
        })));
        press(&mut a, KeyCode::Esc);
        assert!(
            matches!(&a.modal, Some(Modal::Settings(form)) if form.wrap && form.focus == SettingsForm::UPDATE_CHECK)
        );
    }

    #[test]
    fn the_daily_check_can_be_turned_off_in_settings() {
        let mut a = app();
        assert!(a.config.update_check);
        let mut form = SettingsForm::of(&a);
        form.focus = SettingsForm::UPDATE_CHECK;
        form.change(true);
        a.modal = Some(Modal::Settings(form));
        press(&mut a, KeyCode::Enter);
        assert!(!a.config.update_check);
        // Off: a start asks nothing.
        a.start_updates();
        assert!(a.updates.job.is_none());
    }
}
