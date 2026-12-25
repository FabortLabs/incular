//! The look the examples share: one neutral Material theme in light and dark,
//! a short type scale, and the page and card every small example sits in.
//!
//! An example mounts it with `#[path = "../ui/mod.rs"] mod ui;`. Copy the
//! directory along with an example to keep its look, or replace [`Ui::page`]
//! with your own layout.
//!
//! The rules: grey surfaces with hairline borders, one blue accent, spacing in
//! steps of 4 px, 8 px corners on controls and 12 px on cards, and headings
//! aligned to the left. Everything comes from [`ThemeData`], so Material
//! widgets and Incular controls follow the theme by themselves.

#![allow(dead_code)]

pub mod icons;
mod plain;

pub use plain::{brightness, style};

use incular::controls_prelude::{Button, ButtonStyle, ButtonVariant, StateColor};
use incular::material::{
    ColorScheme, ComponentThemeData, InputBorder, InputDecorationThemeData, TextField,
    TextFieldStyle, Theme, ThemeData, ThemeDataPatch,
};
use incular::prelude::*;
use incular::widgets::{IntrinsicHeight, internal::TextEditingController};
use plain::COMPACT_WIDTH;
use std::rc::Rc;

/// Two cards sit side by side when they have at least this much room.
const PAIR_WIDTH: f32 = 680.0;

/// Fills for diagrams and samples, readable under white text.
pub const BLUE: Color = Color::rgba(43, 98, 227, 255);
pub const TEAL: Color = Color::rgba(13, 125, 116, 255);
pub const GREEN: Color = Color::rgba(33, 128, 72, 255);
pub const AMBER: Color = Color::rgba(168, 94, 6, 255);
pub const ROSE: Color = Color::rgba(200, 45, 85, 255);
pub const SLATE: Color = Color::rgba(82, 90, 105, 255);
pub const TONES: [Color; 6] = [BLUE, TEAL, AMBER, ROSE, GREEN, SLATE];

/// The theme and the window facts one build of an example needs.
#[derive(Clone)]
pub struct Ui {
    pub theme: Rc<ThemeData>,
    pub colors: ColorScheme,
    /// The page behind the cards.
    pub canvas: Color,
    /// Whether the window is about as narrow as a phone.
    pub compact: bool,
}

impl Ui {
    /// Reads the brightness and the window width; the calling builder runs
    /// again when either changes.
    pub fn new(cx: &BuildContext) -> Self {
        Self::with_brightness(cx, brightness(cx))
    }

    /// The look for a brightness the example chooses itself.
    pub fn with_brightness(cx: &BuildContext, brightness: Brightness) -> Self {
        Self::with_theme(cx, theme(brightness))
    }

    /// The look for another theme, such as [`material`].
    pub fn with_theme(cx: &BuildContext, theme: Rc<ThemeData>) -> Self {
        Self::of(theme, cx.viewport().width < COMPACT_WIDTH)
    }

    /// The look without a window, such as for a tree built in a test.
    pub fn of(theme: Rc<ThemeData>, compact: bool) -> Self {
        let colors = theme.core().color_scheme;
        Self {
            colors,
            canvas: colors.background,
            compact,
            theme,
        }
    }

    pub fn is_dark(&self) -> bool {
        self.colors.brightness == Brightness::Dark
    }

    /// The title of the page.
    pub fn heading(&self, text: impl Into<String>) -> Text {
        let size = if self.compact { 24.0 } else { 28.0 };
        self.text(text, size, FontWeight::W600, self.colors.on_surface)
            .style(
                style(size, FontWeight::W600, self.colors.on_surface)
                    .line_height_multiplier(1.25)
                    .letter_spacing(-0.4),
            )
    }

    /// The title of a card.
    pub fn title(&self, text: impl Into<String>) -> Text {
        self.text(text, 15.0, FontWeight::W600, self.colors.on_surface)
    }

    pub fn body(&self, text: impl Into<String>) -> Text {
        self.text(text, 14.0, FontWeight::W400, self.colors.on_surface)
    }

    /// Emphasized body text, such as the value beside a label.
    pub fn strong(&self, text: impl Into<String>) -> Text {
        self.text(text, 14.0, FontWeight::W500, self.colors.on_surface)
    }

    /// Supporting text.
    pub fn muted(&self, text: impl Into<String>) -> Text {
        self.text(text, 13.0, FontWeight::W400, self.colors.on_surface_variant)
    }

    /// A small label over a value or a group.
    pub fn label(&self, text: impl Into<String>) -> Text {
        self.text(text, 12.0, FontWeight::W500, self.colors.on_surface_variant)
    }

    pub fn text(
        &self,
        text: impl Into<String>,
        size: f32,
        weight: FontWeight,
        color: Color,
    ) -> Text {
        Text::new(text).style(style(size, weight, color))
    }

    /// Fixed-width text for code, keys and numbers in columns.
    pub fn code(&self, text: impl Into<String>) -> Text {
        Text::new(text).style(mono(13.0, self.colors.on_surface))
    }

    /// An outline icon from [`icons`] in the secondary text color.
    pub fn icon(&self, data: &'static str, size: f32) -> Widget {
        icons::icon(data, size, self.colors.on_surface_variant)
    }

    /// A surface with a hairline border and no padding.
    pub fn surface(&self, child: impl Into<Widget>) -> Widget {
        Container::new()
            .decoration(
                BoxDecoration::new()
                    .color(self.colors.surface)
                    .border(self.hairline())
                    .border_radius(BorderRadius::circular(12.0)),
            )
            .child(child)
            .into()
    }

    /// A [`surface`](Self::surface) with padding around its content.
    pub fn card(&self, child: impl Into<Widget>) -> Widget {
        self.surface(Padding::all(if self.compact { 16.0 } else { 20.0 }, child))
    }

    /// A recessed area for a specimen inside a card.
    pub fn well(&self, child: impl Into<Widget>) -> Widget {
        Container::new()
            .padding(EdgeInsets::all(16.0))
            .decoration(
                BoxDecoration::new()
                    .color(self.canvas)
                    .border(self.hairline())
                    .border_radius(BorderRadius::circular(8.0)),
            )
            .child(child)
            .into()
    }

    /// A card with a title, a sentence about what it shows, and the sample.
    pub fn section(
        &self,
        title: impl Into<String>,
        description: impl Into<String>,
        child: impl Into<Widget>,
    ) -> Widget {
        self.card(
            Column::new([
                self.title(title).into(),
                self.muted(description).into(),
                SizedBox::new().height(12.0).into(),
                child.into(),
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .spacing(4.0),
        )
    }

    /// Two cards of the same height side by side, or one above the other when
    /// there is little room.
    pub fn pair(&self, left: Widget, right: Widget) -> Widget {
        let gap = if self.compact { 12.0 } else { 16.0 };
        LayoutBuilder::new(move |_, space| {
            let cards = [left.clone(), right.clone()];
            if space.max_width() < PAIR_WIDTH {
                return Column::new(cards)
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .spacing(gap)
                    .into();
            }
            // Fixed widths rather than `Expanded`: `IntrinsicHeight` measures
            // an expanded child that holds a button at the width of the row.
            let width = (space.max_width() - gap) / 2.0;
            let row = Row::new(cards.map(|card| SizedBox::new().width(width).child(card)))
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(gap);
            Align::new(Alignment::TOP_LEFT, IntrinsicHeight::new(row))
                .height_factor(1.0)
                .into()
        })
        .into()
    }

    /// A small rounded tag in `color` on a pale tint of it.
    pub fn tag(&self, text: impl Into<String>, color: Color) -> Widget {
        let ink = if self.is_dark() {
            color.lerp(&Color::WHITE, 0.55)
        } else {
            color
        };
        Container::new()
            .padding(EdgeInsets::symmetric(8.0, 3.0))
            .decoration(
                BoxDecoration::new()
                    .color(fade(color, if self.is_dark() { 64 } else { 24 }))
                    .border_radius(BorderRadius::circular(6.0)),
            )
            .child(self.text(text, 12.0, FontWeight::W500, ink))
            .into()
    }

    /// A label at the start and its value at the end of a line.
    pub fn fact(&self, label: impl Into<String>, value: impl Into<String>) -> Widget {
        Row::new([
            Expanded::new(self.muted(label)).into(),
            Widget::from(self.strong(value)),
        ])
        .spacing(16.0)
        .into()
    }

    /// A line of a side bar, or of the strip that replaces it on a phone.
    pub fn nav_item(
        &self,
        icon: &'static str,
        label: &str,
        selected: bool,
        on_click: impl Fn() + 'static,
    ) -> Widget {
        let (fill, ink, quiet) = if selected {
            let ink = self.colors.on_primary_container;
            (self.colors.primary_container, ink, ink)
        } else {
            let colors = &self.colors;
            (colors.surface, colors.on_surface, colors.on_surface_variant)
        };
        let content = Row::new([
            icons::icon(icon, 16.0, quiet),
            self.text(label, 14.0, FontWeight::W400, ink).into(),
        ])
        .main_axis_size(if self.compact {
            MainAxisSize::Min
        } else {
            MainAxisSize::Max
        })
        .spacing(10.0);
        let hovered = fill.lerp(&self.colors.on_surface, 0.05);
        Button::with_child(content)
            .style(
                ButtonStyle::new()
                    .variant(ButtonVariant::Ghost)
                    .background_states(StateColor::new(fill).hovered(hovered))
                    .height(30.0)
                    .padding(EdgeInsets::symmetric(10.0, 0.0))
                    .alignment(Alignment::CENTER_LEFT),
            )
            .on_click(on_click)
            .into()
    }

    /// The page of an app with many parts: `content` beside a side bar, or
    /// under one scrolling line of it on a phone. [`side`](Self::side) makes
    /// the bar.
    pub fn shell(&self, side: Widget, content: impl Into<Widget>) -> Widget {
        let side = SingleChildScrollView::new(side);
        if self.compact {
            return self.app(
                Column::new([
                    Container::new()
                        .color(self.colors.surface)
                        .child(side.scroll_direction(Axis::Horizontal))
                        .into(),
                    self.divider(),
                    Widget::from(Expanded::new(content)),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
            );
        }
        let line = Container::new()
            .width(1.0)
            .color(self.colors.outline_variant);
        self.app(
            Row::new([
                Container::new()
                    .width(232.0)
                    .color(self.colors.surface)
                    .child(side)
                    .into(),
                Widget::from(line),
                Expanded::new(content).into(),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
    }

    /// The lines of a side bar: items, and groups with a small label. A phone
    /// shows the items alone.
    pub fn side(
        &self,
        title: &str,
        groups: impl IntoIterator<Item = (&'static str, Vec<Widget>)>,
    ) -> Widget {
        if self.compact {
            let items = groups.into_iter().flat_map(|(_, items)| items);
            let line = Row::new(items).main_axis_size(MainAxisSize::Min);
            return Padding::symmetric(12.0, 8.0, line).into();
        }
        let mut lines = vec![Padding::symmetric(10.0, 6.0, self.title(title)).into()];
        for (group, items) in groups {
            let label = Padding::new(EdgeInsets::only(10.0, 10.0, 10.0, 4.0), self.label(group));
            lines.push(label.into());
            lines.extend(items);
        }
        let lines = Column::new(lines)
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch);
        Padding::symmetric(10.0, 12.0, lines).into()
    }

    /// A text field whose caret and border show the accent while it has focus.
    pub fn field(&self, controller: &TextEditingController, focus: &FocusNode) -> TextField {
        let border = if focus.has_focus() {
            self.colors.primary
        } else {
            self.colors.outline
        };
        TextField::new(controller.clone())
            .focus_node(focus.clone())
            .cursor_color(self.colors.primary)
            .decoration(TextFieldStyle {
                border: Some(Border::new(1.0, border)),
                border_radius: Some(8.0),
                padding: Some(EdgeInsets::symmetric(4.0, 2.0)),
                ..TextFieldStyle::default()
            })
    }

    /// Buttons, tags or other small widgets that wrap onto further lines.
    pub fn flow(&self, children: impl IntoIterator<Item = Widget>) -> Widget {
        Wrap::new(children)
            .spacing(8.0)
            .run_spacing(8.0)
            .cross_axis_alignment(WrapCrossAlignment::Center)
            .into()
    }

    /// Widgets below each other, as wide as the column.
    pub fn stack(&self, children: impl IntoIterator<Item = Widget>) -> Widget {
        Column::new(children)
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .spacing(12.0)
            .into()
    }

    /// The hairline that separates surfaces.
    pub fn hairline(&self) -> Border {
        Border::new(1.0, self.colors.outline_variant)
    }

    pub fn divider(&self) -> Widget {
        Container::new()
            .height(1.0)
            .color(self.colors.outline_variant)
            .into()
    }

    /// A whole small app: a scrolling page with a heading, a sentence about
    /// the example and its sections in one readable column.
    pub fn page(
        &self,
        title: impl Into<String>,
        description: impl Into<String>,
        sections: impl IntoIterator<Item = Widget>,
    ) -> Widget {
        self.app(SingleChildScrollView::new(self.column(
            title,
            description,
            sections,
        )))
    }

    /// The content of [`page`](Self::page), for an app that scrolls or frames
    /// it in its own way.
    pub fn column(
        &self,
        title: impl Into<String>,
        description: impl Into<String>,
        sections: impl IntoIterator<Item = Widget>,
    ) -> Widget {
        let (horizontal, vertical) = if self.compact {
            (16.0, 24.0)
        } else {
            (32.0, 40.0)
        };
        let header = [
            self.heading(title).into(),
            self.text(
                description,
                15.0,
                FontWeight::W400,
                self.colors.on_surface_variant,
            )
            .into(),
            SizedBox::new().height(8.0).into(),
        ];
        let content = Column::new(header.into_iter().chain(sections))
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .spacing(if self.compact { 12.0 } else { 16.0 });
        Align::new(
            Alignment::TOP_CENTER,
            ConstrainedBox::new(
                Constraints::new(0.0, 880.0, 0.0, f32::INFINITY),
                Padding::symmetric(horizontal, vertical, content),
            ),
        )
        .height_factor(1.0)
        .into()
    }

    /// The root of an app: the theme, the reading direction, the page color
    /// and the safe area of a phone.
    pub fn app(&self, child: impl Into<Widget>) -> Widget {
        let page = Container::new()
            .color(self.canvas)
            .child(SafeArea::new(DefaultTextStyle::new(
                style(14.0, FontWeight::W400, self.colors.on_surface),
                child,
            )));
        Directionality::new(TextDirection::Ltr, Theme::new((*self.theme).clone(), page)).into()
    }
}

/// `color` at `alpha` out of 255.
pub const fn fade(color: Color, alpha: u8) -> Color {
    Color::rgba(color.red, color.green, color.blue, alpha)
}

/// A fixed-width style: a common editor font where one is installed, else the
/// platform's.
pub fn mono(size: f32, color: Color) -> TextStyle {
    style(size, FontWeight::W400, color)
        .font_family("JetBrains Mono")
        .fallback_families(["SF Mono", "Menlo", "Cascadia Code", "Consolas", "monospace"])
}

thread_local! {
    static THEMES: [Rc<ThemeData>; 2] = [Brightness::Light, Brightness::Dark]
        .map(|brightness| Rc::new(rounded(material(brightness))));
}

pub fn theme(brightness: Brightness) -> Rc<ThemeData> {
    THEMES.with(|[light, dark]| match brightness {
        Brightness::Light => light.clone(),
        Brightness::Dark => dark.clone(),
    })
}

/// The Material 3 theme of the examples' colors, with Material's own shapes.
pub fn material(brightness: Brightness) -> ThemeData {
    let colors = match brightness {
        Brightness::Light => light(),
        Brightness::Dark => dark(),
    };
    let container = |background, foreground| {
        ComponentThemeData::new()
            .background_color(background)
            .foreground_color(foreground)
    };
    ThemeData::from_color_scheme(colors).copy_with(
        ThemeDataPatch::builder()
            .elevated_button_theme(container(colors.surface_container_low, colors.primary))
            .floating_action_button_theme(container(
                colors.primary_container,
                colors.on_primary_container,
            ))
            .text_button_theme(ComponentThemeData::new().foreground_color(colors.primary))
            .input_decoration_theme(
                InputDecorationThemeData::new()
                    .content_padding(EdgeInsets::symmetric(12.0, 10.0))
                    .enabled_border(outline(colors.outline_variant))
                    .border(outline(colors.outline_variant))
                    .focused_border(outline(colors.primary)),
            )
            .build(),
    )
}

fn outline(color: Color) -> InputBorder {
    InputBorder::outline(8.0, Border::new(1.0, color))
}

/// `theme` with small corners on its buttons and flat, rounded cards.
fn rounded(theme: ThemeData) -> ThemeData {
    let rounded = |radius| ComponentThemeData::new().shape(BorderRadius::circular(radius));
    let colors = theme.core().color_scheme;
    theme.copy_with(
        ThemeDataPatch::builder()
            .filled_button_theme(rounded(8.0))
            .elevated_button_theme(
                rounded(8.0)
                    .elevation(0.0)
                    .background_color(colors.surface_container_high)
                    .foreground_color(colors.on_surface),
            )
            .outlined_button_theme(rounded(8.0))
            .text_button_theme(rounded(8.0).foreground_color(colors.primary))
            .card_theme(rounded(12.0).elevation(0.0))
            .build(),
    )
}

fn light() -> ColorScheme {
    ColorScheme {
        primary: BLUE,
        on_primary: Color::WHITE,
        primary_container: Color::rgba(230, 238, 254, 255),
        on_primary_container: Color::rgba(27, 63, 152, 255),
        secondary: SLATE,
        on_secondary: Color::WHITE,
        secondary_container: Color::rgba(238, 240, 243, 255),
        on_secondary_container: Color::rgba(30, 33, 39, 255),
        tertiary: TEAL,
        on_tertiary: Color::WHITE,
        tertiary_container: Color::rgba(221, 243, 240, 255),
        on_tertiary_container: Color::rgba(8, 78, 72, 255),
        error: Color::rgba(201, 42, 42, 255),
        on_error: Color::WHITE,
        error_container: Color::rgba(253, 235, 235, 255),
        on_error_container: Color::rgba(140, 22, 22, 255),
        surface: Color::WHITE,
        on_surface: Color::rgba(24, 26, 31, 255),
        on_surface_variant: Color::rgba(95, 102, 115, 255),
        surface_dim: Color::rgba(230, 232, 236, 255),
        surface_bright: Color::WHITE,
        surface_container_lowest: Color::WHITE,
        surface_container_low: Color::rgba(249, 250, 251, 255),
        surface_container: Color::rgba(244, 245, 247, 255),
        surface_container_high: Color::rgba(238, 240, 243, 255),
        surface_container_highest: Color::rgba(230, 232, 236, 255),
        outline: Color::rgba(201, 205, 213, 255),
        outline_variant: Color::rgba(230, 232, 236, 255),
        inverse_surface: Color::rgba(32, 34, 39, 255),
        on_inverse_surface: Color::rgba(245, 246, 248, 255),
        inverse_primary: Color::rgba(150, 180, 255, 255),
        surface_tint: Color::TRANSPARENT,
        background: Color::rgba(249, 250, 251, 255),
        on_background: Color::rgba(24, 26, 31, 255),
        surface_variant: Color::rgba(238, 240, 243, 255),
        ..ColorScheme::from_seed_with_brightness(BLUE, Brightness::Light)
    }
}

fn dark() -> ColorScheme {
    let accent = Color::rgba(126, 162, 255, 255);
    ColorScheme {
        primary: accent,
        on_primary: Color::rgba(12, 24, 61, 255),
        primary_container: Color::rgba(37, 51, 92, 255),
        on_primary_container: Color::rgba(207, 220, 255, 255),
        secondary: Color::rgba(168, 175, 189, 255),
        on_secondary: Color::rgba(24, 26, 31, 255),
        secondary_container: Color::rgba(43, 46, 53, 255),
        on_secondary_container: Color::rgba(228, 231, 236, 255),
        tertiary: Color::rgba(94, 204, 190, 255),
        on_tertiary: Color::rgba(4, 47, 43, 255),
        tertiary_container: Color::rgba(20, 61, 57, 255),
        on_tertiary_container: Color::rgba(187, 238, 230, 255),
        error: Color::rgba(248, 120, 120, 255),
        on_error: Color::rgba(60, 8, 8, 255),
        error_container: Color::rgba(78, 28, 30, 255),
        on_error_container: Color::rgba(254, 205, 205, 255),
        surface: Color::rgba(25, 26, 30, 255),
        on_surface: Color::rgba(236, 237, 240, 255),
        on_surface_variant: Color::rgba(160, 166, 178, 255),
        surface_dim: Color::rgba(17, 18, 20, 255),
        surface_bright: Color::rgba(47, 50, 57, 255),
        surface_container_lowest: Color::rgba(17, 18, 20, 255),
        surface_container_low: Color::rgba(25, 26, 30, 255),
        surface_container: Color::rgba(31, 33, 38, 255),
        surface_container_high: Color::rgba(38, 40, 46, 255),
        surface_container_highest: Color::rgba(47, 50, 57, 255),
        outline: Color::rgba(66, 69, 78, 255),
        outline_variant: Color::rgba(43, 45, 51, 255),
        inverse_surface: Color::rgba(236, 237, 240, 255),
        on_inverse_surface: Color::rgba(24, 26, 31, 255),
        inverse_primary: BLUE,
        surface_tint: Color::TRANSPARENT,
        background: Color::rgba(17, 18, 20, 255),
        on_background: Color::rgba(236, 237, 240, 255),
        surface_variant: Color::rgba(43, 45, 51, 255),
        ..ColorScheme::from_seed_with_brightness(accent, Brightness::Dark)
    }
}
