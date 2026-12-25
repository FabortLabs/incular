//! Shared button construction, theme resolution, and layout policy.

use super::style::ButtonKind;
use crate::material_theme::{
    ButtonComponentThemes, ComponentThemeData, CoreThemeData, Theme, ThemeData, helpers::alpha,
};
use incular_config::Constraints;
use incular_controls::ink::Ink;
use incular_controls::{
    Button as ControlButton, ControlState, ControlTheme, current_control_theme,
};
use incular_core::{Color, Size};
use incular_widgets::{Border, Container, IconTheme, SizedBox, Widget};
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct ButtonSpec {
    pub(super) kind: ButtonKind,
    pub(super) label: Option<String>,
    pub(super) icon: Option<Widget>,
    pub(super) child: Option<Widget>,
    /// Replaces the visible label for assistive technology.
    pub(super) semantic_label: Option<String>,
    pub(super) style: incular_controls::ButtonStyle,
    pub(super) enabled: bool,
    pub(super) focusable_when_disabled: bool,
    pub(super) loading: bool,
    pub(super) on_click: Option<Rc<dyn Fn() + 'static>>,
}

impl ButtonSpec {
    pub(super) fn label(kind: ButtonKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            semantic_label: None,
            label: Some(label.into()),
            icon: None,
            child: None,
            style: incular_controls::ButtonStyle::new(),
            enabled: true,
            focusable_when_disabled: false,
            loading: false,
            on_click: None,
        }
    }

    pub(super) fn child(kind: ButtonKind, child: impl Into<Widget>) -> Self {
        Self {
            kind,
            label: None,
            icon: None,
            child: Some(child.into()),
            semantic_label: None,
            style: incular_controls::ButtonStyle::new(),
            enabled: true,
            focusable_when_disabled: false,
            loading: false,
            on_click: None,
        }
    }

    pub(super) fn set_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self.child = None;
        self.icon = None;
        self.semantic_label = None;
        self
    }

    pub(super) fn set_child(mut self, child: impl Into<Widget>) -> Self {
        self.label = None;
        self.icon = None;
        self.child = Some(child.into());
        self.semantic_label = None;
        self
    }

    pub(super) fn icon_label(
        kind: ButtonKind,
        icon: impl Into<Widget>,
        label: impl Into<String>,
    ) -> Self {
        let mut spec = Self::label(kind, label);
        spec.icon = Some(icon.into());
        spec
    }

    pub(super) fn style(mut self, style: incular_controls::ButtonStyle) -> Self {
        self.style = self.style.merge(&style);
        self
    }

    pub(super) fn enabled(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }

    pub(super) fn focusable_when_disabled(mut self, value: bool) -> Self {
        self.focusable_when_disabled = value;
        self
    }

    pub(super) fn loading(mut self, value: bool) -> Self {
        self.loading = value;
        self
    }

    pub(super) fn on_click(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_click = Some(Rc::new(callback));
        self
    }

    /// The label assistive technology reads.
    pub(super) fn spoken_label(&self) -> Option<&String> {
        self.semantic_label.as_ref().or(self.label.as_ref())
    }

    /// The style for `theme`. `ambient_icon_color` is the color of the
    /// surrounding `IconTheme`, if any.
    fn resolve_style(
        &self,
        theme: &ThemeData,
        controls_theme: &ControlTheme,
        ambient_icon_color: Option<Color>,
    ) -> incular_controls::ButtonStyle {
        let mut resolved = self.kind.default_style();

        // The legacy ButtonTheme style is the lowest explicit Material theme
        // layer. Component theme values then override it, and the widget's
        // sparse style is applied last.
        if let Some(style) = &theme.buttons().button_theme.style {
            resolved = resolved.merge(style);
        }
        let component = match self.kind {
            ButtonKind::Elevated => &theme.buttons().elevated_button_theme,
            ButtonKind::Filled | ButtonKind::FilledTonal => &theme.buttons().filled_button_theme,
            ButtonKind::Outlined => &theme.buttons().outlined_button_theme,
            ButtonKind::Text => &theme.buttons().text_button_theme,
            ButtonKind::Icon => &theme.buttons().icon_button_theme,
            ButtonKind::Floating => &theme.buttons().floating_action_button_theme,
        };
        apply_component_theme(&mut resolved, component);

        if self.kind == ButtonKind::Outlined
            && resolved.background.is_none()
            && resolved.background_property.is_none()
            && resolved.background_states.is_none()
        {
            resolved.background_states =
                Some(incular_controls::StateColor::new(Color::TRANSPARENT));
            if resolved.border.is_none() && resolved.side.is_none() {
                let scheme = &theme.core().color_scheme;
                let color = if self.enabled {
                    scheme.outline
                } else {
                    alpha(scheme.on_surface, 0.12)
                };
                resolved.border = Some(Border::new(1.0, color));
            }
        }

        let scheme = &theme.core().color_scheme;
        let has_background = resolved.background.is_some()
            || resolved.background_property.is_some()
            || resolved.background_states.is_some();
        let has_foreground = resolved.foreground.is_some()
            || resolved.foreground_property.is_some()
            || resolved.foreground_states.is_some();
        let (background, foreground) = self.kind.default_colors(scheme, ambient_icon_color);
        if !has_background && let Some(color) = background {
            let disabled = match color {
                Color::TRANSPARENT => color,
                _ => alpha(scheme.on_surface, 0.12),
            };
            resolved.background_states =
                Some(incular_controls::StateColor::new(color).disabled(disabled));
        }
        if !has_foreground && let Some(color) = foreground {
            resolved.foreground_states = Some(
                incular_controls::StateColor::new(color).disabled(theme.colors().disabled_color),
            );
        }

        if resolved.text_style.is_none() {
            let text_theme = &theme.core().text_theme;
            resolved.text_style = Some(if self.kind == ButtonKind::Icon {
                // An icon given as a text glyph keeps the body size.
                text_theme.body_large.clone()
            } else {
                text_theme.label_large.clone()
            });
        }

        let mut resolved = resolved.merge(&self.style);
        // The defaults' `overlayColor`, and that of `styleFrom`: the enabled
        // foreground.
        if resolved.overlay_color.is_none() {
            let color = resolved.resolve_foreground(ControlState::empty(), controls_theme);
            let held = alpha(color, 0.1);
            resolved.overlay_color = Some(incular_controls::StateValue::states(
                incular_controls::StateTable::new(Color::TRANSPARENT)
                    .hovered(alpha(color, 0.08))
                    .focused(held)
                    .pressed(held),
            ));
        }
        resolved
    }

    fn build(
        &self,
        theme: &ThemeData,
        controls_theme: Rc<ControlTheme>,
        ink: &Rc<Ink>,
        ambient_icon_color: Option<Color>,
    ) -> Widget {
        let style = self.resolve_style(theme, &controls_theme, ambient_icon_color);
        let constraints = layout_constraints(&style, theme);
        let mut button =
            if let (Some(icon), Some(label)) = (self.icon.as_ref(), self.label.as_ref()) {
                ControlButton::with_icon_label(icon.clone(), label.clone())
            } else if let Some(label) = self.label.as_ref() {
                ControlButton::new(label.clone())
            } else {
                ControlButton::with_child(
                    self.child
                        .clone()
                        .unwrap_or_else(|| SizedBox::shrink().into()),
                )
            }
            .style(style)
            .enabled(self.enabled)
            .focusable_when_disabled(self.focusable_when_disabled)
            .loading(self.loading);

        if let Some(callback) = self.on_click.clone() {
            button = button.on_click_shared(callback);
        }

        let mut widget = button.build_inked(controls_theme, ink);
        // The control says its own label.
        if let Some(label) = &self.semantic_label {
            widget = widget.accessibility_label(label.clone());
        }
        match constraints {
            Some(constraints) => Container::with_child(widget)
                .constraints(constraints)
                .into(),
            None => widget,
        }
    }

    pub(super) fn into_widget(self) -> Widget {
        let semantic_label = self
            .spoken_label()
            .filter(|label| !label.trim().is_empty())
            .cloned()
            .or_else(|| self.child.as_ref().and_then(Widget::semantic_text));
        let widget = Widget::with_mounted_value(Ink::new, move |ink, context| {
            let _ = context.depend_on_shared::<CoreThemeData>();
            let _ = context.depend_on_shared::<ButtonComponentThemes>();
            let theme = Theme::find_shared(context).unwrap_or_else(ThemeData::light_shared);
            let controls_theme = current_control_theme(context);
            // `_IconButtonM3.themeStyleOf`: an icon button takes the color of
            // the icon theme around it, such as an app bar's.
            let ambient_icon_color = if self.kind == ButtonKind::Icon {
                context
                    .depend_on::<IconTheme>()
                    .and_then(|theme| theme.data().color_value())
            } else {
                None
            };
            self.build(&theme, controls_theme, ink, ambient_icon_color)
        });
        match semantic_label {
            Some(label) => widget.accessibility_label(label),
            None => widget,
        }
    }
}

fn apply_component_theme(style: &mut incular_controls::ButtonStyle, theme: &ComponentThemeData) {
    if let Some(value) = &theme.style {
        *style = std::mem::take(style).merge(value);
    }
    if let Some(value) = theme.background_color {
        style.background = Some(value);
    }
    if let Some(value) = theme.foreground_color {
        style.foreground = Some(value);
    }
    if let Some(value) = theme.overlay_color {
        style.overlay_color = Some(incular_controls::StateValue::from(value));
    }
    if let Some(value) = theme.shadow_color {
        style.shadow_color = Some(incular_controls::StateValue::from(value));
    }
    if let Some(value) = theme.surface_tint_color {
        style.surface_tint_color = Some(incular_controls::StateValue::from(value));
    }
    if let Some(value) = theme.elevation {
        style.elevation = Some(incular_controls::StateValue::from(value));
    }
    if let Some(value) = theme.padding {
        style.padding = Some(value);
    }
    if let Some(value) = theme.minimum_size {
        style.minimum_size = Some(value);
    }
    if let Some(value) = theme.maximum_size {
        style.maximum_size = Some(value);
    }
    if let Some(value) = theme.shape {
        style.shape = Some(incular_controls::StateValue::from(value));
        // The controls renderer currently consumes its uniform radius field;
        // retain the full state property above for future shape resolution.
        if value.top_left == value.top_right
            && value.top_left == value.bottom_right
            && value.top_left == value.bottom_left
        {
            style.border_radius = Some(value.top_left.x.max(value.top_left.y));
        }
    }
    if let Some(value) = theme.side {
        style.side = Some(incular_controls::StateValue::from(value));
        style.border = Some(value);
    }
    if let Some(value) = theme.text_style.clone() {
        style.text_style = Some(value);
    }
    if let Some(value) = theme.animation_duration {
        style.animation_duration = Some(value);
    }
}

/// The box a button's style and density ask for; `None` when they set no
/// limit.
fn layout_constraints(
    style: &incular_controls::ButtonStyle,
    theme: &ThemeData,
) -> Option<Constraints> {
    let density = style.visual_density.unwrap_or_else(|| {
        if theme.core().visual_density == crate::surfaces::VisualDensity::COMPACT {
            incular_controls::ControlDensity::Compact
        } else if theme.core().visual_density == crate::surfaces::VisualDensity::COMFORTABLE {
            incular_controls::ControlDensity::Comfortable
        } else {
            incular_controls::ControlDensity::Standard
        }
    });
    let density_adjustment = match density {
        incular_controls::ControlDensity::Compact => -8.0,
        incular_controls::ControlDensity::Standard => 0.0,
        incular_controls::ControlDensity::Comfortable => 8.0,
    };
    let minimum = style.minimum_size.unwrap_or(Size::ZERO);
    let fixed = style.fixed_size;
    let maximum = style.maximum_size;
    let (min_width, max_width, min_height, max_height) = if let Some(fixed) = fixed {
        (fixed.width, fixed.width, fixed.height, fixed.height)
    } else {
        // A padded tap target is the control button's: it centers the
        // visual, which keeps its own minimum, in a 48x48 box.
        let min_width = (minimum.width + density_adjustment).max(0.0);
        let min_height = (minimum.height + density_adjustment).max(0.0);
        let max_width = maximum.map_or(f32::INFINITY, |value| value.width.max(min_width));
        let max_height = maximum.map_or(f32::INFINITY, |value| value.height.max(min_height));
        (min_width, max_width, min_height, max_height)
    };

    if min_width == 0.0 && min_height == 0.0 && !max_width.is_finite() && !max_height.is_finite() {
        None
    } else {
        Some(Constraints::new(
            min_width, max_width, min_height, max_height,
        ))
    }
}
