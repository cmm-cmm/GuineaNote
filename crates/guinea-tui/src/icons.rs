//! The built-in icon set.
//!
//! Guinea Note draws its interface with one icon set, the Nerd Fonts symbols
//! (v3), and there is no setting to change it. A terminal cannot load a font
//! from a program, so the terminal profile still decides which font draws the
//! glyphs; the editor only chooses which code points to send. The one
//! automatic exception is a terminal that cannot show them at all (the Linux
//! console and plain VT terminals, the same ones that get ANSI-16 colors):
//! there every icon falls back to its text.
//!
//! The same set is usable in documents: Markdown Review turns `:name:`
//! shortcodes into glyphs, and Mermaid `::icon(fa fa-name)` / `fa:fa-name`
//! show the named glyph. Names come from [`crate::icon_names`].

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Turns glyphs off for terminals that cannot draw them. Set once at
/// startup from the terminal type; not a user preference.
pub(crate) fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Whether glyphs are drawn (true except on the Linux console / VT types).
pub(crate) fn enabled() -> bool {
    #[cfg(test)]
    if TEXT_ONLY.with(std::cell::Cell::get) {
        return false;
    }
    ENABLED.load(Ordering::Relaxed)
}

#[cfg(test)]
thread_local! {
    static TEXT_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tests draw the text fallback on this thread only (tests run in parallel).
#[cfg(test)]
pub(crate) fn set_text_only_for_test(text_only: bool) {
    TEXT_ONLY.with(|cell| cell.set(text_only));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    File,
    Folder,
    Search,
    Review,
    Settings,
    Terminal,
    Picture,
    Diagram,
    Info,
    Help,
    Warning,
    New,
    Save,
    Close,
    Previous,
    Next,
    Tabs,
    Switch,
    Lock,
    Check,
    Language,
    Palette,
    Wrap,
    History,
    Font,
    Edit,
    Tip,
    Important,
    Caution,
    Quote,
}

impl Icon {
    /// Code points from Nerd Fonts Symbols v3 (Octicons and Font Awesome).
    pub(crate) const fn glyph(self) -> &'static str {
        match self {
            Self::File => "\u{f4a5}",
            Self::Folder => "\u{f4d4}",
            Self::Search => "\u{f422}",
            Self::Review => "\u{f441}",
            Self::Settings => "\u{f423}",
            Self::Terminal => "\u{f489}",
            Self::Picture => "\u{f4e5}",
            Self::Diagram => "\u{f437}",
            Self::Info => "\u{f449}",
            Self::Help => "\u{f420}",
            Self::Warning => "\u{f421}",
            Self::New => "\u{f44d}",
            Self::Save => "\u{f0c7}",
            Self::Close => "\u{f467}",
            Self::Previous => "\u{f47d}",
            Self::Next => "\u{f460}",
            Self::Tabs => "\u{f451}",
            Self::Switch => "\u{f443}",
            Self::Lock => "\u{f456}",
            Self::Check => "\u{f42e}",
            Self::Language => "\u{f1ab}",
            Self::Palette => "\u{f48f}",
            Self::Wrap => "\u{f1dd}",
            Self::History => "\u{f464}",
            Self::Font => "\u{f528}",
            Self::Edit => "\u{f448}",
            Self::Tip => "\u{f400}",
            Self::Important => "\u{f50a}",
            Self::Caution => "\u{f46e}",
            Self::Quote => "\u{f453}",
        }
    }

    /// The glyph, or `fallback` where glyphs cannot be drawn.
    pub(crate) fn symbol(self, fallback: &'static str) -> &'static str {
        if enabled() { self.glyph() } else { fallback }
    }

    /// [`Icon::label`] when `show` (e.g. there is room), else plain `text`.
    pub(crate) fn label_when(self, show: bool, text: &str) -> String {
        if show { self.label(text) } else { text.into() }
    }

    /// `glyph text`, or just `text` where glyphs cannot be drawn.
    pub(crate) fn label(self, text: &str) -> String {
        if enabled() {
            format!("{} {text}", self.glyph())
        } else {
            text.into()
        }
    }
}

/// Short names for `:name:` shortcodes, each pointing at a full name.
/// Sorted by short name.
const ALIASES: &[(&str, &str)] = &[
    ("alert", "oct_alert"),
    ("apple", "fa_apple"),
    ("bell", "fa_bell"),
    ("bolt", "fa_bolt"),
    ("book", "fa_book"),
    ("bookmark", "fa_bookmark"),
    ("bug", "fa_bug"),
    ("calendar", "fa_calendar"),
    ("car", "fa_car"),
    ("caution", "oct_stop"),
    ("chart", "fa_bar_chart"),
    ("check", "fa_check"),
    ("clock", "fa_clock"),
    ("cloud", "fa_cloud"),
    ("code", "fa_code"),
    ("comment", "fa_comment"),
    ("cross", "fa_xmark"),
    ("database", "fa_database"),
    ("done", "fa_circle_check"),
    ("download", "fa_download"),
    ("edit", "fa_pencil"),
    ("eye", "oct_eye"),
    ("file", "oct_file"),
    ("fire", "fa_fire"),
    ("flag", "fa_flag"),
    ("folder", "fa_folder"),
    ("gear", "fa_gear"),
    ("git", "fa_git"),
    ("github", "fa_github"),
    ("heart", "fa_heart"),
    ("home", "fa_home"),
    ("hourglass", "fa_hourglass"),
    ("idea", "fa_lightbulb"),
    ("image", "fa_image"),
    ("important", "oct_report"),
    ("info", "fa_info_circle"),
    ("key", "fa_key"),
    ("link", "fa_link"),
    ("linux", "fa_linux"),
    ("lock", "fa_lock"),
    ("mail", "fa_envelope"),
    ("minus", "fa_minus"),
    ("moon", "fa_moon"),
    ("no", "fa_ban"),
    ("note", "oct_info"),
    ("pencil", "fa_pencil"),
    ("pin", "oct_pin"),
    ("plus", "fa_plus"),
    ("python", "dev_python"),
    ("question", "fa_question_circle"),
    ("rocket", "fa_rocket"),
    ("rust", "dev_rust"),
    ("search", "fa_search"),
    ("server", "fa_server"),
    ("smile", "fa_face_smile"),
    ("star", "fa_star"),
    ("sun", "fa_sun"),
    ("tag", "fa_tag"),
    ("terminal", "fa_terminal"),
    ("thumbsdown", "fa_thumbs_down"),
    ("thumbsup", "fa_thumbs_up"),
    ("tip", "oct_light_bulb"),
    ("todo", "fa_square_o"),
    ("trash", "fa_trash"),
    ("upload", "fa_upload"),
    ("user", "fa_user"),
    ("users", "fa_users"),
    ("warning", "fa_warning"),
    ("windows", "fa_windows"),
    ("x", "fa_xmark"),
];

fn full(key: &str) -> Option<char> {
    let names = &crate::icon_names::NAMES;
    names
        .binary_search_by(|(name, _)| (*name).cmp(key))
        .ok()
        .and_then(|index| char::from_u32(names[index].1))
}

/// Resolves an icon name: a short name (`rocket`), a Nerd Fonts class with
/// or without `nf-` (`fa-rocket`, `nf-oct-rocket`), or a Font Awesome class
/// list as Mermaid writes it (`fa fa-rocket`, `fa-solid fa-rocket`).
/// `-` and `_` are interchangeable and case is ignored.
pub(crate) fn named(name: &str) -> Option<char> {
    let last = name.split_whitespace().last()?;
    if last.len() > 64 {
        return None;
    }
    let mut key = last.to_ascii_lowercase().replace('-', "_");
    if let Some(rest) = key.strip_prefix("nf_") {
        key = rest.to_string();
    }
    if let Ok(index) = ALIASES.binary_search_by(|(short, _)| (*short).cmp(key.as_str())) {
        return full(ALIASES[index].1);
    }
    full(&key)
}

/// Replaces `:name:` shortcodes in prose with their glyphs. Unknown names
/// and text without a closing colon stay as written, so `10:30:00` or
/// `std::fs` are untouched. Returns the input when nothing changes.
pub(crate) fn expand_shortcodes(text: &str) -> Cow<'_, str> {
    if !enabled() || !text.contains(':') {
        return Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b':' {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while end < bytes.len()
            && end - start <= 64
            && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'-'))
        {
            end += 1;
        }
        if end > start
            && end < bytes.len()
            && bytes[end] == b':'
            && let Some(glyph) = named(&text[start..end])
        {
            out.push_str(&text[copied..i]);
            out.push(glyph);
            copied = end + 1;
            i = end + 1;
        } else {
            i = start;
        }
    }
    if copied == 0 {
        Cow::Borrowed(text)
    } else {
        out.push_str(&text[copied..]);
        Cow::Owned(out)
    }
}

/// Replaces Mermaid's `fa:fa-name` inline icons in a label.
pub(crate) fn expand_mermaid(label: &str) -> Cow<'_, str> {
    if !enabled() || !label.contains("fa:fa-") {
        return Cow::Borrowed(label);
    }
    let mut out = String::new();
    let mut rest = label;
    while let Some(at) = rest.find("fa:fa-") {
        let tail = &rest[at + 3..];
        let len = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(tail.len());
        out.push_str(&rest[..at]);
        match named(&tail[..len]) {
            Some(glyph) => out.push(glyph),
            None => out.push_str(&rest[at..at + 3 + len]),
        }
        rest = &tail[len..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_sorted_and_every_alias_resolves() {
        assert!(ALIASES.windows(2).all(|w| w[0].0 < w[1].0));
        let names = &crate::icon_names::NAMES;
        assert!(names.windows(2).all(|w| w[0].0 < w[1].0));
        for (short, target) in ALIASES {
            assert!(full(target).is_some(), "{short} -> {target}");
        }
    }

    #[test]
    fn names_accept_nerd_font_and_font_awesome_spellings() {
        let rocket = Some('\u{f135}');
        for name in [
            "rocket",
            "fa-rocket",
            "nf-fa-rocket",
            "fa fa-rocket",
            "fa-solid fa-rocket",
            "FA_ROCKET",
        ] {
            assert_eq!(named(name), rocket, "{name}");
        }
        assert_eq!(named("paint-brush"), None);
        assert_eq!(named("fa fa-paint-brush"), Some('\u{f1fc}'));
        assert_eq!(named("oct-light-bulb"), Some('\u{f400}'));
        assert_eq!(named(""), None);
    }

    #[test]
    fn shortcodes_expand_only_known_names() {
        assert_eq!(expand_shortcodes("go :rocket: now"), "go \u{f135} now");
        assert_eq!(expand_shortcodes(":check::x:"), "\u{f00c}\u{f00d}");
        for kept in [
            "10:30:00",
            "std::fs::read",
            ":unknown_icon:",
            "a: b",
            ":",
            "::",
        ] {
            assert!(
                matches!(expand_shortcodes(kept), Cow::Borrowed(_)),
                "{kept}"
            );
        }
        assert_eq!(
            expand_shortcodes("tiếng :star: Việt"),
            "tiếng \u{f005} Việt"
        );
    }

    #[test]
    fn mermaid_inline_icons_expand() {
        assert_eq!(expand_mermaid("fa:fa-car Car"), "\u{f1b9} Car");
        assert_eq!(expand_mermaid("x fa:fa-nope y"), "x fa:fa-nope y");
        assert!(matches!(expand_mermaid("plain"), Cow::Borrowed(_)));
    }
}
