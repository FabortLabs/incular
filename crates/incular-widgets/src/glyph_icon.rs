//! Font-backed icons use the same retained paragraph pipeline as ordinary text.

use incular_config::{Alignment, TextDirection};
use incular_core::{Color, Transform as CoreTransform};
use incular_rendering::{BlendMode, Shadow};
use incular_text::{
    FontVariation, FontWeight, IconData, RichText, TextForegroundBlend, TextLeadingDistribution,
    TextOverflow, TextScaler, TextSpan,
};
use std::sync::Arc;

use crate::{
    Builder, Center, IconTheme, MediaQuery, RichParagraph, Semantics, SizedBox, Transform, Widget,
};

/// A font glyph icon, or an empty icon square when the data is absent.
///
/// This is the font-backed counterpart to the vector-path [crate::Icon].
/// Both render through Incular's existing retained renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphIcon {
    icon: Option<IconData>,
    size: Option<f32>,
    color: Option<Color>,
    font_weight: Option<FontWeight>,
    blend: Option<TextForegroundBlend>,
    axes: GlyphIconAxes,
    shadows: Option<Arc<[Shadow]>>,
    apply_text_scaling: Option<bool>,
    semantic_label: Option<String>,
    text_direction: Option<TextDirection>,
}

impl GlyphIcon {
    #[must_use]
    pub fn new(icon: impl Into<Option<IconData>>) -> Self {
        Self {
            icon: icon.into(),
            size: None,
            color: None,
            font_weight: None,
            blend: None,
            axes: GlyphIconAxes::default(),
            shadows: None,
            apply_text_scaling: None,
            semantic_label: None,
            text_direction: None,
        }
    }

    /// Overrides the nearest IconTheme's square size, normally 24 logical pixels.
    #[must_use]
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size.max(0.));
        self
    }

    /// Overrides the nearest theme's icon color. Theme opacity still applies.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets an explicit glyph-foreground blend paint. Blends that require
    /// separate source and coverage sampling are rejected rather than
    /// substituted with an ordinary draw.
    pub fn blend_mode(mut self, mode: BlendMode) -> Result<Self, UnsupportedGlyphBlendMode> {
        self.blend = Some(match mode {
            BlendMode::SrcOver => TextForegroundBlend::SrcOver,
            BlendMode::Clear => TextForegroundBlend::Clear,
            mode => return Err(UnsupportedGlyphBlendMode(mode)),
        });
        Ok(self)
    }

    /// Chooses the paragraph font weight used to shape this glyph.
    #[must_use]
    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight = Some(weight);
        self
    }

    /// Sets the variable glyph fill (0 through 1).
    #[must_use]
    pub fn fill(mut self, fill: f32) -> Self {
        self.axes.fill = Some(validated_icon_fill(fill));
        self
    }

    /// Sets the variable font weight axis, distinct from the requested typeface weight.
    #[must_use]
    pub fn weight(mut self, weight: f32) -> Self {
        self.axes.weight = Some(validated_positive_axis(weight, "weight"));
        self
    }

    /// Sets the OpenType grade axis.
    #[must_use]
    pub fn grade(mut self, grade: f32) -> Self {
        self.axes.grade = Some(grade);
        self
    }

    /// Sets the OpenType optical size axis.
    #[must_use]
    pub fn optical_size(mut self, optical_size: f32) -> Self {
        self.axes.optical_size = Some(validated_positive_axis(optical_size, "optical size"));
        self
    }

    /// Overrides inherited shadows in paint order. An empty list disables them.
    #[must_use]
    pub fn shadows(mut self, shadows: impl Into<Arc<[Shadow]>>) -> Self {
        self.shadows = Some(shadows.into());
        self
    }

    /// Controls whether the box and glyph use the enclosing text scale.
    #[must_use]
    pub fn apply_text_scaling(mut self, apply: bool) -> Self {
        self.apply_text_scaling = Some(apply);
        self
    }

    /// Overrides the direction used to shape the glyph and mirror directional icons.
    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    /// Exposes an accessible label instead of the glyph's actual code point.
    /// Empty icons can provide the same label.
    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }
}

/// An icon blend operation not yet supported on the glyph coverage path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnsupportedGlyphBlendMode(pub BlendMode);

impl std::fmt::Display for UnsupportedGlyphBlendMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unsupported glyph foreground blend {:?}", self.0)
    }
}

impl std::error::Error for UnsupportedGlyphBlendMode {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GlyphIconAxes {
    pub(crate) fill: Option<f32>,
    pub(crate) weight: Option<f32>,
    pub(crate) grade: Option<f32>,
    pub(crate) optical_size: Option<f32>,
}

pub(crate) fn validated_icon_fill(fill: f32) -> f32 {
    debug_assert!((0. ..=1.).contains(&fill), "icon fill must be in [0, 1]");
    fill
}

pub(crate) fn validated_positive_axis(value: f32, name: &str) -> f32 {
    debug_assert!(value > 0., "icon {name} must be positive");
    value
}

impl GlyphIconAxes {
    fn resolve(self, theme: Self, supplemental: &[FontVariation]) -> [FontVariation; 4] {
        let resolve = |tag, explicit: Option<f32>, inherited, fallback| {
            let value = explicit
                .or(inherited)
                .or_else(|| {
                    supplemental
                        .iter()
                        .rev()
                        .find(|axis| axis.axis == tag)
                        .map(|axis| axis.value)
                })
                .unwrap_or(fallback);
            debug_assert!(
                (-32768. ..32768.).contains(&value),
                "icon variation must be representable as a signed 16.16 fixed-point value"
            );
            FontVariation::new(tag, value)
        };
        [
            resolve(*b"FILL", self.fill, theme.fill, 0.),
            resolve(*b"wght", self.weight, theme.weight, 400.),
            resolve(*b"GRAD", self.grade, theme.grade, 0.),
            resolve(*b"opsz", self.optical_size, theme.optical_size, 48.),
        ]
    }
}

impl From<GlyphIcon> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: GlyphIcon) -> Self {
        let requires_directionality = value.text_direction.is_none();
        let builder = Builder::new(move |context| {
            let direction = value
                .text_direction
                .or_else(|| context.text_direction())
                .expect("validated icon direction");
            let theme = context.depend_on::<IconTheme>();
            let size = value
                .size
                .or_else(|| theme.as_ref().and_then(IconTheme::icon_size))
                .unwrap_or(24.);
            let scale = value
                .apply_text_scaling
                .or_else(|| {
                    theme
                        .as_ref()
                        .and_then(IconTheme::icon_applies_text_scaling)
                })
                .unwrap_or(false);
            let size = if scale {
                MediaQuery::text_scaler_of(context).scale(size)
            } else {
                size
            };
            let mut square = SizedBox::square(size);

            if let Some(data) = &value.icon
                && let Some(glyph) = data.glyph()
            {
                let mut color = value
                    .color
                    .or_else(|| theme.as_ref().and_then(IconTheme::icon_color))
                    .unwrap_or(Color::BLACK);
                let opacity = theme.as_ref().map_or(1., IconTheme::icon_opacity);
                color.alpha = (f32::from(color.alpha) * opacity).round() as u8;
                let mut style = data
                    .text_style(size)
                    .inherit(false)
                    .height(Some(1.))
                    .leading_distribution(TextLeadingDistribution::Even);
                style = if let Some(mode) = value.blend {
                    style.foreground_with_blend(color, mode)
                } else {
                    style.color(color)
                };
                let supplemental = data.font_variations();
                let axes = value.axes.resolve(
                    theme
                        .as_ref()
                        .map_or_else(GlyphIconAxes::default, IconTheme::glyph_axes),
                    supplemental,
                );
                if supplemental.is_empty() {
                    style = style.font_variation_settings(&axes);
                } else {
                    // Keep additional OpenType axes from Incular's IconData,
                    // but don't emit duplicate settings for these four axes.
                    let combined: Vec<_> =
                        axes.into_iter()
                            .chain(supplemental.iter().copied().filter(|axis| {
                                !axes.iter().any(|standard| standard.axis == axis.axis)
                            }))
                            .collect();
                    style = style.font_variation_settings(&combined);
                }
                if let Some(shadows) = value.shadows.as_deref().or_else(|| {
                    theme
                        .as_ref()
                        .and_then(|theme| theme.data().shadows_value())
                }) {
                    style = style.shadows(shadows.iter().copied());
                }
                if let Some(weight) = value.font_weight {
                    style = style.font_weight(weight);
                }
                let glyph = RichParagraph::new(
                    RichText::new(TextSpan::new(glyph.to_string()).style(style))
                        .overflow(TextOverflow::Visible)
                        .text_scaler(TextScaler::NO_SCALING),
                )
                .text_direction(direction);
                let mut text = Widget::from(glyph);
                if data.match_text_direction_value() && direction == TextDirection::Rtl {
                    text = Transform::new(CoreTransform::scale_non_uniform(-1., 1.), text)
                        .alignment(Alignment::CENTER)
                        .transform_hit_tests(false)
                        .into();
                }
                square = square.child(Center::new(text));
            }

            // Keep this annotation structurally present even without a label,
            // so setting a label never replaces the paragraph or its glyphs.
            let mut semantics = Semantics::new(square).exclude_semantics(true);
            if let Some(label) = &value.semantic_label {
                semantics = semantics.label(label.clone());
            }
            semantics.into()
        });
        let builder = if requires_directionality {
            builder.require_directionality(&crate::tree::DirectionRequirement {
                widget: "Icon",
                reason: "provide a text direction or an enclosing Directionality",
            })
        } else {
            builder
        };
        builder.into()
    }
}
