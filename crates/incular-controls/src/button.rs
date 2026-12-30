use crate::ink::{CONTENT_KEY, Ink, InkShape, InkStyle};
use crate::styles::{
    ButtonStyle, ButtonVariant, ControlState, IconAlignment, SplashFactory, TapTargetSize,
};
use crate::theme::ControlTheme;
use incular_config::{Alignment, Constraints, CrossAxisAlignment, EdgeInsets, MainAxisSize};
use incular_core::Color;
use incular_core::Offset;
use incular_semantics::{Role as SemanticRole, SemanticActionKind, SemanticState};
use incular_widgets::internal::{
    ActionInteractionState, ActionPolicy, ActionSplashPolicy, ActionSurface, DropShadow,
    ExplicitSemantics, text_and_icon_theme,
};

use incular_widgets::{
    Align, Border, BorderRadius, BoxDecoration, ConstrainedBox, Container, Curve, DefaultTextStyle,
    IconTheme, IconThemeData, MouseCursor, Row, SizedBox, Stack, StackFit, Text,
    TweenAnimationBuilder, Widget,
};
use smart_default::SmartDefault;
use std::cell::Cell;
use std::{rc::Rc, time::Duration};
use typed_builder::TypedBuilder;

/// Platform-neutral styled push button.
#[derive(Clone, TypedBuilder, SmartDefault)]
pub struct Button {
    #[builder(default, setter(strip_option, into))]
    label: Option<String>,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    icon: Option<Widget>,
    #[builder(default)]
    style: ButtonStyle,
    #[default(true)]
    #[builder(default = true)]
    enabled: bool,
    #[builder(default)]
    focusable_when_disabled: bool,
    #[builder(default)]
    loading: bool,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn() + 'static>>
            where
                F: Fn() + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_click: Option<Rc<dyn Fn() + 'static>>,
}

impl Button {
    /// Creates a button with a text label.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self::builder().label(label).build()
    }

    /// Creates a button with a custom child widget.
    #[must_use]
    pub fn with_child(child: impl Into<Widget>) -> Self {
        Self::builder().child(child).build()
    }

    /// Creates a button whose icon and label are composed by the live retained
    /// presentation root, allowing state-aware icon styling and alignment.
    #[must_use]
    pub fn with_icon_label(icon: impl Into<Widget>, label: impl Into<String>) -> Self {
        Self::builder().icon(icon).label(label).build()
    }

    /// Replaces the button's text label and clears any custom child.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self.child = None;
        self.icon = None;
        self
    }

    /// Replaces the button's content with an arbitrary widget.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self.label = None;
        self.icon = None;
        self
    }

    /// Content-oriented alias for [`Button::child`].
    #[must_use]
    pub fn content(self, content: impl Into<Widget>) -> Self {
        self.child(content)
    }

    /// Sets the button visual variant.
    #[must_use]
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.style.variant = variant;
        self
    }

    /// Overrides specific button styling properties.
    #[must_use]
    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets whether the button is enabled for user interaction.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Keeps a disabled button in the focus order (useful for loading or
    /// explanatory states) while still suppressing activation.
    #[must_use]
    pub fn focusable_when_disabled(mut self, focusable: bool) -> Self {
        self.focusable_when_disabled = focusable;
        self
    }

    /// Shows a busy state while retaining focus and suppressing activation.
    #[must_use]
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Sets click/activation callback.
    #[must_use]
    pub fn on_click(mut self, on_click: impl Fn() + 'static) -> Self {
        self.on_click = Some(Rc::new(on_click));
        self
    }

    /// Like [`Self::on_click`] for a callback that is shared already.
    #[doc(hidden)]
    #[must_use]
    pub fn on_click_shared(mut self, on_click: Rc<dyn Fn()>) -> Self {
        self.on_click = Some(on_click);
        self
    }

    /// Builds the styled widget tree using the provided or default theme.
    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.clone().build_shared(Rc::new(theme.clone()))
    }

    /// Builds like [`Button::build`] without copying the button or the theme:
    /// the widget keeps both, because it paints them again as the pointer
    /// moves over it.
    #[must_use]
    pub fn build_shared(self, theme: Rc<ControlTheme>) -> Widget {
        self.build_inked(theme, &Ink::new())
    }

    /// Builds like [`Button::build_shared`] with ink that the caller keeps, so
    /// that a click which rebuilds the page still ends its ripple.
    #[doc(hidden)]
    #[must_use]
    pub fn build_inked(self, theme: Rc<ControlTheme>, ink: &Rc<Ink>) -> Widget {
        let semantic_label = self.semantic_label();
        Rc::new(self).build_retained(theme, ink, semantic_label)
    }

    /// The label assistive technology reads: the button's own, or the text
    /// in its child.
    fn semantic_label(&self) -> Option<String> {
        self.label
            .clone()
            .or_else(|| self.child.as_ref().and_then(Widget::semantic_text))
    }

    fn build_retained(
        self: &Rc<Self>,
        theme: Rc<ControlTheme>,
        ink: &Rc<Ink>,
        semantic_label: Option<String>,
    ) -> Widget {
        let effective_enabled = self.enabled && !self.loading;
        let interaction = ink.interaction().clone();
        let presentation = {
            let button = Rc::clone(self);
            let theme = Rc::clone(&theme);
            let ink = Rc::clone(ink);
            Widget::stateful_builder(interaction.revision(), move |_| {
                let state = button.control_state(effective_enabled, ink.interaction().state());
                button.build_presentation(&theme, state, &ink)
            })
        };
        // A focus overlay takes the place of the ring.
        let focus_overlay = self
            .style
            .resolve_overlay_color(ControlState::FOCUSED | ControlState::FOCUS_VISIBLE, &theme);
        let focus_ring = if focus_overlay.alpha == 0 {
            theme.colors.focus_ring
        } else {
            Color::TRANSPARENT
        };

        let mut raw = ActionSurface::with_child(presentation)
            .color(Color::TRANSPARENT)
            .hover_color(Color::TRANSPARENT)
            .pressed_color(Color::TRANSPARENT)
            .focused_color(focus_ring)
            .disabled_color(Color::TRANSPARENT)
            .enabled(effective_enabled)
            .focusable_when_disabled(self.focusable_when_disabled || self.loading)
            .interaction_controller(interaction)
            .policy(ActionPolicy {
                feedback_enabled: self.style.enable_feedback.unwrap_or(true),
                splash: match self.style.splash_factory.unwrap_or_default() {
                    SplashFactory::Ripple => ActionSplashPolicy::Ripple,
                    SplashFactory::Splash => ActionSplashPolicy::Splash,
                    SplashFactory::Sparkle => ActionSplashPolicy::Sparkle,
                    SplashFactory::NoSplash => ActionSplashPolicy::None,
                },
                transition_duration: self.style.animation_duration.unwrap_or_else(|| {
                    Duration::from_millis(u64::from(theme.motion.pressed_duration_ms))
                }),
            })
            .mouse_cursor(self.style.mouse_cursor.unwrap_or(if effective_enabled {
                MouseCursor::Click
            } else {
                MouseCursor::Basic
            }));
        if let Some(cb) = self.on_click.clone()
            && effective_enabled
        {
            raw = raw.on_click_shared(cb);
        }
        let mut semantics = ExplicitSemantics::new(SemanticRole::Button)
            .label(semantic_label.unwrap_or_default())
            .state(SemanticState {
                enabled: effective_enabled,
                focusable: self.enabled || self.focusable_when_disabled || self.loading,
                ..SemanticState::default()
            });
        if effective_enabled {
            semantics =
                semantics.actions([SemanticActionKind::Focus, SemanticActionKind::Activate]);
        } else if self.focusable_when_disabled || self.loading {
            semantics = semantics.actions([SemanticActionKind::Focus]);
        }
        Widget::from(raw).semantics(semantics)
    }

    fn control_state(
        &self,
        effective_enabled: bool,
        interaction: ActionInteractionState,
    ) -> ControlState {
        let mut state = ControlState::from_enabled(effective_enabled);
        if interaction.hovered {
            state.insert(ControlState::HOVERED);
        }
        if interaction.pressed {
            state.insert(ControlState::PRESSED);
        }
        if interaction.focused {
            state.insert(ControlState::FOCUSED);
            state.insert(ControlState::FOCUS_VISIBLE);
        }
        state
    }

    /// `child` in the button's foreground: as in Flutter's
    /// `_ButtonStyleState.build`, its `Material.textStyle` and
    /// `IconTheme.merge` reach any text and icon that states no color.
    fn scoped(
        &self,
        child: Widget,
        state: ControlState,
        foreground: Color,
        theme: &ControlTheme,
    ) -> Widget {
        let color = self
            .style
            .icon_color
            .as_ref()
            .map_or(foreground, |value| value.resolve(state));
        let mut icons = IconThemeData::new().color(color);
        if let Some(size) = &self.style.icon_size {
            icons = icons.size(size.resolve(state).max(0.0));
        }
        let text_style = self
            .style
            .text_style
            .as_ref()
            .unwrap_or(&theme.typography.body);
        text_and_icon_theme(
            DefaultTextStyle::new(text_style.clone().color(foreground), child),
            icons,
        )
    }

    /// An `InkWell` with the style's overlay as its `overlayColor`.
    fn ink_style(
        &self,
        state: ControlState,
        theme: &ControlTheme,
        radius: BorderRadius,
    ) -> InkStyle {
        let resting = state
            - (ControlState::HOVERED
                | ControlState::FOCUSED
                | ControlState::FOCUS_VISIBLE
                | ControlState::PRESSED);
        let overlay = |state| self.style.resolve_overlay_color(resting | state, theme);
        let pressed = overlay(ControlState::PRESSED);
        InkStyle {
            hover: overlay(ControlState::HOVERED),
            focus: overlay(ControlState::FOCUSED | ControlState::FOCUS_VISIBLE),
            highlight: pressed,
            splash: pressed,
            splash_factory: self.style.splash_factory.unwrap_or_default(),
            shape: InkShape::Contained(radius),
        }
    }

    fn build_presentation(&self, theme: &ControlTheme, state: ControlState, ink: &Ink) -> Widget {
        let elevation = self.style.resolve_elevation(state, theme);
        // Flutter's `Material` sets its color at once; the hover, focus and
        // pressed overlays are ink that fades in and out over it.
        let mut background = self.style.resolve_background(state, theme);
        if self.style.surface_tint_color.is_some() && elevation > 0.0 {
            let tint = self.style.resolve_surface_tint_color(state, theme);
            let alpha = (elevation * 0.04).clamp(0.0, 0.16);
            background = blend_overlay(
                background,
                Color::rgba(
                    tint.red,
                    tint.green,
                    tint.blue,
                    (alpha * 255.0).round() as u8,
                ),
            );
        }
        let fg = self.style.resolve_foreground(state, theme);
        let radius = self
            .style
            .shape
            .as_ref()
            .map(|shape| shape.resolve(state))
            .unwrap_or_else(|| {
                BorderRadius::circular(self.style.border_radius.unwrap_or(theme.button.radius))
            });
        let density = self.style.visual_density.unwrap_or(theme.density);
        let padding = self.style.padding.unwrap_or_else(|| density.padding());
        let fixed_size = self.style.fixed_size;
        let mut height = fixed_size
            .map(|size| size.height)
            .or(self.style.height)
            .unwrap_or_else(|| {
                if self.style.visual_density.is_some() {
                    density.control_height()
                } else {
                    theme.button.height
                }
            });
        if fixed_size.is_none() {
            let minimum_height = self
                .style
                .minimum_size
                .map_or(0.0, |size| size.height.max(0.0));
            height = height.max(minimum_height);
            if let Some(maximum) = self.style.maximum_size {
                height = height.min(maximum.height.max(minimum_height));
            }
        }

        let label: Option<Widget> = self.label.as_ref().map(|label| {
            Widget::from(
                Text::new(label.clone()).style(
                    self.style
                        .text_style
                        .clone()
                        .unwrap_or_else(|| theme.typography.body.clone())
                        .color(fg),
                ),
            )
        });
        let icon: Option<Widget> = self.icon.as_ref().map(|icon| {
            let icon_color = self
                .style
                .icon_color
                .as_ref()
                .map_or(fg, |value| value.resolve(state));
            let icon_size = self
                .style
                .icon_size
                .as_ref()
                .map_or(theme.metrics.icon_size, |value| {
                    value.resolve(state).max(0.0)
                });
            IconTheme::new(icon.clone())
                .color(icon_color)
                .size(icon_size)
                .into()
        });
        let mut content: Widget = match (icon, label) {
            (Some(icon), Some(label)) => {
                let spacing: Widget = SizedBox::new().width(theme.metrics.small_spacing).into();
                let children = match self.style.icon_alignment.unwrap_or_default() {
                    IconAlignment::Start => [icon, spacing, label],
                    IconAlignment::End => [label, spacing, icon],
                };
                // Flutter's `_FilledButtonWithIconChild`.
                Row::new(children)
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Center)
                    .into()
            }
            (Some(icon), None) => icon,
            (None, Some(label)) => label,
            (None, None) => self.child.clone().map_or_else(
                || SizedBox::shrink().into(),
                |child| self.scoped(child, state, fg, theme),
            ),
        };

        if let Some(builder) = self.style.foreground_builder.as_ref() {
            content = builder.build(content, state);
        }

        let border = self
            .style
            .side
            .as_ref()
            .map(|side| side.resolve(state))
            .or(self.style.border)
            .unwrap_or_else(|| match self.style.variant {
                ButtonVariant::Primary | ButtonVariant::Danger | ButtonVariant::Destructive => {
                    Border::new(0.0, Color::TRANSPARENT)
                }
                ButtonVariant::Default | ButtonVariant::Standard => {
                    Border::new(theme.button.border_width, theme.colors.border)
                }
                ButtonVariant::Ghost => Border::new(0.0, Color::TRANSPARENT),
            });

        let shrink_wrap = self.style.fixed_size.is_none();
        let content = if shrink_wrap {
            // Shrink-wrap both axes: the minimum height below then centers
            // short content, and tall content grows the button.
            Align::new(self.style.alignment.unwrap_or(Alignment::CENTER), content)
                .width_factor(1.0)
                .height_factor(1.0)
                .into()
        } else {
            content
        };

        let has_border = has_visible_border(&border);
        let mut content_layer = Container::new().padding(padding).child(content);
        // A box that may draw a border later keeps the element of what it
        // holds. A plain label has no state to lose, and without a border
        // per state the box would stay empty.
        let plain_label =
            self.child.is_none() && self.icon.is_none() && self.style.foreground_builder.is_none();
        if has_border || self.style.side.is_some() || !plain_label {
            let mut decoration = BoxDecoration::new().border_radius(radius);
            if has_border {
                decoration = decoration.border(border);
            }
            content_layer = content_layer.decoration(decoration);
        }
        if !shrink_wrap {
            content_layer =
                content_layer.alignment(self.style.alignment.unwrap_or(Alignment::CENTER));
        }
        // The ink features cover the whole button (the `InkWell` reference
        // box) under the content and the shape's border. `Passthrough` gives
        // the content the constraints the ink gets, so the ink never changes
        // the button's layout. The keyed content keeps its element when ink
        // is inserted before it.
        let mut layers = ink.layers(&self.ink_style(state, theme, radius), !state.is_disabled());
        layers.push(Widget::from(content_layer).with_key(CONTENT_KEY));
        let ink_layer = Stack::new(layers).fit(StackFit::Passthrough);
        let decoration = BoxDecoration::new().color(background).border_radius(radius);
        // The theme's control height is a minimum, as Flutter's
        // `ButtonStyle.minimumSize` is: multi-line or tall content grows the
        // button. Only an explicit `fixed_size` or `height` pins it.
        let exact_height = fixed_size.is_some() || self.style.height.is_some();
        let mut decorated = Container::new().decoration(decoration).child(ink_layer);
        if exact_height {
            decorated = decorated.height(height);
        }
        if let Some(size) = fixed_size {
            decorated = decorated.width(size.width);
        }

        let mut min_width = self
            .style
            .minimum_size
            .map_or(0.0, |size| size.width.max(0.0));
        let mut min_height = self
            .style
            .minimum_size
            .map_or(0.0, |size| size.height.max(0.0));
        let mut max_width = self
            .style
            .maximum_size
            .map_or(f32::INFINITY, |size| size.width.max(min_width));
        let mut max_height = self
            .style
            .maximum_size
            .map_or(f32::INFINITY, |size| size.height.max(min_height));
        if !exact_height {
            min_height = min_height.max(height);
            max_height = max_height.max(min_height);
        }
        if let Some(size) = fixed_size {
            min_width = size.width.max(0.0);
            max_width = min_width;
            min_height = size.height.max(0.0);
            max_height = min_height;
        }
        if min_width > 0.0 || min_height > 0.0 || max_width.is_finite() || max_height.is_finite() {
            decorated = decorated.constraints(Constraints::new(
                min_width, max_width, min_height, max_height,
            ));
        }

        let mut decorated: Widget = decorated.into();
        if let Some(builder) = self.style.background_builder.as_ref() {
            decorated = builder.build(decorated, state);
        }

        // Flutter's `_MaterialInterior` tweens elevation and shadow color over
        // `animationDuration` (`kThemeChangeDuration`) with `fastOutSlowIn`.
        // A button that can rise keeps its shadow layer at every elevation,
        // so the content keeps its state while the shadow animates.
        let can_rise = [
            ControlState::empty(),
            ControlState::HOVERED,
            ControlState::FOCUSED,
            ControlState::PRESSED,
            ControlState::DISABLED,
            ControlState::SELECTED,
        ]
        .into_iter()
        .any(|probe| self.style.resolve_elevation(probe | state, theme) > 0.0);
        let visual = if can_rise {
            let shadow = self.style.resolve_shadow_color(state, theme);
            TweenAnimationBuilder::new(
                (elevation, shadow),
                self.style
                    .animation_duration
                    .unwrap_or(Duration::from_millis(200)),
                |_, (elevation, shadow): (f32, Color), child| -> Widget {
                    let child = child.unwrap_or_else(|| SizedBox::shrink().into());
                    let shadow = if elevation > 0.0 {
                        shadow
                    } else {
                        Color::TRANSPARENT
                    };
                    DropShadow::new(
                        Offset::new(0.0, elevation * 0.18),
                        (elevation * 0.55).max(1.0),
                        shadow,
                        child,
                    )
                    .into()
                },
            )
            .curve(Curve::FastOutSlowIn)
            .child(decorated)
            .into()
        } else {
            decorated
        };
        // Flutter's `_InputPadding` for `MaterialTapTargetSize.padded`: the
        // target is at least 48x48 with the visual centered in it, which
        // keeps its own size.
        if self.style.tap_target_size == Some(TapTargetSize::Padded) && fixed_size.is_none() {
            ConstrainedBox::new(
                Constraints::new(48.0, f32::INFINITY, 48.0, f32::INFINITY),
                Align::new(Alignment::CENTER, visual)
                    .width_factor(1.0)
                    .height_factor(1.0),
            )
            .into()
        } else {
            visual
        }
    }
}

fn blend_overlay(base: Color, overlay: Color) -> Color {
    let source_alpha = overlay.alpha as f32 / 255.0;
    if source_alpha <= 0.0 {
        return base;
    }
    let destination_alpha = base.alpha as f32 / 255.0;
    let output_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
    if output_alpha <= f32::EPSILON {
        return Color::TRANSPARENT;
    }
    let channel = |source: u8, destination: u8| {
        ((source as f32 * source_alpha
            + destination as f32 * destination_alpha * (1.0 - source_alpha))
            / output_alpha)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgba(
        channel(overlay.red, base.red),
        channel(overlay.green, base.green),
        channel(overlay.blue, base.blue),
        (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn has_visible_border(border: &Border) -> bool {
    [border.top, border.right, border.bottom, border.left]
        .into_iter()
        .any(|side| side.width > 0.0 && side.color.alpha > 0)
}

impl From<Button> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Button) -> Self {
        let value = Rc::new(value);
        let semantic_label = value.semantic_label();
        // Most buttons build once: the first build takes the label gathered
        // here, a later one gathers it again.
        let gathered = Cell::new(semantic_label.clone());
        let widget = Widget::with_mounted_value(Ink::new, move |ink, context| {
            let semantic_label = gathered.take().or_else(|| value.semantic_label());
            let theme = crate::theme::current_control_theme(context);
            value.build_retained(theme, ink, semantic_label)
        });
        match semantic_label {
            Some(label) => widget.accessibility_label(label),
            None => widget,
        }
    }
}

/// Declares a preset button: a [`Button`] with a different default style.
macro_rules! preset_button {
    ($(#[$meta:meta])* $name:ident, $style:expr) => {
        $(#[$meta])*
        #[derive(Clone, TypedBuilder)]
        pub struct $name {
            #[builder(default, setter(strip_option, into))]
            label: Option<String>,
            #[builder(default, setter(strip_option, into))]
            child: Option<Widget>,
            #[builder(default = $style)]
            style: ButtonStyle,
            #[builder(default = true)]
            enabled: bool,
            #[builder(default)]
            focusable_when_disabled: bool,
            #[builder(default)]
            loading: bool,
            #[builder(
                default,
                setter(
                    fn transform<F>(callback: F) -> Option<Rc<dyn Fn() + 'static>>
                    where
                        F: Fn() + 'static,
                    {
                        Some(Rc::new(callback))
                    }
                )
            )]
            on_click: Option<Rc<dyn Fn() + 'static>>,
        }

        impl Default for $name {
            fn default() -> Self {
                Self::builder().build()
            }
        }

        impl $name {
            #[must_use]
            pub fn new(label: impl Into<String>) -> Self {
                Self::builder().label(label).build()
            }

            #[must_use]
            pub fn with_child(child: impl Into<Widget>) -> Self {
                Self::builder().child(child).build()
            }

            #[must_use]
            pub fn label(mut self, label: impl Into<String>) -> Self {
                self.label = Some(label.into());
                self.child = None;
                self
            }

            #[must_use]
            pub fn child(mut self, child: impl Into<Widget>) -> Self {
                self.child = Some(child.into());
                self.label = None;
                self
            }

            #[must_use]
            pub fn content(self, content: impl Into<Widget>) -> Self {
                self.child(content)
            }

            #[must_use]
            pub fn style(mut self, style: ButtonStyle) -> Self {
                self.style = style;
                self
            }
            #[must_use]
            pub fn enabled(mut self, enabled: bool) -> Self {
                self.enabled = enabled;
                self
            }
            #[must_use]
            pub fn on_click(mut self, callback: impl Fn() + 'static) -> Self {
                self.on_click = Some(Rc::new(callback));
                self
            }
            #[must_use]
            pub fn focusable_when_disabled(mut self, value: bool) -> Self {
                self.focusable_when_disabled = value;
                self
            }
            #[must_use]
            pub fn loading(mut self, value: bool) -> Self {
                self.loading = value;
                self
            }

            fn into_button(self) -> Button {
                Button {
                    label: self.label,
                    child: self.child,
                    icon: None,
                    style: self.style,
                    enabled: self.enabled,
                    focusable_when_disabled: self.focusable_when_disabled,
                    loading: self.loading,
                    on_click: self.on_click,
                }
            }
        }

        impl From<$name> for Widget {
            #[cfg_attr(debug_assertions, track_caller)]
            fn from(value: $name) -> Self {
                value.into_button().into()
            }
        }
    };
}

preset_button!(
    /// Primary high-emphasis action button.
    PrimaryButton,
    ButtonStyle::new().variant(ButtonVariant::Primary)
);

preset_button!(
    /// Ghost/flat button for toolbars and lightweight actions.
    GhostButton,
    ButtonStyle::new().variant(ButtonVariant::Ghost)
);

preset_button!(
    /// Compact square icon button.
    IconButton,
    ButtonStyle::new()
        .variant(ButtonVariant::Ghost)
        .padding(EdgeInsets::all(4.0))
        .height(28.0)
);
