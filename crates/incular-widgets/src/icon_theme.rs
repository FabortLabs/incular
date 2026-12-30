//! Standalone theming for vector, glyph, and image icons.

use incular_core::Color;
use incular_rendering::Shadow;
use std::{
    any::{Any, TypeId},
    borrow::Cow,
    hash::{Hash, Hasher},
    rc::Rc,
    sync::Arc,
};

use crate::glyph_icon::{GlyphIconAxes, validated_icon_fill, validated_positive_axis};
use crate::inherited_data::ThemeCapture;
use crate::tree::InheritedScopeValue;
use crate::{BuildContext, Builder, DefaultTextStyle, Widget};

/// Optional icon properties, reusable independently of the widget subtree.
#[derive(Clone, Debug, Default)]
pub struct IconThemeData {
    size: Option<f32>,
    fill: Option<f32>,
    weight: Option<f32>,
    grade: Option<f32>,
    optical_size: Option<f32>,
    color: Option<Color>,
    opacity: Option<f32>,
    shadows: Option<Arc<[Shadow]>>,
    apply_text_scaling: Option<bool>,
}

macro_rules! property {
    ($name:ident, $getter:ident, $ty:ty, $parameter:ident => $value:expr) => {
        #[must_use]
        pub fn $name(mut self, $parameter: $ty) -> Self {
            self.$name = Some($value);
            self
        }

        #[must_use]
        pub const fn $getter(&self) -> Option<$ty> {
            self.$name
        }
    };
}

impl IconThemeData {
    /// An unspecified theme. All properties may fall back at the point of use.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            size: None,
            fill: None,
            weight: None,
            grade: None,
            optical_size: None,
            color: None,
            opacity: None,
            shadows: None,
            apply_text_scaling: None,
        }
    }

    /// The widget library's concrete, non-design-system defaults.
    #[must_use]
    pub const fn fallback() -> Self {
        Self {
            size: Some(24.),
            fill: Some(0.),
            weight: Some(400.),
            grade: Some(0.),
            optical_size: Some(48.),
            color: Some(Color::BLACK),
            opacity: Some(1.),
            shadows: None,
            apply_text_scaling: Some(false),
        }
    }

    property!(size, size_value, f32, size => size.max(0.));
    property!(fill, fill_value, f32, fill => validated_icon_fill(fill));
    property!(weight, weight_value, f32, weight => validated_positive_axis(weight, "weight"));
    property!(grade, grade_value, f32, grade => grade);
    property!(optical_size, optical_size_value, f32, size => validated_positive_axis(size, "optical size"));
    property!(color, color_value, Color, color => color);
    property!(apply_text_scaling, apply_text_scaling_value, bool, apply => apply);

    #[must_use]
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = Some(opacity);
        self
    }

    #[must_use]
    pub fn opacity_value(&self) -> Option<f32> {
        self.opacity.map(|value| {
            if value.is_nan() {
                1.
            } else {
                value.clamp(0., 1.)
            }
        })
    }

    /// Sets shadows, preserving an explicitly empty list over inherited shadows.
    #[must_use]
    pub fn shadows(mut self, shadows: impl Into<Arc<[Shadow]>>) -> Self {
        self.shadows = Some(shadows.into());
        self
    }

    #[must_use]
    pub fn shadows_value(&self) -> Option<&[Shadow]> {
        self.shadows.as_deref()
    }

    #[must_use]
    pub const fn is_concrete(&self) -> bool {
        self.size.is_some()
            && self.fill.is_some()
            && self.weight.is_some()
            && self.grade.is_some()
            && self.optical_size.is_some()
            && self.color.is_some()
            && self.opacity.is_some()
            && self.apply_text_scaling.is_some()
    }

    /// Copies this theme, replacing only properties specified in `overrides`.
    #[must_use]
    pub fn copy_with(&self, overrides: &Self) -> Self {
        Self {
            size: overrides.size.or(self.size),
            fill: overrides.fill.or(self.fill),
            weight: overrides.weight.or(self.weight),
            grade: overrides.grade.or(self.grade),
            optical_size: overrides.optical_size.or(self.optical_size),
            color: overrides.color.or(self.color),
            opacity: overrides.opacity_value().or_else(|| self.opacity_value()),
            shadows: overrides.shadows.clone().or_else(|| self.shadows.clone()),
            apply_text_scaling: overrides.apply_text_scaling.or(self.apply_text_scaling),
        }
    }

    #[must_use]
    pub fn merge(&self, overrides: Option<&Self>) -> Self {
        overrides.map_or_else(|| self.clone(), |other| self.copy_with(other))
    }

    /// Interpolates numeric properties from zero when one endpoint is absent.
    /// Color keeps its RGB when fading to or from absence; unpaired shadows
    /// scale their blur and offset, not opacity. Discrete properties switch
    /// at the midpoint. Identical non-null inputs keep their allocation.
    #[must_use]
    pub fn lerp<'a>(a: Option<&'a Self>, b: Option<&'a Self>, t: f32) -> Cow<'a, Self> {
        if let (Some(a), Some(b)) = (a, b)
            && std::ptr::eq(a, b)
        {
            return Cow::Borrowed(a);
        }
        static EMPTY: IconThemeData = IconThemeData::new();
        let (a, b) = (a.unwrap_or(&EMPTY), b.unwrap_or(&EMPTY));
        let number = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (None, None) => None,
            (Some(a), Some(b)) if a == b || a.is_nan() && b.is_nan() => Some(a),
            (a, b) => {
                let (a, b) = (a.unwrap_or(0.), b.unwrap_or(0.));
                debug_assert!(
                    a.is_finite() && b.is_finite() && t.is_finite(),
                    "icon theme interpolation requires finite differing values and t"
                );
                Some(a * (1. - t) + b * t)
            }
        };
        let shadows = match (a.shadows_value(), b.shadows_value()) {
            (None, None) => None,
            (a, b) => {
                Some(Shadow::lerp_list(a.unwrap_or_default(), b.unwrap_or_default(), t).into())
            }
        };
        let theme = Self {
            size: number(a.size, b.size),
            fill: number(a.fill, b.fill),
            weight: number(a.weight, b.weight),
            grade: number(a.grade, b.grade),
            optical_size: number(a.optical_size, b.optical_size),
            color: mix_icon_color(a.color, b.color, t),
            opacity: number(a.opacity_value(), b.opacity_value()),
            shadows,
            apply_text_scaling: if t < 0.5 {
                a.apply_text_scaling
            } else {
                b.apply_text_scaling
            },
        };
        if let Some(fill) = theme.fill {
            validated_icon_fill(fill);
        }
        if let Some(weight) = theme.weight {
            validated_positive_axis(weight, "weight");
        }
        if let Some(size) = theme.optical_size {
            validated_positive_axis(size, "optical size");
        }
        Cow::Owned(theme)
    }
}

fn mix_icon_color(a: Option<Color>, b: Option<Color>, t: f32) -> Option<Color> {
    let fade = |mut color: Color, factor: f32| {
        color.alpha = (f32::from(color.alpha) * factor).round().clamp(0., 255.) as u8;
        color
    };
    match (a, b) {
        (None, None) => None,
        (Some(a), None) => Some(fade(a, 1. - t)),
        (None, Some(b)) => Some(fade(b, t)),
        (Some(a), Some(b)) => Some(a.lerp_unclamped(b, t)),
    }
}

impl PartialEq for IconThemeData {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size
            && self.fill == other.fill
            && self.weight == other.weight
            && self.grade == other.grade
            && self.optical_size == other.optical_size
            && self.color == other.color
            && self.opacity_value() == other.opacity_value()
            && self.shadows == other.shadows
            && self.apply_text_scaling == other.apply_text_scaling
    }
}

impl Hash for IconThemeData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let bits = |value: f32| if value == 0. { 0 } else { value.to_bits() };
        self.size.map(bits).hash(state);
        self.fill.map(bits).hash(state);
        self.weight.map(bits).hash(state);
        self.grade.map(bits).hash(state);
        self.optical_size.map(bits).hash(state);
        self.color.hash(state);
        self.opacity_value().map(bits).hash(state);
        self.apply_text_scaling.hash(state);
        self.shadows
            .as_ref()
            .map(|shadows| shadows.len())
            .hash(state);
        if let Some(shadows) = &self.shadows {
            for shadow in shadows.iter() {
                shadow.color.hash(state);
                bits(shadow.offset.x).hash(state);
                bits(shadow.offset.y).hash(state);
                bits(shadow.blur_radius).hash(state);
            }
        }
    }
}
/// Ambient icon configuration for the enclosed subtree.
#[derive(Clone, Debug, PartialEq)]
pub struct IconTheme {
    data: IconThemeData,
    child: Widget,
}

/// A typed builder that requires a child before building the theme.
#[derive(Clone, Debug)]
pub struct IconThemeBuilder<Child = ()> {
    data: IconThemeData,
    child: Child,
}

macro_rules! forward_theme_property {
    ($name:ident, $ty:ty) => {
        #[must_use]
        pub fn $name(mut self, value: $ty) -> Self {
            self.data = self.data.$name(value);
            self
        }
    };
}

macro_rules! forward_theme_properties {
    () => {
        forward_theme_property!(size, f32);
        forward_theme_property!(fill, f32);
        forward_theme_property!(weight, f32);
        forward_theme_property!(grade, f32);
        forward_theme_property!(optical_size, f32);
        forward_theme_property!(color, Color);
        forward_theme_property!(opacity, f32);
        forward_theme_property!(apply_text_scaling, bool);
        forward_theme_property!(shadows, impl Into<Arc<[Shadow]>>);
    };
}

impl IconTheme {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::from_data(IconThemeData::new(), child)
    }

    #[must_use]
    pub fn from_data(data: IconThemeData, child: impl Into<Widget>) -> Self {
        Self {
            data,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn builder() -> IconThemeBuilder {
        IconThemeBuilder {
            data: IconThemeData::new(),
            child: (),
        }
    }

    #[must_use]
    pub const fn data(&self) -> &IconThemeData {
        &self.data
    }

    /// Returns concrete closest-scope properties, otherwise library defaults.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> IconThemeData {
        let fallback = IconThemeData::fallback();
        context.depend_on::<Self>().map_or_else(
            || fallback.clone(),
            |theme| {
                if theme.data.is_concrete() {
                    theme.data.clone()
                } else {
                    fallback.copy_with(&theme.data)
                }
            },
        )
    }

    /// Merges specific fields into the current theme instead of masking it.
    #[must_use]
    pub fn merge(data: IconThemeData, child: impl Into<Widget>) -> Widget {
        let child = child.into();
        Builder::new(move |context| {
            let parent = context.depend_on::<Self>();
            let data = match parent.as_ref() {
                Some(parent) => parent.data.copy_with(&data),
                None => IconThemeData::fallback().copy_with(&data),
            };
            Self::from_data(data, child.clone()).into()
        })
        .into()
    }

    forward_theme_properties!();

    pub(crate) const fn icon_size(&self) -> Option<f32> {
        self.data.size_value()
    }

    pub(crate) const fn icon_applies_text_scaling(&self) -> Option<bool> {
        self.data.apply_text_scaling_value()
    }

    pub(crate) const fn icon_color(&self) -> Option<Color> {
        self.data.color_value()
    }

    pub(crate) fn icon_opacity(&self) -> f32 {
        self.data.opacity_value().unwrap_or(1.)
    }

    pub(crate) const fn glyph_axes(&self) -> GlyphIconAxes {
        GlyphIconAxes {
            fill: self.data.fill_value(),
            weight: self.data.weight_value(),
            grade: self.data.grade_value(),
            optical_size: self.data.optical_size_value(),
        }
    }
}

impl<Child> IconThemeBuilder<Child> {
    forward_theme_properties!();

    #[must_use]
    pub fn data(mut self, data: IconThemeData) -> Self {
        self.data = data;
        self
    }
}

impl IconThemeBuilder {
    #[must_use]
    pub fn child(self, child: impl Into<Widget>) -> IconThemeBuilder<Widget> {
        IconThemeBuilder {
            data: self.data,
            child: child.into(),
        }
    }
}

impl IconThemeBuilder<Widget> {
    #[must_use]
    pub fn build(self) -> IconTheme {
        IconTheme::from_data(self.data, self.child)
    }
}

impl From<IconTheme> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: IconTheme) -> Self {
        let child = value.child.clone();
        Widget::scope_value(value.into_scope(), child)
    }
}

impl IconTheme {
    fn into_scope(self) -> InheritedScopeValue {
        static CAPTURE: ThemeCapture = ThemeCapture {
            theme_type: TypeId::of::<IconTheme>(),
            snapshot: |scope| {
                let theme = scope.shared_value::<IconTheme>().expect("the icon theme");
                let data = theme.data.clone();
                Rc::new(move |child| IconTheme::from_data(data.clone(), child).into())
            },
        };
        fn data(theme: &dyn Any) -> Option<&IconThemeData> {
            Some(&theme.downcast_ref::<IconTheme>()?.data)
        }
        InheritedScopeValue::compared_with(Rc::new(self), |previous, next| {
            data(previous) != data(next)
        })
        .captured_by(&CAPTURE)
    }
}

/// The text style and the icon theme of a surface, published by one element:
/// `DefaultTextStyle` around an `IconTheme` around the child of `text`.
#[must_use]
pub fn text_and_icon_theme(text: DefaultTextStyle, icons: IconThemeData) -> Widget {
    let icons = IconTheme::from_data(icons, text.child.clone()).into_scope();
    let (scope, child) = text.into_scope(Some(icons));
    Widget::scope_value(scope, child)
}
