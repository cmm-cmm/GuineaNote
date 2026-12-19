//! Your own keys (`keybindings.toml`) and your own colours (`theme.toml`),
//! both beside `preferences.toml`. F2 `edit-keybindings` / `edit-theme`
//! open them (with a commented template the first time); saving the file
//! applies it at once, and a launch applies it too.
//!
//! keybindings.toml: `"action" = "Ctrl+K"` or `["Ctrl+K", "Alt+K"]`; an
//! empty string or list removes the action's keys. A key you give wins
//! over any default that used it.
//!
//! theme.toml: `base = "navy"` and any colour as `"#rrggbb"`; F9 Settings
//! offers it as the theme "Custom".
use crate::commands::{Binding, COMMANDS, Command};
use crate::theme::{Theme, ThemeName};
use crossterm::event::{KeyCode, KeyModifiers};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(not(test))]
use std::sync::RwLock;

type Overrides = HashMap<&'static str, &'static [Binding]>;

// One keymap and one custom theme for the process. Tests run in parallel
// threads, so there each thread has its own.
#[cfg(not(test))]
static OVERRIDES: RwLock<Option<Overrides>> = RwLock::new(None);
#[cfg(not(test))]
static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(not(test))]
static CUSTOM: RwLock<Option<Theme>> = RwLock::new(None);
#[cfg(test)]
thread_local! {
    static OVERRIDES: std::cell::RefCell<Option<Overrides>> = const { std::cell::RefCell::new(None) };
    static CUSTOM: std::cell::Cell<Option<Theme>> = const { std::cell::Cell::new(None) };
}

fn with_overrides<R>(f: impl FnOnce(Option<&Overrides>) -> R) -> R {
    #[cfg(not(test))]
    {
        // Most people keep the defaults: no lock on every key then.
        if !ACTIVE.load(std::sync::atomic::Ordering::Acquire) {
            return f(None);
        }
        let map = OVERRIDES.read().unwrap_or_else(|e| e.into_inner());
        f(map.as_ref())
    }
    #[cfg(test)]
    OVERRIDES.with(|map| f(map.borrow().as_ref()))
}

fn set_overrides(map: Option<Overrides>) {
    #[cfg(not(test))]
    {
        let active = map.is_some();
        *OVERRIDES.write().unwrap_or_else(|e| e.into_inner()) = map;
        ACTIVE.store(active, std::sync::atomic::Ordering::Release);
    }
    #[cfg(test)]
    OVERRIDES.with(|slot| *slot.borrow_mut() = map);
}

fn set_custom(theme: Theme) {
    #[cfg(not(test))]
    {
        *CUSTOM.write().unwrap_or_else(|e| e.into_inner()) = Some(theme);
    }
    #[cfg(test)]
    CUSTOM.with(|slot| slot.set(Some(theme)));
}

/// `keybindings.toml` beside `preferences` (the preferences file).
pub fn keybindings_path(preferences: Option<&Path>) -> Option<PathBuf> {
    preferences.map(|p| p.with_file_name("keybindings.toml"))
}

/// `theme.toml` beside `preferences`.
pub fn theme_path(preferences: Option<&Path>) -> Option<PathBuf> {
    preferences.map(|p| p.with_file_name("theme.toml"))
}

/// The keys of `command`: yours when set, else the defaults.
pub fn bindings(command: &'static Command) -> &'static [Binding] {
    with_overrides(|map| map.and_then(|map| map.get(command.id).copied())).unwrap_or(command.keys)
}

/// Whether `code`+`modifiers` is one of your keys (so defaults using it
/// step aside).
pub fn claimed(code: KeyCode, modifiers: KeyModifiers) -> bool {
    with_overrides(|map| {
        map.is_some_and(|map| {
            map.values().any(|keys| {
                keys.iter()
                    .any(|b| b.code == code && b.modifiers == modifiers)
            })
        })
    })
}

/// Whether `command` has your keys.
pub fn overridden(command: &Command) -> bool {
    with_overrides(|map| map.is_some_and(|map| map.contains_key(command.id)))
}

/// Parse `Ctrl+Alt+K`, `Shift+F5`, `Alt+Enter` … into a key.
pub fn parse_key(text: &str) -> Result<(KeyCode, KeyModifiers), String> {
    let mut modifiers = KeyModifiers::NONE;
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    // `Ctrl++` is Ctrl with the plus key.
    let (mods, key) = match parts.as_slice() {
        [.., "", ""] => (&parts[..parts.len() - 2], "+"),
        [mods @ .., key] => (mods, *key),
        [] => return Err("empty key".into()),
    };
    for modifier in mods {
        modifiers |= match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => KeyModifiers::CONTROL,
            "alt" | "option" | "meta" => KeyModifiers::ALT,
            "shift" => KeyModifiers::SHIFT,
            other => return Err(format!("unknown modifier \"{other}\"")),
        };
    }
    let lower = key.to_ascii_lowercase();
    let code = match lower.as_str() {
        "enter" | "return" => KeyCode::Enter,
        "tab" => KeyCode::Tab,
        "esc" | "escape" => KeyCode::Esc,
        "space" => KeyCode::Char(' '),
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "insert" | "ins" => KeyCode::Insert,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" | "pgup" => KeyCode::PageUp,
        "pagedown" | "pgdn" => KeyCode::PageDown,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        f if f.len() > 1
            && f.starts_with('f')
            && f[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) =>
        {
            KeyCode::F(f[1..].parse().unwrap_or(1))
        }
        _ => {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_graphic() => KeyCode::Char(c.to_ascii_lowercase()),
                _ => return Err(format!("unknown key \"{key}\"")),
            }
        }
    };
    // A bare character (or Shift+character) would stop that character from
    // being typed.
    if matches!(code, KeyCode::Char(_))
        && !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return Err(format!("\"{text}\" types a character; add Ctrl or Alt"));
    }
    Ok((code, modifiers))
}

/// The label shown for a key: `Ctrl+Alt+K`.
pub fn label(code: KeyCode, modifiers: KeyModifiers) -> String {
    let mut text = String::new();
    if modifiers.contains(KeyModifiers::CONTROL) {
        text.push_str("Ctrl+");
    }
    if modifiers.contains(KeyModifiers::ALT) {
        text.push_str("Alt+");
    }
    if modifiers.contains(KeyModifiers::SHIFT) {
        text.push_str("Shift+");
    }
    match code {
        KeyCode::Char(' ') => text.push_str("Space"),
        KeyCode::Char(c) => text.push(c.to_ascii_uppercase()),
        KeyCode::F(n) => text.push_str(&format!("F{n}")),
        KeyCode::Enter => text.push_str("Enter"),
        KeyCode::Tab => text.push_str("Tab"),
        KeyCode::Esc => text.push_str("Esc"),
        KeyCode::Backspace => text.push_str("Backspace"),
        KeyCode::Delete => text.push_str("Delete"),
        KeyCode::Insert => text.push_str("Insert"),
        KeyCode::Home => text.push_str("Home"),
        KeyCode::End => text.push_str("End"),
        KeyCode::PageUp => text.push_str("PageUp"),
        KeyCode::PageDown => text.push_str("PageDown"),
        KeyCode::Up => text.push_str("Up"),
        KeyCode::Down => text.push_str("Down"),
        KeyCode::Left => text.push_str("Left"),
        KeyCode::Right => text.push_str("Right"),
        other => text.push_str(&format!("{other:?}")),
    }
    text
}

/// What reading a file found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Entries applied.
    pub applied: usize,
    /// Entries skipped, each with why.
    pub skipped: Vec<String>,
}

/// Parse `keybindings.toml` text into overrides and a report.
fn parse_keybindings(text: &str) -> Result<(Overrides, Report), String> {
    let table: toml::Table = toml::from_str(text).map_err(|e| e.message().to_string())?;
    let mut map = Overrides::new();
    let mut report = Report::default();
    for (name, value) in &table {
        let Some(command) = crate::commands::find(name) else {
            report.skipped.push(format!("unknown action \"{name}\""));
            continue;
        };
        let keys: Vec<&str> = match value {
            toml::Value::String(key) if key.trim().is_empty() => Vec::new(),
            toml::Value::String(key) => vec![key.as_str()],
            toml::Value::Array(list) => {
                let mut keys = Vec::new();
                for item in list {
                    match item.as_str() {
                        Some(key) => keys.push(key),
                        None => report.skipped.push(format!("{name}: keys are text")),
                    }
                }
                keys
            }
            _ => {
                report
                    .skipped
                    .push(format!("{name}: give a key as \"Ctrl+K\" or a list"));
                continue;
            }
        };
        let mut bindings = Vec::new();
        for key in keys {
            match parse_key(key) {
                Ok((code, modifiers)) => {
                    let label: &'static str = Box::leak(label(code, modifiers).into_boxed_str());
                    bindings.push(Binding {
                        code,
                        modifiers,
                        label,
                    });
                }
                Err(why) => report.skipped.push(format!("{name}: {why}")),
            }
        }
        map.insert(command.id, Box::leak(bindings.into_boxed_slice()));
        report.applied += 1;
    }
    Ok((map, report))
}

/// Read `text` as keybindings and use them from now on.
pub fn apply_keybindings(text: &str) -> Result<Report, String> {
    let (map, report) = parse_keybindings(text)?;
    set_overrides((!map.is_empty()).then_some(map));
    Ok(report)
}

/// `text` as a TOML string.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A commented template listing every action with its default keys.
pub fn keybindings_template() -> String {
    let mut text = String::from(
        "# Guinea Note keybindings · Phím tắt riêng của Guinea Note\n\
         #\n\
         # Remove the # in front of a line and change its key, then save (Ctrl+S):\n\
         # it applies at once. A key you set wins over a default that used it.\n\
         # Bỏ dấu # trước một dòng, đổi phím rồi lưu (Ctrl+S): áp dụng ngay.\n\
         #\n\
         # Keys: Ctrl+, Alt+, Shift+ with a letter, digit, sign or F1–F12, Enter,\n\
         # Tab, Esc, Space, Backspace, Delete, Insert, Home, End, PageUp,\n\
         # PageDown, Up, Down, Left, Right. Several keys: [\"Ctrl+K\", \"Alt+K\"].\n\
         # No keys: \"\". A letter alone is refused: it would stop typing.\n\n",
    );
    let width = COMMANDS.iter().map(|c| c.id.len()).max().unwrap_or(10) + 2;
    for command in COMMANDS {
        let keys: Vec<String> = command
            .keys
            .iter()
            .map(|b| quoted(&label(b.code, b.modifiers)))
            .collect();
        let value = match keys.len() {
            0 => "\"\"".to_string(),
            1 => keys[0].clone(),
            _ => format!("[{}]", keys.join(", ")),
        };
        let name = format!("\"{}\"", command.id);
        text.push_str(&format!(
            "# {name:<width$} = {value:<24} # {}\n",
            command.en
        ));
    }
    text
}

/// Colour names in `theme.toml`, in the order the template lists them.
const COLOURS: [&str; 14] = [
    "canvas",
    "panel",
    "raised",
    "line",
    "text",
    "muted",
    "faint",
    "accent",
    "secondary",
    "warm",
    "keyword",
    "key",
    "occurrence",
    "danger",
];

fn slot<'a>(theme: &'a mut Theme, name: &str) -> Option<&'a mut ratatui::style::Color> {
    Some(match name {
        "canvas" => &mut theme.canvas,
        "panel" => &mut theme.panel,
        "raised" => &mut theme.raised,
        "line" => &mut theme.line,
        "text" => &mut theme.text,
        "muted" => &mut theme.muted,
        "faint" => &mut theme.faint,
        "accent" => &mut theme.accent,
        "secondary" => &mut theme.secondary,
        "warm" => &mut theme.warm,
        "keyword" => &mut theme.keyword,
        "key" => &mut theme.key,
        "occurrence" => &mut theme.occurrence,
        "danger" => &mut theme.danger,
        _ => return None,
    })
}

fn hex(text: &str) -> Option<ratatui::style::Color> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some(ratatui::style::Color::Rgb(
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    ))
}

/// Parse `theme.toml` text into a palette and a report.
fn parse_theme(text: &str) -> Result<(Theme, Report), String> {
    let table: toml::Table = toml::from_str(text).map_err(|e| e.message().to_string())?;
    let mut report = Report::default();
    let base = match table.get("base") {
        None => ThemeName::Navy,
        Some(value) => match value
            .as_str()
            .and_then(|name| ThemeName::BUILT_IN.into_iter().find(|t| t.key() == name))
        {
            Some(name) => name,
            None => {
                report
                    .skipped
                    .push("base: use navy, graphite, light or contrast".into());
                ThemeName::Navy
            }
        },
    };
    let mut theme = Theme::of(base, false);
    for (name, value) in &table {
        if name == "base" {
            continue;
        }
        let Some(target) = slot(&mut theme, name) else {
            report.skipped.push(format!("unknown colour \"{name}\""));
            continue;
        };
        match value.as_str().and_then(hex) {
            Some(color) => {
                *target = color;
                report.applied += 1;
            }
            None => report
                .skipped
                .push(format!("{name}: write the colour as \"#rrggbb\"")),
        }
    }
    Ok((theme, report))
}

/// Read `text` as the custom theme and use it from now on.
pub fn apply_theme(text: &str) -> Result<Report, String> {
    let (theme, report) = parse_theme(text)?;
    set_custom(theme);
    Ok(report)
}

/// The custom palette, if `theme.toml` was read.
pub fn custom_theme() -> Option<Theme> {
    #[cfg(not(test))]
    {
        *CUSTOM.read().unwrap_or_else(|e| e.into_inner())
    }
    #[cfg(test)]
    CUSTOM.with(std::cell::Cell::get)
}

/// A template holding every colour of `base`.
pub fn theme_template(base: ThemeName) -> String {
    let base = if base == ThemeName::Custom {
        ThemeName::Navy
    } else {
        base
    };
    let mut theme = Theme::of(base, false);
    let mut text = format!(
        "# Guinea Note custom theme · Giao diện riêng của Guinea Note\n\
         #\n\
         # Change any colour (\"#rrggbb\") and save (Ctrl+S): the editor switches\n\
         # to this theme at once. F9 Settings lists it as Custom / Tùy chỉnh.\n\
         # Đổi màu bất kỳ rồi lưu (Ctrl+S): giao diện đổi ngay.\n\
         #\n\
         # base: navy, graphite, light or contrast (colours left out come from it)\n\
         base = \"{}\"\n\n",
        base.key()
    );
    let notes = [
        "window background",
        "panels and dialogs",
        "current line, chosen row",
        "borders, selection",
        "main text",
        "secondary text",
        "hints, line numbers",
        "focus, strings, success",
        "headings, labels",
        "numbers, warnings, unsaved",
        "keywords",
        "keys in data files",
        "other matches of the selection",
        "errors",
    ];
    for (name, note) in COLOURS.iter().zip(notes) {
        let color = slot(&mut theme, name).map(|c| *c);
        if let Some(ratatui::style::Color::Rgb(r, g, b)) = color {
            text.push_str(&format!(
                "{name:<11}= \"#{r:02x}{g:02x}{b:02x}\"   # {note}\n"
            ));
        }
    }
    text
}

/// Read both files at launch; problems are reported, never fatal.
pub fn load_at_start(preferences: Option<&Path>) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(path) = keybindings_path(preferences)
        && let Ok(text) = std::fs::read_to_string(&path)
    {
        match apply_keybindings(&text) {
            Ok(report) if !report.skipped.is_empty() => {
                problems.push(format!("keybindings.toml: {}", report.skipped.join("; ")))
            }
            Ok(_) => {}
            Err(error) => problems.push(format!("keybindings.toml: {error}")),
        }
    }
    if let Some(path) = theme_path(preferences)
        && let Ok(text) = std::fs::read_to_string(&path)
    {
        match apply_theme(&text) {
            Ok(report) if !report.skipped.is_empty() => {
                problems.push(format!("theme.toml: {}", report.skipped.join("; ")))
            }
            Ok(_) => {}
            Err(error) => problems.push(format!("theme.toml: {error}")),
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_parse_and_print() {
        assert_eq!(
            parse_key("Ctrl+Alt+k"),
            Ok((
                KeyCode::Char('k'),
                KeyModifiers::CONTROL | KeyModifiers::ALT
            ))
        );
        assert_eq!(
            parse_key("shift+F5"),
            Ok((KeyCode::F(5), KeyModifiers::SHIFT))
        );
        assert_eq!(
            parse_key("Ctrl++"),
            Ok((KeyCode::Char('+'), KeyModifiers::CONTROL))
        );
        assert_eq!(
            parse_key("Alt+Enter"),
            Ok((KeyCode::Enter, KeyModifiers::ALT))
        );
        assert!(parse_key("K").is_err());
        assert!(parse_key("Shift+K").is_err());
        assert!(parse_key("Hyper+K").is_err());
        assert!(parse_key("Ctrl+F13").is_err());
        assert_eq!(
            label(
                KeyCode::Char('k'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            ),
            "Ctrl+Shift+K"
        );
    }

    #[test]
    fn keybindings_file_reports_what_it_skips() {
        let (map, report) = parse_keybindings(
            "\"go-to-section\" = \"Alt+O\"\n\"save\" = [\"Ctrl+S\", \"F2\"]\n\"word-wrap\" = \"\"\n\"sve\" = \"Ctrl+E\"\n\"split-editor\" = \"E\"\n",
        )
        .unwrap();
        assert_eq!(map["go-to-section"][0].label, "Alt+O");
        assert_eq!(map["save"].len(), 2);
        assert!(map["word-wrap"].is_empty());
        assert_eq!(report.applied, 4);
        assert_eq!(report.skipped.len(), 2, "{:?}", report.skipped);
        assert!(parse_keybindings("\"save\" = ").is_err());
        // The template is valid TOML once uncommented.
        let uncommented: String = keybindings_template()
            .lines()
            .filter(|l| l.starts_with("# \""))
            .map(|l| format!("{}\n", &l[2..]))
            .collect();
        let (map, report) = parse_keybindings(&uncommented).unwrap();
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        assert_eq!(map.len(), COMMANDS.len());
    }

    #[test]
    fn theme_file_overrides_colours_of_its_base() {
        let (theme, report) = parse_theme(
            "base = \"light\"\naccent = \"#ff0000\"\ntext = \"red\"\nglow = \"#000000\"\n",
        )
        .unwrap();
        assert_eq!(theme.accent, ratatui::style::Color::Rgb(255, 0, 0));
        assert_eq!(theme.canvas, Theme::of(ThemeName::Light, false).canvas);
        assert_eq!(report.applied, 1);
        assert_eq!(report.skipped.len(), 2);
        let (theme, report) = parse_theme(&theme_template(ThemeName::Graphite)).unwrap();
        assert!(report.skipped.is_empty());
        assert_eq!(theme, Theme::of(ThemeName::Graphite, false));
    }
}
