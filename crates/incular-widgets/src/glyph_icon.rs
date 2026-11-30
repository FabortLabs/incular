//! Font-backed icons use the same retained paragraph pipeline as ordinary text.

use incular_config::{Alignment, TextDirection};
use incular_core::{Color, Transform as CoreTransform};
use incular_text::{
    FontWeight, IconData, RichText, TextLeadingDistribution, TextOverflow, TextScaler, TextSpan,
};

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

    /// Chooses the paragraph font weight used to shape this glyph.
    #[must_use]
    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight = Some(weight);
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

impl From<GlyphIcon> for Widget {
    fn from(value: GlyphIcon) -> Self {
        Builder::new(move |context| {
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
                    .color(color)
                    .height(Some(1.))
                    .leading_distribution(TextLeadingDistribution::Even);
                if let Some(weight) = value.font_weight {
                    style = style.font_weight(weight);
                }
                let direction = value.text_direction.or_else(|| context.text_direction());
                let mut glyph = RichParagraph::new(
                    RichText::new(TextSpan::new(glyph.to_string()).style(style))
                        .overflow(TextOverflow::Visible)
                        .text_scaler(TextScaler::NO_SCALING),
                );
                if let Some(direction) = direction {
                    glyph = glyph.text_direction(direction);
                }
                let mut text = Widget::from(glyph);
                if data.match_text_direction_value() && direction == Some(TextDirection::Rtl) {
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
        })
        .into()
    }
}
