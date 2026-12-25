//! Material ink: a coloured background, and surfaces with ripples.

use crate::catalog::theme_of;
use crate::material_theme::{StateProperty, ThemeData, WidgetState, WidgetStates};
use incular_controls::ControlTheme;
use incular_controls::ink::{Ink as MountedInk, InkShape, InkStyle, inked};
use incular_controls::styles::SplashFactory;
use incular_core::Color;
use incular_widgets::internal::ActionSurface;
use incular_widgets::{
    BorderRadius, BoxDecoration, Builder, GestureDetector, HitTestBehavior, MouseCursor, Widget,
};
use std::fmt;
use std::rc::Rc;
use typed_builder::TypedBuilder;

/// Material ink background wrapper.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Ink {
    #[builder(default, setter(strip_option))]
    pub color: Option<Color>,
    #[builder(setter(into))]
    pub child: Widget,
}

impl Ink {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            color: None,
            child: child.into(),
        }
    }
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

impl From<Ink> for Widget {
    fn from(value: Ink) -> Self {
        let mut decoration = BoxDecoration::new();
        if let Some(color) = value.color {
            decoration = decoration.color(color);
        }
        incular_widgets::DecoratedBox::new(value.child)
            .decoration(decoration)
            .into()
    }
}

/// `Material.defaultSplashRadius`.
const DEFAULT_SPLASH_RADIUS: f32 = 35.0;

/// The ink that Flutter's `InkWell` takes from the theme.
pub(crate) fn theme_ink(theme: &ThemeData, border_radius: BorderRadius) -> InkStyle {
    let colors = theme.colors();
    InkStyle {
        hover: colors.hover_color,
        focus: colors.focus_color,
        highlight: colors.highlight_color,
        splash: colors.splash_color,
        splash_factory: theme.core().splash_factory,
        shape: InkShape::Contained(border_radius),
    }
}

/// [`theme_ink`] for a widget that is built from control tokens alone.
pub(crate) fn control_ink(theme: &ControlTheme) -> InkStyle {
    InkStyle {
        hover: theme.colors.hover_overlay,
        focus: theme.colors.focus_ring,
        highlight: theme.colors.pressed_overlay,
        splash: theme.colors.pressed_overlay,
        splash_factory: SplashFactory::Ripple,
        shape: InkShape::Contained(BorderRadius::ZERO),
    }
}

/// An `InkWell` with an `overlayColor` that is `color` at these opacities. The
/// pressed one colours the highlight and the splash.
pub(crate) fn overlay_ink(theme: &ThemeData, color: Color, opacities: [f32; 3]) -> InkStyle {
    let [hover, focus, pressed] =
        opacities.map(|opacity| crate::material_theme::helpers::alpha(color, opacity));
    InkStyle {
        hover,
        focus,
        highlight: pressed,
        splash: pressed,
        ..theme_ink(theme, BorderRadius::ZERO)
    }
}

/// The parts of a widget that is one `InkWell` over its own background.
pub(crate) struct InkSurface {
    pub style: InkStyle,
    pub enabled: bool,
    pub on_tap: Option<Rc<dyn Fn()>>,
    pub content: Widget,
}

impl InkSurface {
    /// `background` paints under the ink, as the `Material` or the `Ink`
    /// around Flutter's `InkWell` does. `surface` sets what is left.
    pub(crate) fn build(
        self,
        background: impl Fn(Widget) -> Widget + 'static,
        surface: impl Fn(ActionSurface) -> ActionSurface + 'static,
    ) -> Widget {
        let Self {
            style,
            enabled,
            on_tap,
            content,
        } = self;
        let active = enabled && on_tap.is_some();
        inked(
            move |ink| background(ink.under(style, active, content.clone())),
            move |raw| {
                let raw = raw.enabled(enabled);
                surface(match &on_tap {
                    Some(on_tap) => raw.on_click_shared(on_tap.clone()),
                    None => raw,
                })
            },
        )
    }
}

/// Declares `InkResponse` and `InkWell`, which take the same properties.
macro_rules! ink_widget {
    ($(#[$meta:meta])* $name:ident, contained: $contained:literal) => {
        $(#[$meta])*
        #[derive(Clone, TypedBuilder)]
        pub struct $name {
            #[builder(setter(into))]
            child: Widget,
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
            on_tap: Option<Rc<dyn Fn()>>,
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
            on_long_press: Option<Rc<dyn Fn()>>,
            #[builder(
                default,
                setter(
                    fn transform<F>(callback: F) -> Option<Rc<dyn Fn(bool)>>
                    where
                        F: Fn(bool) + 'static,
                    {
                        Some(Rc::new(callback))
                    }
                )
            )]
            on_hover: Option<Rc<dyn Fn(bool)>>,
            #[builder(default, setter(strip_option))]
            hover_color: Option<Color>,
            #[builder(default, setter(strip_option))]
            focus_color: Option<Color>,
            #[builder(default, setter(strip_option))]
            highlight_color: Option<Color>,
            #[builder(default, setter(strip_option))]
            splash_color: Option<Color>,
            /// Goes before the four colors above.
            #[builder(default, setter(strip_option))]
            overlay_color: Option<StateProperty<Color>>,
            #[builder(default, setter(strip_option))]
            splash_factory: Option<SplashFactory>,
            #[builder(default, setter(strip_option))]
            border_radius: Option<BorderRadius>,
            /// Of the highlight, when it is a circle.
            #[builder(default, setter(strip_option))]
            radius: Option<f32>,
            #[builder(default, setter(strip_option))]
            mouse_cursor: Option<MouseCursor>,
            #[builder(default)]
            autofocus: bool,
            #[builder(default = $contained)]
            contained: bool,
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }

        impl $name {
            #[must_use]
            pub fn new(child: impl Into<Widget>) -> Self {
                Self::builder().child(child).build()
            }

            #[must_use]
            pub fn on_tap(mut self, callback: impl Fn() + 'static) -> Self {
                self.on_tap = Some(Rc::new(callback));
                self
            }

            #[must_use]
            pub fn on_long_press(mut self, callback: impl Fn() + 'static) -> Self {
                self.on_long_press = Some(Rc::new(callback));
                self
            }

            /// Called with whether a mouse is over the surface.
            #[must_use]
            pub fn on_hover(mut self, callback: impl Fn(bool) + 'static) -> Self {
                self.on_hover = Some(Rc::new(callback));
                self
            }

            #[must_use]
            pub fn hover_color(mut self, color: Color) -> Self {
                self.hover_color = Some(color);
                self
            }

            #[must_use]
            pub fn focus_color(mut self, color: Color) -> Self {
                self.focus_color = Some(color);
                self
            }

            /// Of the whole surface while it is pressed.
            #[must_use]
            pub fn highlight_color(mut self, color: Color) -> Self {
                self.highlight_color = Some(color);
                self
            }

            #[must_use]
            pub fn splash_color(mut self, color: Color) -> Self {
                self.splash_color = Some(color);
                self
            }

            /// The hovered, focused and pressed colors in one. It goes before
            /// the separate ones.
            #[must_use]
            pub fn overlay_color(mut self, color: StateProperty<Color>) -> Self {
                self.overlay_color = Some(color);
                self
            }

            #[must_use]
            pub fn splash_factory(mut self, factory: SplashFactory) -> Self {
                self.splash_factory = Some(factory);
                self
            }

            #[must_use]
            pub fn border_radius(mut self, radius: BorderRadius) -> Self {
                self.border_radius = Some(radius);
                self
            }

            #[must_use]
            pub fn mouse_cursor(mut self, cursor: MouseCursor) -> Self {
                self.mouse_cursor = Some(cursor);
                self
            }

            #[must_use]
            pub fn autofocus(mut self, autofocus: bool) -> Self {
                self.autofocus = autofocus;
                self
            }

            fn style(&self, theme: &ThemeData) -> InkStyle {
                let overlay = |state, own: Option<Color>, inherited| {
                    self.overlay_color
                        .as_ref()
                        .and_then(|color| color.maybe_resolve(WidgetStates::from(state)))
                        .or(own)
                        .unwrap_or(inherited)
                };
                let inherited = theme_ink(theme, self.border_radius.unwrap_or(BorderRadius::ZERO));
                InkStyle {
                    hover: overlay(WidgetState::Hovered, self.hover_color, inherited.hover),
                    focus: overlay(WidgetState::Focused, self.focus_color, inherited.focus),
                    highlight: overlay(
                        WidgetState::Pressed,
                        self.highlight_color,
                        inherited.highlight,
                    ),
                    splash: overlay(WidgetState::Pressed, self.splash_color, inherited.splash),
                    splash_factory: self.splash_factory.unwrap_or(inherited.splash_factory),
                    shape: if self.contained {
                        inherited.shape
                    } else {
                        InkShape::Circle(self.radius.unwrap_or(DEFAULT_SPLASH_RADIUS))
                    },
                }
            }

            fn build(&self, theme: &ThemeData) -> Widget {
                let enabled = self.on_tap.is_some() || self.on_long_press.is_some();
                let (style, content) = (self.style(theme), self.child.clone());
                let value = self.clone();
                let surface = inked(
                    move |ink: &Rc<MountedInk>| ink.under(style, enabled, content.clone()),
                    move |raw| {
                        let mut raw = raw.enabled(enabled).autofocus(value.autofocus);
                        if let Some(on_tap) = &value.on_tap {
                            raw = raw.on_click_shared(on_tap.clone());
                        }
                        if let Some(on_hover) = value.on_hover.clone() {
                            let on_exit = on_hover.clone();
                            raw = raw.on_hover(move || on_hover(true)).on_exit(move || on_exit(false));
                        }
                        if enabled {
                            raw = raw.mouse_cursor(value.mouse_cursor.unwrap_or(MouseCursor::Click));
                        }
                        raw
                    },
                );
                match self.on_long_press.clone() {
                    Some(on_long_press) => GestureDetector::new(surface)
                        .behavior(HitTestBehavior::Opaque)
                        .on_long_press(move || on_long_press())
                        .into(),
                    None => surface,
                }
            }
        }

        impl From<$name> for Widget {
            fn from(value: $name) -> Self {
                Builder::new(move |context| value.build(&theme_of(context))).into()
            }
        }
    };
}

ink_widget!(
    /// Flutter's `InkWell`: a rectangle to press that shows ink within its
    /// `border_radius`. What is not set comes from the [`ThemeData`].
    InkWell,
    contained: true
);

ink_widget!(
    /// Flutter's `InkResponse`: a surface to press whose highlight is a circle
    /// around its middle, and whose splash may leave it.
    InkResponse,
    contained: false
);

impl InkResponse {
    /// Keeps the ink within the surface, as in an [`InkWell`].
    #[must_use]
    pub fn contained_ink_well(mut self, contained: bool) -> Self {
        self.contained = contained;
        self
    }

    /// The radius of the round highlight: 35 unless set.
    #[must_use]
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }
}
