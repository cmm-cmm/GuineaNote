use crate::i18n::Locale;
use serde::Deserialize;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Stored {
    language: Locale,
}

/// Word wrap is remembered in `view.toml` beside the language preferences, so `preferences.toml`
/// keeps the exact format older releases read with `deny_unknown_fields`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ViewPrefs {
    pub wrap: Option<bool>,
    /// The palette chosen in Settings; an unknown name reads as unset.
    #[serde(default, deserialize_with = "crate::theme::ThemeName::lenient")]
    pub theme: Option<crate::theme::ThemeName>,
    /// Change-history margin; written only when turned off.
    pub change_history: Option<bool>,
    /// Wrap-around tab switching; written only when turned on.
    pub tab_wrap: Option<bool>,
    /// Hot exit; written only when turned off.
    pub hot_exit: Option<bool>,
    /// Auto-close brackets and quotes; written only when turned off.
    pub auto_pair: Option<bool>,
    /// The daily version check; written only when turned off.
    pub update_check: Option<bool>,
    /// The rest of F9 Settings (since 0.3.0): written only when changed
    /// there, so a config file or the defaults otherwise decide.
    pub syntax: Option<bool>,
    pub mouse: Option<bool>,
    pub tab_width: Option<usize>,
    pub recovery: Option<bool>,
    pub session: Option<bool>,
    pub large_file_warning_bytes: Option<u64>,
    #[serde(default, deserialize_with = "lenient_clipboard")]
    pub clipboard: Option<crate::clipboard::Mode>,
}

/// An unknown clipboard mode reads as unset, like an unknown theme.
fn lenient_clipboard<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<crate::clipboard::Mode>, D::Error> {
    let value: Option<String> = Option::deserialize(deserializer)?;
    Ok(value.and_then(|v| crate::clipboard::Mode::from_key(&v)))
}

/// `ai.toml` next to the preferences file: the local AI server choices
/// made in F9 Settings › AI local.
pub fn ai_path(preferences: &Path) -> PathBuf {
    preferences.with_file_name("ai.toml")
}

/// Saved local AI choices; a missing or unreadable file means none.
pub fn load_ai() -> Option<crate::config::AiConfig> {
    path()
        .and_then(|path| std::fs::read_to_string(ai_path(&path)).ok())
        .and_then(|text| toml::from_str(&text).ok())
}

fn ai_file(ai: &crate::config::AiConfig) -> String {
    let quote = |s: &str| toml::Value::String(s.to_string()).to_string();
    let mut text = format!(
        "enabled = {}\nendpoint = {}\nmodel = {}\nshow_thinking = {}\ncontext = {}\n",
        ai.enabled,
        quote(&ai.endpoint),
        quote(&ai.model),
        ai.show_thinking,
        quote(&ai.context)
    );
    if let Some(t) = ai.temperature {
        text.push_str(&format!("temperature = {t}\n"));
    }
    if ai.max_tokens > 0 {
        text.push_str(&format!("max_tokens = {}\n", ai.max_tokens));
    }
    text
}

pub fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("GUINEANOTE_PREFERENCES") {
        return Some(path.into());
    }
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("GuineaNote/preferences.toml"))
    } else if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        Some(PathBuf::from(path).join("guineanote/preferences.toml"))
    } else {
        std::env::var_os("HOME")
            .map(|p| PathBuf::from(p).join(".config/guineanote/preferences.toml"))
    }
}

/// `view.toml` next to the preferences file.
pub fn view_path(preferences: &Path) -> PathBuf {
    preferences.with_file_name("view.toml")
}

pub fn load() -> Result<Option<Locale>, Box<dyn std::error::Error>> {
    let Some(path) = path() else {
        return Ok(None);
    };
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(toml::from_str::<Stored>(&text)?.language)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Remembered view options. A missing or unreadable file only means "use
/// the defaults": a view convenience must never stop the editor starting.
pub fn load_view() -> ViewPrefs {
    path()
        .and_then(|path| std::fs::read_to_string(view_path(&path)).ok())
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

fn language_file(language: Locale) -> String {
    format!(
        "language = \"{}\"\n",
        if language == Locale::Vi { "vi" } else { "en" }
    )
}

fn view_file(view: ViewPrefs) -> String {
    let mut text = view
        .wrap
        .map_or_else(String::new, |wrap| format!("wrap = {wrap}\n"));
    if let Some(theme) = view.theme {
        text.push_str(&format!("theme = \"{}\"\n", theme.key()));
    }
    if let Some(history) = view.change_history {
        text.push_str(&format!("change_history = {history}\n"));
    }
    if let Some(wrap) = view.tab_wrap {
        text.push_str(&format!("tab_wrap = {wrap}\n"));
    }
    if let Some(keep) = view.hot_exit {
        text.push_str(&format!("hot_exit = {keep}\n"));
    }
    if let Some(pair) = view.auto_pair {
        text.push_str(&format!("auto_pair = {pair}\n"));
    }
    for (key, value) in [
        ("syntax", view.syntax),
        ("mouse", view.mouse),
        ("recovery", view.recovery),
        ("session", view.session),
        ("update_check", view.update_check),
    ] {
        if let Some(value) = value {
            text.push_str(&format!("{key} = {value}\n"));
        }
    }
    if let Some(width) = view.tab_width {
        text.push_str(&format!("tab_width = {width}\n"));
    }
    if let Some(bytes) = view.large_file_warning_bytes {
        text.push_str(&format!("large_file_warning_bytes = {bytes}\n"));
    }
    if let Some(mode) = view.clipboard {
        text.push_str(&format!("clipboard = \"{}\"\n", mode.key()));
    }
    text
}

/// Atomic replace: a crash leaves the previous file or the new one.
pub(crate) fn save(path: &Path, contents: &str) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(contents.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// A file still to write: path, contents, and whether finishing it is
/// announced ("Settings saved" after the Settings dialog). View toggles
/// are not: their own message stays, and only a failure is reported.
type PendingWrite = (PathBuf, String, bool);

#[derive(Default)]
pub struct Preferences {
    pub path: Option<PathBuf>,
    pending: Option<(Receiver<Result<(), String>>, bool)>,
    /// Files still to write, one per path; a newer request replaces an
    /// older one for the same file, so rapid changes keep the last value.
    queued: Vec<PendingWrite>,
}
impl Preferences {
    pub fn busy(&self) -> bool {
        self.pending.is_some() || !self.queued.is_empty()
    }
    fn enqueue(&mut self, path: PathBuf, contents: String, announce: bool) {
        self.queued.retain(|(queued, _, _)| *queued != path);
        self.queued.push((path, contents, announce));
    }
    pub fn request(&mut self, language: Locale) {
        if let Some(path) = self.path.clone() {
            self.enqueue(path, language_file(language), true);
        }
    }
    pub fn request_view(&mut self, view: ViewPrefs) {
        if let Some(path) = self.path.as_deref().map(view_path) {
            self.enqueue(path, view_file(view), false);
        }
    }
    pub fn request_ai(&mut self, ai: &crate::config::AiConfig) {
        if let Some(path) = self.path.as_deref().map(ai_path) {
            self.enqueue(path, ai_file(ai), false);
        }
    }
    /// A finished write: `Ok(true)` should be announced, `Ok(false)` not.
    pub fn poll(&mut self) -> Option<Result<bool, String>> {
        let completed = self
            .pending
            .as_ref()
            .and_then(|(rx, announce)| match rx.try_recv() {
                Ok(result) => Some(result.map(|()| *announce)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Settings worker stopped".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            });
        if completed.is_some() {
            self.pending = None;
        }
        if self.pending.is_none() && !self.queued.is_empty() {
            let (path, contents, announce) = self.queued.remove(0);
            let (tx, rx) = mpsc::channel();
            self.pending = Some((rx, announce));
            thread::spawn(move || {
                let _ = tx.send(save(&path, &contents).map_err(|e| e.to_string()));
            });
        }
        completed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(state: &mut Preferences) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while state.busy() {
            state.poll();
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn rapid_changes_keep_last_selected_language() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        let mut state = Preferences {
            path: Some(path.clone()),
            ..Preferences::default()
        };
        state.request(Locale::Vi);
        state.poll();
        state.request(Locale::En);
        drain(&mut state);
        assert_eq!(
            toml::from_str::<Stored>(&std::fs::read_to_string(path).unwrap())
                .unwrap()
                .language,
            Locale::En
        );
    }
    #[test]
    fn persists_only_language_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs/settings.toml");
        save(&path, &language_file(Locale::Vi)).unwrap();
        assert_eq!(
            toml::from_str::<Stored>(&std::fs::read_to_string(&path).unwrap())
                .unwrap()
                .language,
            Locale::Vi
        );
        save(&path, &language_file(Locale::En)).unwrap();
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn view_options_live_beside_the_language_file_in_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        let mut state = Preferences {
            path: Some(path.clone()),
            ..Preferences::default()
        };
        state.request(Locale::Vi);
        state.request_view(ViewPrefs {
            wrap: Some(false),
            theme: None,
            change_history: None,
            tab_wrap: None,
            hot_exit: None,
            auto_pair: None,
            ..ViewPrefs::default()
        });
        state.request_view(ViewPrefs {
            wrap: Some(true),
            theme: Some(crate::theme::ThemeName::Light),
            change_history: Some(false),
            tab_wrap: Some(true),
            hot_exit: Some(false),
            auto_pair: Some(false),
            ..ViewPrefs::default()
        });
        drain(&mut state);
        // The language file keeps the format older releases accept.
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "language = \"vi\"\n"
        );
        let view: ViewPrefs =
            toml::from_str(&std::fs::read_to_string(view_path(&path)).unwrap()).unwrap();
        assert_eq!(
            view,
            ViewPrefs {
                wrap: Some(true),
                theme: Some(crate::theme::ThemeName::Light),
                change_history: Some(false),
                tab_wrap: Some(true),
                hot_exit: Some(false),
                auto_pair: Some(false),
                ..ViewPrefs::default()
            }
        );
        assert_eq!(
            toml::from_str::<ViewPrefs>(
                "wrap = true\ntheme = \"light\"\nchange_history = false\ntab_wrap = true\nhot_exit = false\nauto_pair = false\npage_map = true"
            )
            .unwrap(),
            view
        );
        assert_eq!(
            std::fs::read_to_string(view_path(&path)).unwrap(),
            "wrap = true\ntheme = \"light\"\nchange_history = false\ntab_wrap = true\nhot_exit = false\nauto_pair = false\n"
        );
        // A theme from a newer release keeps the rest of the file.
        assert_eq!(
            toml::from_str::<ViewPrefs>("wrap = true\ntheme = \"aurora\"").unwrap(),
            ViewPrefs {
                wrap: Some(true),
                theme: None,
                change_history: None,
                tab_wrap: None,
                hot_exit: None,
                auto_pair: None,
                ..ViewPrefs::default()
            }
        );
        // The options added with the new Settings window, and ai.toml.
        let more = ViewPrefs {
            syntax: Some(false),
            mouse: Some(false),
            tab_width: Some(2),
            recovery: Some(false),
            session: Some(false),
            update_check: Some(false),
            large_file_warning_bytes: Some(5 * 1024 * 1024),
            clipboard: Some(crate::clipboard::Mode::Osc52),
            ..ViewPrefs::default()
        };
        assert_eq!(toml::from_str::<ViewPrefs>(&view_file(more)).unwrap(), more);
        assert_eq!(
            toml::from_str::<ViewPrefs>("clipboard = \"carrier-pigeon\"").unwrap(),
            ViewPrefs::default()
        );
        let ai = crate::config::AiConfig {
            enabled: true,
            endpoint: "http://127.0.0.1:11434/v1".into(),
            model: "qwen2.5:0.5b \"q4\"".into(),
            temperature: None,
            max_tokens: 512,
            show_thinking: true,
            context: "dịch \"vi\"".into(),
        };
        assert_eq!(
            toml::from_str::<crate::config::AiConfig>(&ai_file(&ai)).unwrap(),
            ai
        );
        // A damaged view file is ignored rather than fatal.
        assert!(toml::from_str::<ViewPrefs>("wrap = 'maybe'").is_err());
    }
}
