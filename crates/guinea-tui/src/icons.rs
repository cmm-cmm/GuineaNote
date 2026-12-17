#[derive(Clone, Copy)]
pub(crate) enum NerdIcon {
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
}

impl NerdIcon {
    /// Code points from Nerd Fonts Symbols Only v3.5.1.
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
        }
    }

    pub(crate) const fn symbol(self, enabled: bool, fallback: &'static str) -> &'static str {
        if enabled { self.glyph() } else { fallback }
    }

    pub(crate) fn label(self, enabled: bool, text: &str) -> String {
        if enabled {
            format!("{} {text}", self.glyph())
        } else {
            text.into()
        }
    }
}
