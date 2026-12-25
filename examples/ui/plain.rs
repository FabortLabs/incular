//! The shared look for the examples that use only neutral widgets: the same
//! colors, page and card as `ui/mod.rs`, without Material or the controls.
//!
//! An example mounts it with `#[path = "../ui/plain.rs"] mod plain;`.

#![allow(dead_code)]

use incular::prelude::*;

/// Overrides the system brightness with `light` or `dark`, for screenshots.
const THEME_ENV: &str = "INCULAR_EXAMPLE_THEME";
/// Windows narrower than this get phone margins and stacked rows.
pub const COMPACT_WIDTH: f32 = 600.0;

/// The colors of one brightness and the width class of the window.
#[derive(Clone, Copy)]
pub struct Plain {
    /// The page behind the cards.
    pub canvas: Color,
    pub surface: Color,
    /// A quiet fill for rows, wells and secondary buttons.
    pub fill: Color,
    pub line: Color,
    pub ink: Color,
    pub muted: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub compact: bool,
}

const LIGHT: Plain = Plain {
    canvas: Color::rgba(249, 250, 251, 255),
    surface: Color::WHITE,
    fill: Color::rgba(238, 240, 243, 255),
    line: Color::rgba(230, 232, 236, 255),
    ink: Color::rgba(24, 26, 31, 255),
    muted: Color::rgba(95, 102, 115, 255),
    accent: Color::rgba(43, 98, 227, 255),
    on_accent: Color::WHITE,
    compact: false,
};

const DARK: Plain = Plain {
    canvas: Color::rgba(17, 18, 20, 255),
    surface: Color::rgba(25, 26, 30, 255),
    fill: Color::rgba(38, 40, 46, 255),
    line: Color::rgba(43, 46, 53, 255),
    ink: Color::rgba(236, 237, 240, 255),
    muted: Color::rgba(160, 166, 178, 255),
    accent: Color::rgba(126, 162, 255, 255),
    on_accent: Color::rgba(12, 24, 61, 255),
    compact: false,
};

impl Plain {
    pub fn new(cx: &BuildContext) -> Self {
        let colors = match brightness(cx) {
            Brightness::Light => LIGHT,
            Brightness::Dark => DARK,
        };
        Self {
            compact: cx.viewport().width < COMPACT_WIDTH,
            ..colors
        }
    }

    pub fn heading(&self, text: impl Into<String>) -> Text {
        let size = if self.compact { 24.0 } else { 28.0 };
        Text::new(text).style(
            style(size, FontWeight::W600, self.ink)
                .line_height_multiplier(1.25)
                .letter_spacing(-0.4),
        )
    }

    pub fn title(&self, text: impl Into<String>) -> Text {
        Text::new(text).style(style(15.0, FontWeight::W600, self.ink))
    }

    pub fn body(&self, text: impl Into<String>) -> Text {
        Text::new(text).style(style(14.0, FontWeight::W400, self.ink))
    }

    pub fn note(&self, text: impl Into<String>) -> Text {
        Text::new(text).style(style(13.0, FontWeight::W400, self.muted))
    }

    /// A surface with a hairline border and room around its content.
    pub fn card(&self, child: impl Into<Widget>) -> Widget {
        Container::new()
            .padding(EdgeInsets::all(if self.compact { 16.0 } else { 20.0 }))
            .decoration(
                BoxDecoration::new()
                    .color(self.surface)
                    .border(Border::new(1.0, self.line))
                    .border_radius(BorderRadius::circular(12.0)),
            )
            .child(child)
            .into()
    }

    /// A card with a title, a sentence about what it shows, and the sample.
    pub fn section(&self, title: &str, note: &str, child: impl Into<Widget>) -> Widget {
        self.card(
            Column::new([
                self.title(title).into(),
                self.note(note).into(),
                SizedBox::new().height(12.0).into(),
                child.into(),
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .spacing(4.0),
        )
    }

    /// The label of a button on its rounded surface; the caller adds the press.
    pub fn button_face(&self, label: &str, primary: bool) -> Container {
        let (fill, ink) = if primary {
            (self.accent, self.on_accent)
        } else {
            (self.fill, self.ink)
        };
        Container::new()
            .padding(EdgeInsets::symmetric(14.0, 8.0))
            .decoration(
                BoxDecoration::new()
                    .color(fill)
                    .border_radius(BorderRadius::circular(8.0)),
            )
            .child(Text::new(label).style(style(14.0, FontWeight::W500, ink)))
    }

    /// The page margins.
    pub fn margins(&self) -> EdgeInsets {
        if self.compact {
            EdgeInsets::symmetric(16.0, 24.0)
        } else {
            EdgeInsets::symmetric(32.0, 40.0)
        }
    }

    /// The root of an app: the reading direction, the page color, the default
    /// text style and the safe area of a phone.
    pub fn app(&self, child: impl Into<Widget>) -> Widget {
        let page = Container::new()
            .color(self.canvas)
            .child(SafeArea::new(DefaultTextStyle::new(
                style(14.0, FontWeight::W400, self.ink),
                child,
            )));
        Directionality::new(TextDirection::Ltr, page).into()
    }
}

/// The brightness the system asks for, unless `INCULAR_EXAMPLE_THEME` names one.
pub fn brightness(cx: &BuildContext) -> Brightness {
    match std::env::var(THEME_ENV).as_deref() {
        Ok("dark") => Brightness::Dark,
        Ok("light") => Brightness::Light,
        _ => cx.brightness(),
    }
}

pub fn style(size: f32, weight: FontWeight, color: Color) -> TextStyle {
    TextStyle::new()
        .font_size(size)
        .font_weight(weight)
        .line_height_multiplier(1.45)
        .color(color)
}
