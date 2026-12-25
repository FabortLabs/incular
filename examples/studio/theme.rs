//! Theme models and color palettes for Incular Studio.

use incular::prelude::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    HighContrast,
}

impl ThemeMode {
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::HighContrast,
            Self::HighContrast => Self::Dark,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::HighContrast => "High Contrast",
        }
    }

    /// The theme with this [`name`](Self::name), or the dark one.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        [Self::Light, Self::HighContrast]
            .into_iter()
            .find(|mode| mode.name() == name)
            .unwrap_or_default()
    }
}

/// Colors of the token classes the highlighter tells apart.
#[derive(Clone, Copy, Debug)]
pub struct SyntaxColors {
    pub keyword: Color,
    pub function: Color,
    pub type_name: Color,
    pub string: Color,
    pub number: Color,
    pub comment: Color,
    pub punctuation: Color,
}

#[derive(Clone, Debug)]
pub struct StudioTheme {
    /// The editor and the active tab.
    pub background: Color,
    /// Side bars, the title bar and the panel.
    pub surface: Color,
    /// Popups and text fields.
    pub surface_elevated: Color,
    pub surface_hover: Color,
    pub surface_active: Color,
    pub border: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub selection: Color,
    pub line_highlight: Color,
    pub warning: Color,
    pub info: Color,
    pub syntax: SyntaxColors,
}

impl StudioTheme {
    #[must_use]
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
            ThemeMode::HighContrast => Self::high_contrast(),
        }
    }

    #[must_use]
    pub fn dark() -> Self {
        Self {
            background: Color::rgba(27, 28, 32, 255),
            surface: Color::rgba(20, 21, 24, 255),
            surface_elevated: Color::rgba(36, 38, 43, 255),
            surface_hover: Color::rgba(33, 35, 40, 255),
            surface_active: Color::rgba(43, 46, 54, 255),
            border: Color::rgba(41, 43, 49, 255),
            text_primary: Color::rgba(230, 232, 237, 255),
            text_secondary: Color::rgba(178, 183, 194, 255),
            text_muted: Color::rgba(134, 140, 153, 255),
            accent: Color::rgba(112, 153, 255, 255),
            on_accent: Color::rgba(12, 22, 54, 255),
            selection: Color::rgba(79, 121, 224, 95),
            line_highlight: Color::rgba(34, 36, 41, 255),
            warning: Color::rgba(230, 178, 87, 255),
            info: Color::rgba(112, 153, 255, 255),
            syntax: SyntaxColors {
                keyword: Color::rgba(199, 146, 234, 255),
                function: Color::rgba(126, 170, 255, 255),
                type_name: Color::rgba(94, 201, 190, 255),
                string: Color::rgba(158, 206, 122, 255),
                number: Color::rgba(240, 168, 104, 255),
                comment: Color::rgba(122, 129, 143, 255),
                punctuation: Color::rgba(160, 167, 181, 255),
            },
        }
    }

    #[must_use]
    pub fn light() -> Self {
        Self {
            background: Color::WHITE,
            surface: Color::rgba(247, 248, 250, 255),
            surface_elevated: Color::WHITE,
            surface_hover: Color::rgba(237, 239, 243, 255),
            surface_active: Color::rgba(226, 232, 245, 255),
            border: Color::rgba(227, 230, 235, 255),
            text_primary: Color::rgba(28, 31, 37, 255),
            text_secondary: Color::rgba(72, 79, 92, 255),
            text_muted: Color::rgba(104, 111, 125, 255),
            accent: Color::rgba(43, 98, 227, 255),
            on_accent: Color::WHITE,
            selection: Color::rgba(43, 98, 227, 55),
            line_highlight: Color::rgba(246, 247, 250, 255),
            warning: Color::rgba(158, 97, 6, 255),
            info: Color::rgba(43, 98, 227, 255),
            syntax: SyntaxColors {
                keyword: Color::rgba(143, 59, 191, 255),
                function: Color::rgba(36, 92, 214, 255),
                type_name: Color::rgba(11, 117, 109, 255),
                string: Color::rgba(47, 122, 47, 255),
                number: Color::rgba(173, 87, 9, 255),
                comment: Color::rgba(107, 114, 128, 255),
                punctuation: Color::rgba(86, 94, 108, 255),
            },
        }
    }

    #[must_use]
    pub fn high_contrast() -> Self {
        let yellow = Color::rgba(255, 224, 64, 255);
        let cyan = Color::rgba(110, 220, 255, 255);
        Self {
            background: Color::BLACK,
            surface: Color::BLACK,
            surface_elevated: Color::rgba(18, 18, 18, 255),
            surface_hover: Color::rgba(45, 45, 45, 255),
            surface_active: Color::rgba(64, 64, 64, 255),
            border: Color::rgba(180, 180, 180, 255),
            text_primary: Color::WHITE,
            text_secondary: Color::rgba(235, 235, 235, 255),
            text_muted: Color::rgba(205, 205, 205, 255),
            accent: yellow,
            on_accent: Color::BLACK,
            selection: Color::rgba(255, 255, 255, 110),
            line_highlight: Color::rgba(28, 28, 28, 255),
            warning: Color::rgba(255, 190, 60, 255),
            info: cyan,
            syntax: SyntaxColors {
                keyword: Color::rgba(255, 160, 255, 255),
                function: cyan,
                type_name: Color::rgba(120, 255, 220, 255),
                string: Color::rgba(180, 255, 140, 255),
                number: Color::rgba(255, 200, 130, 255),
                comment: Color::rgba(190, 190, 190, 255),
                punctuation: Color::WHITE,
            },
        }
    }

    /// Whether the panes are light.
    #[must_use]
    pub fn is_light(&self) -> bool {
        self.background == Color::WHITE
    }
}
