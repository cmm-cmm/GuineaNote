use serde::Deserialize;
use std::{fs, path::Path};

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
    /// Language servers start for files whose server is on PATH (F9).
    pub lsp: bool,
    /// Accepted so configs from releases with Page Map still load.
    #[serde(rename = "page_map")]
    pub _page_map: Option<bool>,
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
            lsp: true,
            _page_map: None,
        }
    }
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, Box<dyn std::error::Error>> {
        let config: Self = match path {
            Some(path) => {
                let value: toml::Value = toml::from_str(&fs::read_to_string(path)?)?;
                let explicit_language = value.get("language").is_some();
                let explicit_wrap = value.get("wrap").is_some();
                let explicit_theme = value.get("theme").is_some();
                let explicit_history = value.get("change_history").is_some();
                let explicit_tab_wrap = value.get("tab_wrap").is_some();
                let explicit_hot_exit = value.get("hot_exit").is_some();
                let explicit_auto_pair = value.get("auto_pair").is_some();
                let explicit_lsp = value.get("lsp").is_some();
                let mut config: Self = value.try_into()?;
                if !explicit_language && let Some(language) = crate::preferences::load()? {
                    config.language = language;
                }
                let view = crate::preferences::load_view();
                if !explicit_wrap && let Some(wrap) = view.wrap {
                    config.wrap = wrap;
                }
                if !explicit_theme && let Some(theme) = view.theme {
                    config.theme = theme;
                }
                if !explicit_history && let Some(history) = view.change_history {
                    config.change_history = history;
                }
                if !explicit_tab_wrap && let Some(wrap) = view.tab_wrap {
                    config.tab_wrap = wrap;
                }
                if !explicit_hot_exit && let Some(keep) = view.hot_exit {
                    config.hot_exit = keep;
                }
                if !explicit_auto_pair && let Some(pair) = view.auto_pair {
                    config.auto_pair = pair;
                }
                if !explicit_lsp && let Some(lsp) = view.lsp {
                    config.lsp = lsp;
                }
                config
            }
            None => {
                let mut config = Self::default();
                if let Some(language) = crate::preferences::load()? {
                    config.language = language;
                }
                let view = crate::preferences::load_view();
                config.wrap = view.wrap.unwrap_or(config.wrap);
                config.theme = view.theme.unwrap_or(config.theme);
                config.change_history = view.change_history.unwrap_or(config.change_history);
                config.tab_wrap = view.tab_wrap.unwrap_or(config.tab_wrap);
                config.hot_exit = view.hot_exit.unwrap_or(config.hot_exit);
                config.auto_pair = view.auto_pair.unwrap_or(config.auto_pair);
                config.lsp = view.lsp.unwrap_or(config.lsp);
                config
            }
        };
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
