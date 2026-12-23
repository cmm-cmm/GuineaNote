use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// `[ai]`: the local AI server (F9 Settings › AI local). Off by default;
/// only `http://` addresses on this computer or the local network (private
/// LAN ranges, local names) are ever called, never the internet.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AiConfig {
    pub enabled: bool,
    pub endpoint: String,
    pub model: String,
    /// None: the server's default.
    pub temperature: Option<f32>,
    /// 0: the server's default.
    pub max_tokens: u32,
    /// Keep reasoning models' thinking so F2 `ai-thinking` can show it in
    /// its own tab. Thinking is never written into the answer tab.
    pub show_thinking: bool,
    /// The context a prompt tab is sent with when its front matter names
    /// none (`default`, `translate`, `prompt` …; see `ai_context.rs`).
    pub context: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint: "http://127.0.0.1:1234/v1".into(),
            model: String::new(),
            temperature: None,
            max_tokens: 0,
            show_thinking: false,
            context: crate::ai_context::DEFAULT.into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub language: crate::i18n::Locale,
    pub tab_width: usize,
    pub large_file_warning_bytes: u64,
    pub syntax: bool,
    /// Removed with the directory explorer; accepted so old configs still load.
    #[serde(rename = "sidebar_width")]
    pub _sidebar_width: Option<u16>,
    pub basic_colors: bool,
    /// Palette: `navy`, `graphite`, `light` or `contrast` (Settings, F9).
    pub theme: crate::theme::ThemeName,
    pub mouse: bool,
    pub recovery: bool,
    /// Reopen the previous session's files when launched without files, and
    /// keep the recent-files list.
    pub session: bool,
    pub no_color: bool,
    pub ansi_colors: bool,
    /// `auto`, `system`, `osc52` or `internal`; see `clipboard.rs`.
    pub clipboard: crate::clipboard::Mode,
    /// Wrap long lines at the editor width instead of scrolling sideways.
    pub wrap: bool,
    /// Change history: mark lines changed since the file was opened (saved)
    /// and lines that differ from the file on disk (unsaved) in the margin.
    pub change_history: bool,
    /// Next/previous tab goes from the last tab to the first (and back);
    /// off by default, so F7 on the last tab stays there.
    pub tab_wrap: bool,
    /// Hot exit: quitting keeps unsaved tabs (as recovery drafts) and the
    /// next launch reopens them as they were, without asking to save. Needs
    /// `session` and `recovery`; on by default.
    pub hot_exit: bool,
    /// Typing an opening bracket adds its closer (and a quote its closing
    /// quote in code); typing a closer steps over one; Backspace in an empty
    /// pair deletes both. On by default; F9 Settings changes it.
    pub auto_pair: bool,
    /// Ask once a day whether a newer version is out (only that question is
    /// sent). On by default; F9 Settings › About changes it.
    pub update_check: bool,
    /// Accepted so configs from releases with Page Map still load.
    #[serde(rename = "page_map")]
    pub _page_map: Option<bool>,
    /// Local AI server (`[ai]` table).
    pub ai: AiConfig,
    /// Keys the `--config` file sets: they win over F9 Settings at the next
    /// start, so Settings marks them.
    #[serde(skip)]
    pub explicit: Vec<String>,
    /// The `--config` file, if one was given.
    #[serde(skip)]
    pub source: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: crate::i18n::Locale::En,
            tab_width: 4,
            large_file_warning_bytes: 10 * 1024 * 1024,
            syntax: true,
            _sidebar_width: None,
            basic_colors: !cfg!(windows)
                && !std::env::var("COLORTERM")
                    .is_ok_and(|value| matches!(value.as_str(), "truecolor" | "24bit")),
            theme: crate::theme::ThemeName::Navy,
            mouse: true,
            recovery: true,
            session: true,
            no_color: std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()),
            ansi_colors: std::env::var("TERM")
                .is_ok_and(|term| matches!(term.as_str(), "linux" | "vt100" | "vt102" | "ansi")),
            clipboard: crate::clipboard::Mode::from_env().unwrap_or_default(),
            wrap: false,
            change_history: true,
            tab_wrap: false,
            // GUINEANOTE_HOT_EXIT=0 turns it off by default (PTY probes that
            // exercise the quit question); a config file or Settings wins.
            hot_exit: std::env::var_os("GUINEANOTE_HOT_EXIT").is_none_or(|value| value != "0"),
            auto_pair: true,
            // GUINEANOTE_UPDATE_CHECK=0 (PTY probes): no network by default.
            update_check: std::env::var_os("GUINEANOTE_UPDATE_CHECK")
                .is_none_or(|value| value != "0"),
            _page_map: None,
            ai: AiConfig::default(),
            explicit: Vec::new(),
            source: None,
        }
    }
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, Box<dyn std::error::Error>> {
        let (mut config, explicit): (Self, Vec<String>) = match path {
            Some(path) => {
                let value: toml::Value = toml::from_str(&fs::read_to_string(path)?)?;
                let explicit = value
                    .as_table()
                    .map(|t| t.keys().cloned().collect())
                    .unwrap_or_default();
                let mut config: Self = value.try_into()?;
                config.source = Some(path.to_path_buf());
                (config, explicit)
            }
            None => (Self::default(), Vec::new()),
        };
        let set = |key: &str| explicit.iter().any(|k| k == key);
        if !set("language")
            && let Some(language) = crate::preferences::load()?
        {
            config.language = language;
        }
        // Remembered F9 choices, unless the config file sets the key.
        let view = crate::preferences::load_view();
        macro_rules! remembered {
            ($($key:literal => $field:ident <- $view:ident),* $(,)?) => {
                $(if !set($key) && let Some(value) = view.$view {
                    config.$field = value;
                })*
            };
        }
        remembered!(
            "wrap" => wrap <- wrap,
            "theme" => theme <- theme,
            "change_history" => change_history <- change_history,
            "tab_wrap" => tab_wrap <- tab_wrap,
            "hot_exit" => hot_exit <- hot_exit,
            "auto_pair" => auto_pair <- auto_pair,
            "update_check" => update_check <- update_check,
            "syntax" => syntax <- syntax,
            "mouse" => mouse <- mouse,
            "tab_width" => tab_width <- tab_width,
            "recovery" => recovery <- recovery,
            "session" => session <- session,
            "large_file_warning_bytes" => large_file_warning_bytes <- large_file_warning_bytes,
            "clipboard" => clipboard <- clipboard,
        );
        if !set("ai")
            && let Some(ai) = crate::preferences::load_ai()
        {
            config.ai = ai;
        }
        config.explicit = explicit;
        if !(1..=16).contains(&config.tab_width) {
            return Err("tab_width must be between 1 and 16".into());
        }
        if config.large_file_warning_bytes == 0 {
            return Err("large_file_warning_bytes must be positive".into());
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_has_safe_defaults_and_rejects_unknown_fields() {
        let config: Config = toml::from_str("tab_width = 8").unwrap();
        // Configs written before the explorer was removed still load.
        let old: Config = toml::from_str("sidebar_width = 30").unwrap();
        assert_eq!(old.tab_width, 4);
        assert_eq!(config.tab_width, 8);
        assert_eq!(config.large_file_warning_bytes, 10 * 1024 * 1024);
        assert!(toml::from_str::<Config>("unknown_key = true").is_err());
        assert!(!config.wrap);
        assert!(config.change_history);
        assert!(
            !toml::from_str::<Config>("change_history = false")
                .unwrap()
                .change_history
        );
        let view: Config = toml::from_str(
            "wrap = true
page_map = true",
        )
        .unwrap();
        assert!(view.wrap);
        assert_eq!(config.theme, crate::theme::ThemeName::Navy);
        assert_eq!(
            toml::from_str::<Config>("theme = \"light\"").unwrap().theme,
            crate::theme::ThemeName::Light
        );
        assert!(toml::from_str::<Config>("theme = \"solarized\"").is_err());
    }
}
