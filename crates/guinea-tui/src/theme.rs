use ratatui::style::{Color, Style};
use serde::{Deserialize, Deserializer};

/// The palettes Settings (F9) offers. `theme = "..."` in a config file or
/// `view.toml` picks one; `basic_colors` turns any of them into its nearest
/// 256-color version, and the ANSI and no-color modes still override them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeName {
    /// Deep navy with green, honey amber and warm white (the original look).
    #[default]
    Navy,
    /// Neutral dark grey with mint, violet and sky blue.
    Graphite,
    /// Warm paper background with dark ink, for bright rooms.
    Light,
    /// Black background, white text and saturated accents.
    Contrast,
    /// Your colours from `theme.toml` (F2 `edit-theme`); Navy until it exists.
    Custom,
}

impl ThemeName {
    pub const ALL: [Self; 5] = [
        Self::Navy,
        Self::Graphite,
        Self::Light,
        Self::Contrast,
        Self::Custom,
    ];
    /// The palettes that ship with Guinea Note.
    pub const BUILT_IN: [Self; 4] = [Self::Navy, Self::Graphite, Self::Light, Self::Contrast];

    /// The name written to `view.toml` and accepted in config files.
    pub fn key(self) -> &'static str {
        match self {
            Self::Navy => "navy",
            Self::Graphite => "graphite",
            Self::Light => "light",
            Self::Contrast => "contrast",
            Self::Custom => "custom",
        }
    }

    /// English and Vietnamese labels for Settings.
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Navy => ("Navy", "Xanh đêm"),
            Self::Graphite => ("Graphite", "Than chì"),
            Self::Light => ("Light", "Sáng"),
            Self::Contrast => ("High contrast", "Tương phản"),
            Self::Custom => ("Custom", "Tùy chỉnh"),
        }
    }

    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        let at = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(at + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// Reads a theme name, treating an unknown one (from a newer release, or
    /// a typo) as "not set" so the rest of `view.toml` still loads.
    pub fn lenient<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Self>, D::Error> {
        let name = Option::<String>::deserialize(deserializer)?;
        Ok(name.and_then(|name| Self::ALL.into_iter().find(|t| t.key() == name)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub canvas: Color,
    pub panel: Color,
    pub raised: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub secondary: Color,
    pub warm: Color,
    pub keyword: Color,
    /// Keys in data formats (TOML, YAML, JSON, INI, XML attributes): a cool
    /// blue that stays apart from green strings and amber numbers.
    pub key: Color,
    /// Background fill for other visible occurrences of the selected text
    /// (smart highlighting), distinct from selection (`line`) and surfaces.
    pub occurrence: Color,
    pub danger: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::new(false)
    }
}

impl Theme {
    /// The original navy palette; kept for callers that have no setting.
    pub fn new(basic: bool) -> Self {
        Self::of(ThemeName::Navy, basic)
    }

    pub fn of(name: ThemeName, basic: bool) -> Self {
        match (name, basic) {
            (ThemeName::Navy, true) => Self {
                canvas: Color::Indexed(232),
                panel: Color::Indexed(233),
                raised: Color::Indexed(235),
                line: Color::Indexed(95),
                text: Color::Indexed(230),
                muted: Color::Indexed(144),
                faint: Color::Indexed(101),
                accent: Color::Indexed(114),
                secondary: Color::Indexed(151),
                warm: Color::Indexed(179),
                keyword: Color::Indexed(150),
                key: Color::Indexed(117),
                occurrence: Color::Indexed(23),
                danger: Color::Indexed(216),
            },
            (ThemeName::Navy, false) => Self {
                // A slightly deeper navy, with distinct panel/raised surfaces.
                // Green, honey amber and warm white keep details legible.
                canvas: Color::Rgb(9, 14, 23),
                panel: Color::Rgb(13, 20, 34),
                raised: Color::Rgb(22, 32, 49),
                line: Color::Rgb(112, 90, 67),
                text: Color::Rgb(248, 245, 236),
                muted: Color::Rgb(187, 182, 165),
                faint: Color::Rgb(145, 129, 107),
                accent: Color::Rgb(134, 211, 138),
                secondary: Color::Rgb(189, 217, 179),
                warm: Color::Rgb(219, 173, 91),
                keyword: Color::Rgb(186, 214, 138),
                key: Color::Rgb(130, 196, 236),
                occurrence: Color::Rgb(32, 68, 70),
                danger: Color::Rgb(239, 170, 145),
            },
            (ThemeName::Graphite, false) => Self {
                canvas: Color::Rgb(24, 25, 28),
                panel: Color::Rgb(31, 33, 37),
                raised: Color::Rgb(46, 49, 55),
                line: Color::Rgb(92, 97, 108),
                text: Color::Rgb(232, 233, 236),
                muted: Color::Rgb(172, 176, 184),
                faint: Color::Rgb(128, 133, 143),
                accent: Color::Rgb(126, 210, 165),
                secondary: Color::Rgb(184, 204, 224),
                warm: Color::Rgb(232, 184, 104),
                keyword: Color::Rgb(200, 160, 240),
                key: Color::Rgb(124, 186, 255),
                occurrence: Color::Rgb(42, 68, 86),
                danger: Color::Rgb(242, 139, 130),
            },
            (ThemeName::Light, false) => Self {
                canvas: Color::Rgb(250, 248, 242),
                panel: Color::Rgb(242, 238, 228),
                raised: Color::Rgb(226, 220, 204),
                line: Color::Rgb(170, 152, 122),
                text: Color::Rgb(33, 35, 40),
                muted: Color::Rgb(88, 92, 100),
                faint: Color::Rgb(118, 112, 100),
                accent: Color::Rgb(22, 106, 48),
                secondary: Color::Rgb(52, 98, 80),
                warm: Color::Rgb(134, 78, 0),
                keyword: Color::Rgb(116, 60, 150),
                key: Color::Rgb(16, 92, 164),
                occurrence: Color::Rgb(198, 228, 214),
                danger: Color::Rgb(176, 48, 30),
            },
            (ThemeName::Contrast, false) => Self {
                canvas: Color::Rgb(0, 0, 0),
                panel: Color::Rgb(8, 8, 8),
                raised: Color::Rgb(48, 48, 48),
                line: Color::Rgb(210, 210, 210),
                text: Color::Rgb(255, 255, 255),
                muted: Color::Rgb(224, 224, 224),
                faint: Color::Rgb(178, 178, 178),
                accent: Color::Rgb(96, 255, 128),
                secondary: Color::Rgb(180, 255, 200),
                warm: Color::Rgb(255, 214, 0),
                keyword: Color::Rgb(255, 160, 255),
                key: Color::Rgb(96, 220, 255),
                occurrence: Color::Rgb(0, 82, 96),
                danger: Color::Rgb(255, 112, 112),
            },
            (ThemeName::Custom, false) => {
                crate::keymap::custom_theme().unwrap_or_else(|| Self::of(ThemeName::Navy, false))
            }
            (name, true) => Self::of(name, false).indexed(),
        }
    }

    /// The same palette in the 256-color set: each colour becomes the
    /// nearest entry of the 6×6×6 cube or the grey ramp.
    fn indexed(self) -> Self {
        let map = |color: Color| match color {
            Color::Rgb(r, g, b) => Color::Indexed(nearest_256(r, g, b)),
            other => other,
        };
        Self {
            canvas: map(self.canvas),
            panel: map(self.panel),
            raised: map(self.raised),
            line: map(self.line),
            text: map(self.text),
            muted: map(self.muted),
            faint: map(self.faint),
            accent: map(self.accent),
            secondary: map(self.secondary),
            warm: map(self.warm),
            keyword: map(self.keyword),
            key: map(self.key),
            occurrence: map(self.occurrence),
            danger: map(self.danger),
        }
    }

    pub fn base(self) -> Style {
        Style::default().bg(self.canvas).fg(self.text)
    }
}

/// Nearest xterm 256-color index (16–255) by squared RGB distance.
fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let distance = |(x, y, z): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(x, r) + d(y, g) + d(z, b)
    };
    let level = |v: u8| {
        (0..6)
            .min_by_key(|&i| (i32::from(LEVELS[i]) - i32::from(v)).abs())
            .unwrap_or(0)
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let cube_index = 16 + 36 * ri as u8 + 6 * gi as u8 + bi as u8;
    let average = (u16::from(r) + u16::from(g) + u16::from(b)) / 3;
    let step = (average.saturating_sub(3) / 10).min(23) as u8;
    let grey = 8 + 10 * step;
    if distance((grey, grey, grey)) < distance(cube) {
        232 + step
    } else {
        cube_index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color) -> f64 {
        let Color::Rgb(r, g, b) = color else {
            panic!("truecolor palettes use RGB: {color:?}")
        };
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast(a: Color, b: Color) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_theme_keeps_text_readable_on_its_surfaces() {
        for name in ThemeName::ALL {
            let t = Theme::of(name, false);
            for surface in [t.canvas, t.panel, t.raised] {
                assert!(contrast(t.text, surface) >= 7.0, "{name:?} text");
                for (role, fg) in [
                    ("muted", t.muted),
                    ("accent", t.accent),
                    ("warm", t.warm),
                    ("keyword", t.keyword),
                    ("key", t.key),
                    ("danger", t.danger),
                    ("secondary", t.secondary),
                ] {
                    assert!(
                        contrast(fg, surface) >= 4.5,
                        "{name:?} {role} on {surface:?}: {:.2}",
                        contrast(fg, surface)
                    );
                }
                assert!(contrast(t.faint, surface) >= 3.0, "{name:?} faint");
            }
            // Badges draw the canvas colour on these backgrounds.
            for (role, bg) in [("accent", t.accent), ("warm", t.warm), ("danger", t.danger)] {
                assert!(
                    contrast(t.canvas, bg) >= 4.5,
                    "{name:?} canvas on {role}: {:.2}",
                    contrast(t.canvas, bg)
                );
            }
            // Smart-highlighting occurrence background keeps text crisp and stays
            // distinct from the editor surfaces and selection fill.
            assert!(
                contrast(t.text, t.occurrence) >= 7.0,
                "{name:?} text on occurrence: {:.2}",
                contrast(t.text, t.occurrence)
            );
            for surface in [t.canvas, t.panel, t.raised, t.line] {
                assert_ne!(
                    t.occurrence, surface,
                    "{name:?} occurrence collides with surface"
                );
            }
            // Roles the ANSI mapping tells apart stay distinct.
            let roles = [
                t.canvas,
                t.raised,
                t.text,
                t.accent,
                t.warm,
                t.key,
                t.occurrence,
                t.danger,
            ];
            for (i, a) in roles.iter().enumerate() {
                assert!(!roles[i + 1..].contains(a), "{name:?} repeats {a:?}");
            }
        }
    }

    #[test]
    fn basic_palettes_use_the_256_color_set_only() {
        for name in ThemeName::ALL {
            let t = Theme::of(name, true);
            for color in [
                t.canvas,
                t.panel,
                t.raised,
                t.text,
                t.muted,
                t.faint,
                t.accent,
                t.warm,
                t.key,
                t.occurrence,
                t.danger,
            ] {
                assert!(
                    matches!(color, Color::Indexed(16..=255)),
                    "{name:?} {color:?}"
                );
            }
            assert_ne!(t.canvas, t.text, "{name:?}");
        }
        assert_eq!(nearest_256(0, 0, 0), 16);
        assert_eq!(nearest_256(255, 255, 255), 231);
        assert_eq!(nearest_256(128, 128, 128), 244);
        assert_eq!(nearest_256(255, 0, 0), 196);
    }

    #[test]
    fn theme_names_round_trip_and_unknown_names_are_ignored() {
        #[derive(Deserialize)]
        struct View {
            #[serde(default, deserialize_with = "ThemeName::lenient")]
            theme: Option<ThemeName>,
        }
        for name in ThemeName::ALL {
            let view: View = toml::from_str(&format!("theme = \"{}\"", name.key())).unwrap();
            assert_eq!(view.theme, Some(name));
            assert_eq!(name.next().previous(), name);
        }
        let view: View = toml::from_str("theme = \"solarized\"").unwrap();
        assert_eq!(view.theme, None);
        assert_eq!(toml::from_str::<View>("").unwrap().theme, None);
    }
}
