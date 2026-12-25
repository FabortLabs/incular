use std::rc::Rc;
use std::time::Duration;

use super::helpers::{finite_non_negative, semantic_state};
use super::vocabulary::SnackBarBehavior;
use crate::catalog::theme_of;
use crate::material_theme::{ComponentThemeData, ContentComponentThemes, helpers::alpha};
use incular_config::{
    Alignment, Brightness, Constraints, CrossAxisAlignment, EdgeInsets, MainAxisAlignment,
    MainAxisSize,
};
use incular_controls::{ControlTheme, current_control_theme};
use incular_core::{Color, Offset};
use incular_semantics::{Role as SemanticRole, SemanticAction, SemanticState};
use incular_text::TextStyle;
pub use incular_widgets::TooltipTriggerMode;
use incular_widgets::internal::ActionSurface;
use incular_widgets::{
    Align, BorderRadius, BoxDecoration, BuildContext, Builder, ConstrainedBox, Container,
    DefaultTextStyle, DoubleAnimation, FadeTransition, FocusNode, RawTooltip, RawTooltipController,
    RawTooltipDurations, Row, Semantics, Text, Widget,
};
use typed_builder::TypedBuilder;

/// A Material snackbar action.
#[derive(Clone, TypedBuilder)]
pub struct SnackBarAction {
    #[builder(setter(into))]
    label: String,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn()>>
            where
                F: Fn() + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_pressed: Option<Rc<dyn Fn()>>,
    #[builder(default, setter(strip_option))]
    text_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    disabled_text_color: Option<Color>,
    #[builder(default = true)]
    enabled: bool,
    #[builder(default, setter(strip_option, into))]
    semantic_label: Option<String>,
}

impl SnackBarAction {
    #[must_use]
    pub fn new(label: impl Into<String>, on_pressed: impl Fn() + 'static) -> Self {
        Self {
            label: label.into(),
            on_pressed: Some(Rc::new(on_pressed)),
            text_color: None,
            disabled_text_color: None,
            enabled: true,
            semantic_label: None,
        }
    }

    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    #[must_use]
    pub fn on_pressed(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_pressed = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }

    #[must_use]
    pub fn disabled_text_color(mut self, color: Color) -> Self {
        self.disabled_text_color = Some(color);
        self
    }

    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn label_text(&self) -> &str {
        &self.label
    }

    fn build(&self, theme: &ControlTheme) -> Widget {
        let color = if self.enabled {
            self.text_color.unwrap_or(theme.colors.accent)
        } else {
            self.disabled_text_color
                .unwrap_or(theme.colors.foreground_disabled)
        };
        let mut surface = ActionSurface::new(self.label.clone())
            .padding(EdgeInsets::symmetric(12.0, 8.0))
            .label_style(TextStyle::new().font_size(14.0).bold().color(color))
            .color(Color::TRANSPARENT)
            .hover_color(theme.colors.hover_overlay)
            .pressed_color(theme.colors.pressed_overlay)
            .focused_color(Color::TRANSPARENT)
            .disabled_color(Color::TRANSPARENT)
            .enabled(self.enabled);
        if let Some(callback) = self.on_pressed.clone()
            && self.enabled
        {
            surface = surface.on_click_shared(callback);
        }
        let mut semantics = Semantics::new(surface)
            .role(SemanticRole::Button)
            .label(
                self.semantic_label
                    .clone()
                    .unwrap_or_else(|| self.label.clone()),
            )
            .enabled(self.enabled)
            .action(SemanticAction::Activate);
        if self.enabled
            && let Some(callback) = self.on_pressed.clone()
        {
            semantics = semantics.on_tap(move || callback());
        }
        if !self.enabled {
            semantics = semantics.state(SemanticState {
                enabled: false,
                ..SemanticState::default()
            });
        }
        semantics.into()
    }
}

impl From<SnackBarAction> for Widget {
    fn from(value: SnackBarAction) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            value.build(&current_control_theme(context))
        }))
    }
}

/// A Material snackbar surface.
#[derive(Clone, TypedBuilder)]
pub struct SnackBar {
    #[builder(setter(into))]
    content: Widget,
    #[builder(default, setter(strip_option))]
    action: Option<SnackBarAction>,
    #[builder(default, setter(strip_option))]
    background_color: Option<Color>,
    #[builder(default = 6.0, setter(transform = |value: f32| finite_non_negative(value)))]
    elevation: f32,
    #[builder(default, setter(strip_option))]
    shape: Option<BorderRadius>,
    #[builder(default = EdgeInsets::symmetric(16.0, 14.0))]
    padding: EdgeInsets,
    #[builder(default, setter(strip_option))]
    margin: Option<EdgeInsets>,
    #[builder(default, setter(transform = |value: f32| Some(finite_non_negative(value))))]
    width: Option<f32>,
    #[builder(default = SnackBarBehavior::Fixed)]
    behavior: SnackBarBehavior,
    #[builder(default = Duration::from_millis(4_000))]
    duration: Duration,
    #[builder(default, setter(strip_option, into))]
    semantic_label: Option<String>,
}

impl SnackBar {
    #[must_use]
    pub fn new(content: impl Into<Widget>) -> Self {
        Self {
            content: content.into(),
            action: None,
            background_color: None,
            elevation: 6.0,
            shape: None,
            padding: EdgeInsets::symmetric(16.0, 14.0),
            margin: None,
            width: None,
            behavior: SnackBarBehavior::Fixed,
            duration: Duration::from_millis(4_000),
            semantic_label: None,
        }
    }

    #[must_use]
    pub fn text(message: impl Into<String>) -> Self {
        Self::new(Text::new(message))
    }

    #[must_use]
    pub fn content(mut self, content: impl Into<Widget>) -> Self {
        self.content = content.into();
        self
    }

    #[must_use]
    pub fn action(mut self, action: SnackBarAction) -> Self {
        self.action = Some(action);
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    #[must_use]
    pub fn elevation(mut self, elevation: f32) -> Self {
        self.elevation = finite_non_negative(elevation);
        self
    }

    #[must_use]
    pub fn shape(mut self, shape: BorderRadius) -> Self {
        self.shape = Some(shape);
        self
    }

    #[must_use]
    pub fn radius(mut self, radius: f32) -> Self {
        self.shape = Some(BorderRadius::circular(finite_non_negative(radius)));
        self
    }

    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding;
        self
    }

    #[must_use]
    pub fn margin(mut self, margin: EdgeInsets) -> Self {
        self.margin = Some(margin);
        self
    }

    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(finite_non_negative(width));
        self
    }

    #[must_use]
    pub fn behavior(mut self, behavior: SnackBarBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    #[must_use]
    pub fn action_ref(&self) -> Option<&SnackBarAction> {
        self.action.as_ref()
    }

    #[must_use]
    pub fn behavior_value(&self) -> SnackBarBehavior {
        self.behavior
    }

    #[must_use]
    pub fn duration_value(&self) -> Duration {
        self.duration
    }

    pub(crate) fn build(&self, theme: &ControlTheme) -> Widget {
        let mut children = vec![self.content.clone()];
        if let Some(action) = self.action.as_ref() {
            children.push(action.build(theme));
        }
        let content: Widget = Row::new(children)
            .spacing(8.0)
            .main_axis_size(MainAxisSize::Min)
            .main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .into();
        let shape = self.shape.unwrap_or_else(|| {
            if self.behavior == SnackBarBehavior::Floating {
                BorderRadius::circular(theme.toast.radius)
            } else {
                BorderRadius::ZERO
            }
        });
        let mut surface = Container::with_child(content)
            .padding(self.padding)
            .color(
                self.background_color
                    .unwrap_or(theme.colors.surface_elevated),
            )
            .decoration(BoxDecoration::new().border_radius(shape));
        if let Some(width) = self.width {
            surface = surface.width(width);
        }
        if let Some(margin) = self.margin {
            surface = surface.margin(margin);
        }
        let visual: Widget = if self.elevation > 0.0 {
            Widget::from(incular_widgets::internal::DropShadow::new(
                Offset::new(0.0, self.elevation * 0.2),
                (self.elevation * 0.5).max(1.0),
                Color::rgba(0, 0, 0, 90),
                surface,
            ))
        } else {
            surface.into()
        };
        let mut semantics = Semantics::new(visual)
            .role(SemanticRole::GenericContainer)
            .state(semantic_state(true));
        if let Some(label) = self.semantic_label.clone() {
            semantics = semantics.label(label);
        }
        semantics.into()
    }
}

impl From<SnackBar> for Widget {
    fn from(value: SnackBar) -> Self {
        Widget::from(incular_widgets::Builder::new(move |context| {
            value.build(&current_control_theme(context))
        }))
    }
}

/// Shows and hides a [`Tooltip`] from code, like Flutter's `TooltipState`.
pub type TooltipController = RawTooltipController;

/// Flutter's Material `Tooltip`: a label that fades in while a mouse is over
/// `child`, or after a long press on a touch screen.
///
/// What is not set here comes from the theme's `tooltip_theme` (its
/// `background_color`, `text_style`, `padding`, `margin` and the height of its
/// `minimum_size`), and then from Flutter's defaults.
#[derive(Clone, TypedBuilder)]
pub struct Tooltip {
    #[builder(setter(into))]
    message: String,
    #[builder(setter(into))]
    child: Widget,
    /// Unset, the tooltip has its own, which outlives rebuilds.
    #[builder(default, setter(strip_option))]
    controller: Option<TooltipController>,
    /// The focus that shows the tooltip in [`TooltipTriggerMode::Focus`].
    #[builder(default, setter(strip_option))]
    focus_node: Option<FocusNode>,
    #[builder(default)]
    trigger_mode: TooltipTriggerMode,
    #[builder(default = true)]
    enabled: bool,
    /// Unset, 8 by 4 on desktop and 16 by 4 on mobile platforms.
    #[builder(default, setter(strip_option))]
    padding: Option<EdgeInsets>,
    #[builder(default, setter(strip_option))]
    margin: Option<EdgeInsets>,
    #[builder(default, setter(strip_option))]
    text_style: Option<TextStyle>,
    #[builder(default, setter(strip_option))]
    decoration_color: Option<Color>,
    #[builder(default = true)]
    prefer_below: bool,
    #[builder(default = 24.0, setter(transform = |value: f32| finite_non_negative(value)))]
    vertical_offset: f32,
    #[builder(default)]
    durations: RawTooltipDurations,
    #[builder(default)]
    exclude_from_semantics: bool,
}

impl Tooltip {
    #[must_use]
    pub fn new(message: impl Into<String>, child: impl Into<Widget>) -> Self {
        Self::builder().message(message).child(child).build()
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = child.into();
        self
    }

    #[must_use]
    pub fn controller(mut self, controller: TooltipController) -> Self {
        self.controller = Some(controller);
        self
    }

    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// What shows the tooltip besides a mouse over the child.
    #[must_use]
    pub fn trigger_mode(mut self, mode: TooltipTriggerMode) -> Self {
        self.trigger_mode = mode;
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = Some(padding);
        self
    }

    #[must_use]
    pub fn margin(mut self, margin: EdgeInsets) -> Self {
        self.margin = Some(margin);
        self
    }

    #[must_use]
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.text_style = Some(style);
        self
    }

    #[must_use]
    pub fn decoration_color(mut self, color: Color) -> Self {
        self.decoration_color = Some(color);
        self
    }

    #[must_use]
    pub fn prefer_below(mut self, prefer_below: bool) -> Self {
        self.prefer_below = prefer_below;
        self
    }

    #[must_use]
    pub fn vertical_offset(mut self, offset: f32) -> Self {
        self.vertical_offset = finite_non_negative(offset);
        self
    }

    /// How long the mouse has to rest on the child first.
    #[must_use]
    pub fn wait_duration(mut self, duration: Duration) -> Self {
        self.durations.wait_duration = duration;
        self
    }

    /// How long the tooltip stays after a tap or a long press.
    #[must_use]
    pub fn show_duration(mut self, duration: Duration) -> Self {
        self.durations.show_duration = duration;
        self
    }

    /// How long the tooltip stays after the mouse left.
    #[must_use]
    pub fn exit_duration(mut self, duration: Duration) -> Self {
        self.durations.exit_duration = duration;
        self
    }

    #[must_use]
    pub fn exclude_from_semantics(mut self, exclude: bool) -> Self {
        self.exclude_from_semantics = exclude;
        self
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    pub fn wait_duration_value(&self) -> Duration {
        self.durations.wait_duration
    }

    #[must_use]
    pub fn show_duration_value(&self) -> Duration {
        self.durations.show_duration
    }

    #[must_use]
    pub fn exit_duration_value(&self) -> Duration {
        self.durations.exit_duration
    }

    /// Flutter's `_TooltipOverlay`. It is built only while the tooltip shows.
    fn popup(&self, context: &BuildContext<'_>, animation: DoubleAnimation) -> Widget {
        let theme = theme_of(context);
        let content = context.depend_on_shared::<ContentComponentThemes>();
        let default = ComponentThemeData::default();
        let inherited = content
            .as_ref()
            .map_or(&default, |themes| &themes.tooltip_theme);
        // `_getDefaultTooltipHeight`, `_getDefaultPadding` and
        // `_getDefaultFontSize`.
        let (min_height, padding, font_size) = if theme.core().platform.is_desktop() {
            (24.0, EdgeInsets::symmetric(8.0, 4.0), 12.0)
        } else {
            (32.0, EdgeInsets::symmetric(16.0, 4.0), 14.0)
        };
        let (color, background) = match theme.core().brightness {
            Brightness::Dark => (Color::BLACK, Color::WHITE),
            Brightness::Light => (Color::WHITE, Color::rgba(97, 97, 97, 255)),
        };
        let body = &theme.core().text_theme.body_medium;
        let style = self
            .text_style
            .clone()
            .or_else(|| inherited.text_style.clone())
            .unwrap_or_else(|| body.clone().color(color).font_size(font_size));
        let background = self
            .decoration_color
            .or(inherited.background_color)
            .or(inherited.color)
            .unwrap_or(alpha(background, 0.9));
        let message = Align::new(
            Alignment::CENTER,
            Text::new(self.message.clone()).style(style),
        )
        .width_factor(1.0)
        .height_factor(1.0);
        let label = Container::with_child(message)
            .padding(self.padding.or(inherited.padding).unwrap_or(padding))
            .margin(self.margin.or(inherited.margin).unwrap_or(EdgeInsets::ZERO))
            .decoration(
                BoxDecoration::new()
                    .color(background)
                    .border_radius(BorderRadius::circular(4.0)),
            );
        let min_height = inherited
            .minimum_size
            .or(inherited.min_size)
            .map_or(min_height, |size| size.height);
        let sized = ConstrainedBox::new(
            Constraints::new(0.0, f32::INFINITY, min_height, f32::INFINITY),
            DefaultTextStyle::new(body.clone(), label),
        );
        FadeTransition::from_animation(animation, sized)
    }
}

impl From<Tooltip> for Widget {
    fn from(value: Tooltip) -> Self {
        if value.message.is_empty() {
            return value.child;
        }
        let value = Rc::new(value);
        let mut tooltip = RawTooltip::with_animated_builder(value.child.clone(), {
            let value = value.clone();
            move |animation| {
                let value = value.clone();
                Builder::new(move |context| value.popup(context, animation.clone())).into()
            }
        })
        .semantics_tooltip(value.message.clone())
        .exclude_from_semantics(value.exclude_from_semantics)
        .trigger_mode(value.trigger_mode)
        .enabled(value.enabled)
        .durations(value.durations)
        .prefer_below(value.prefer_below)
        .vertical_offset(value.vertical_offset);
        if let Some(controller) = &value.controller {
            tooltip = tooltip.controller(controller.clone());
        }
        if let Some(node) = &value.focus_node {
            tooltip = tooltip.focus_node(node.clone());
        }
        tooltip.into()
    }
}

/// `child` with a tooltip, if it has one. The child says the message to screen
/// readers itself, as its label.
pub(crate) fn labelled_tooltip(message: Option<String>, child: Widget) -> Widget {
    match message {
        Some(message) => Tooltip::new(message, child)
            .exclude_from_semantics(true)
            .into(),
        None => child,
    }
}
