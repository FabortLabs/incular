//! What the views build from: the context they share, text in the studio's
//! sizes, and its buttons and rows.

use super::super::{
    icons,
    localization::{StudioLocale, StudioStrings},
    state::StudioState,
    theme::StudioTheme,
};
use incular::controls::{Button, ButtonStyle, StateColor};
use incular::material::Tooltip;
use incular::prelude::*;
use incular::widgets::EditableText;
use std::rc::Rc;

/// Everything a view reads during one build.
#[derive(Clone)]
pub struct View {
    pub state: Rc<StudioState>,
    pub theme: Rc<StudioTheme>,
    pub locale: StudioLocale,
    pub strings: StudioStrings,
    /// The width of the window.
    pub width: f32,
    /// Whether the window is about as narrow as a phone, which shows one pane
    /// at a time.
    pub compact: bool,
}

impl View {
    /// Interface text in the studio's normal size.
    pub fn text(&self, text: impl Into<String>, color: Color) -> Text {
        self.sized(text, 13.0, color)
    }

    /// Interface text that names what is beside or under it.
    pub fn strong(&self, text: impl Into<String>, color: Color) -> Text {
        self.text(text, color).style(
            TextStyle::new()
                .font_size(13.0)
                .font_weight(FontWeight::W600)
                .color(color),
        )
    }

    /// Supporting text, such as in the status bar.
    pub fn small(&self, text: impl Into<String>, color: Color) -> Text {
        self.sized(text, 12.0, color)
    }

    fn sized(&self, text: impl Into<String>, size: f32, color: Color) -> Text {
        Text::new(text)
            .style(TextStyle::new().font_size(size).color(color))
            .max_lines(Some(1))
            .overflow(TextOverflow::Ellipsis)
    }

    /// The title over a side pane or a group in it.
    pub fn section_title(&self, text: &str) -> Widget {
        Text::new(text.to_uppercase())
            .style(
                TextStyle::new()
                    .font_size(11.0)
                    .font_weight(FontWeight::W600)
                    .letter_spacing(0.5)
                    .color(self.theme.text_muted),
            )
            .into()
    }

    /// Fixed-width text, as in the editor.
    pub fn code_style(&self, size: f32, color: Color) -> TextStyle {
        TextStyle::new()
            .font_size(size)
            .font_family("JetBrains Mono")
            .fallback_families(["SF Mono", "Menlo", "Cascadia Code", "Consolas", "monospace"])
            .color(color)
    }

    /// A hairline between two panes.
    pub fn line(&self, axis: Axis) -> Widget {
        let line = Container::new().color(self.theme.border);
        match axis {
            Axis::Horizontal => line.height(1.0),
            Axis::Vertical => line.width(1.0),
        }
        .into()
    }

    /// A borderless button that shows an icon and names it in a tooltip.
    pub fn icon_button(
        &self,
        icon: &'static str,
        label: &str,
        selected: bool,
        on_click: impl Fn() + 'static,
    ) -> Widget {
        self.sized_icon_button(icon, 17.0, 28.0, label, selected, on_click)
    }

    pub fn sized_icon_button(
        &self,
        icon: &'static str,
        icon_size: f32,
        size: f32,
        label: &str,
        selected: bool,
        on_click: impl Fn() + 'static,
    ) -> Widget {
        let color = if selected {
            self.theme.text_primary
        } else {
            self.theme.text_muted
        };
        let button = Button::with_child(icons::icon(icon, icon_size, color))
            .style(
                self.quiet_style(selected)
                    .fixed_size(Size::new(size, size))
                    .padding(EdgeInsets::ZERO),
            )
            .on_click(on_click);
        Tooltip::new(label, Semantics::new(button).label(label)).into()
    }

    /// A row that fills its pane, for the explorer and other lists.
    pub fn row(
        &self,
        content: impl Into<Widget>,
        selected: bool,
        height: f32,
        on_click: impl Fn() + 'static,
    ) -> Widget {
        Button::with_child(content)
            .style(
                self.quiet_style(selected)
                    .height(height)
                    .alignment(AlignmentDirectional::CENTER_START.resolve(self.locale.direction()))
                    .padding(EdgeInsets::symmetric(8.0, 0.0)),
            )
            .on_click(on_click)
            .into()
    }

    /// A bordered button with a text label.
    pub fn button(&self, label: &str, on_click: impl Fn() + 'static) -> Widget {
        self.choice(label, false, on_click)
    }

    /// One of a few options, filled while it is `selected`.
    pub fn choice(&self, label: &str, selected: bool, on_click: impl Fn() + 'static) -> Widget {
        let theme = &self.theme;
        let (fill, ink, edge) = if selected {
            (theme.accent, theme.on_accent, theme.accent)
        } else {
            (theme.surface_elevated, theme.text_primary, theme.border)
        };
        let hover = if selected { fill } else { theme.surface_hover };
        Button::new(label)
            .style(
                ButtonStyle::new()
                    .background_states(StateColor::new(fill).hovered(hover).pressed(hover))
                    .foreground(ink)
                    .overlay_color(Color::TRANSPARENT)
                    .border(Border::new(1.0, edge))
                    .border_radius(6.0)
                    .height(30.0)
                    .padding(EdgeInsets::symmetric(12.0, 0.0))
                    .text_style(TextStyle::new().font_size(13.0)),
            )
            .on_click(on_click)
            .into()
    }

    fn quiet_style(&self, selected: bool) -> ButtonStyle {
        let theme = &self.theme;
        let rest = if selected {
            theme.surface_active
        } else {
            Color::TRANSPARENT
        };
        let hover = if selected {
            theme.surface_active
        } else {
            theme.surface_hover
        };
        ButtonStyle::new()
            .background_states(
                StateColor::new(rest)
                    .hovered(hover)
                    .pressed(theme.surface_active),
            )
            .foreground(theme.text_secondary)
            .overlay_color(Color::TRANSPARENT)
            .border(Border::new(0.0, Color::TRANSPARENT))
            .border_radius(6.0)
    }

    /// A single-line input that starts with an icon.
    pub fn field(&self, icon: &'static str, input: EditableText) -> Widget {
        let theme = &self.theme;
        let input = input
            .style(TextStyle::new().font_size(13.0).color(theme.text_primary))
            .placeholder_color(theme.text_muted)
            .cursor_color(theme.accent)
            .selection_color(theme.selection)
            .center_single_line_vertically(true)
            .height(32.0);
        Container::new()
            .height(34.0)
            .padding(EdgeInsets::symmetric(10.0, 0.0))
            .decoration(
                BoxDecoration::new()
                    .color(theme.surface_elevated)
                    .border(Border::new(1.0, theme.border))
                    .border_radius(BorderRadius::circular(7.0)),
            )
            .child(
                Row::new([
                    icons::icon(icon, 15.0, theme.text_muted),
                    Expanded::new(input).into(),
                ])
                .spacing(8.0),
            )
            .into()
    }

    /// The icon of a file, colored by its kind.
    pub fn file_icon(&self, path: &str, size: f32) -> Widget {
        let (icon, color) = if path.ends_with(".toml") {
            (icons::SETTINGS, self.theme.text_muted)
        } else {
            (icons::CODE, self.theme.syntax.number)
        };
        icons::icon(icon, size, color)
    }
}
