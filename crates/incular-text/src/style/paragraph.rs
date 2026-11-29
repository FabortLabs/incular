use super::{
    FontFamily, FontStyle, FontWeight, LineHeight, StrutStyle, TextAlign, TextHeightBehavior,
    TextScaler, TextStyle,
};
use crate::Hyphens;
use incular_config::{TextDirection, WidgetDefaults};

/// Optional overrides when converting a text style to paragraph defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParagraphStyleOptions {
    pub text_align: Option<TextAlign>,
    pub text_direction: Option<TextDirection>,
    pub text_scaler: TextScaler,
    pub ellipsis: Option<String>,
    pub max_lines: Option<usize>,
    pub text_height_behavior: Option<TextHeightBehavior>,
    pub hyphens: Option<Hyphens>,
    pub locale: Option<String>,
    pub font_family: Option<FontFamily>,
    pub font_size: Option<f32>,
    pub font_weight: Option<FontWeight>,
    pub font_style: Option<FontStyle>,
    pub height: Option<LineHeight>,
    pub strut_style: Option<StrutStyle>,
}

/// Resolved paragraph defaults, with scaling applied once to the font and
/// optional strut. Unspecified typography remains distinct from overrides.
#[derive(Clone, Debug, PartialEq)]
pub struct ParagraphStyle {
    pub text_align: Option<TextAlign>,
    pub text_direction: Option<TextDirection>,
    pub ellipsis: Option<String>,
    pub max_lines: Option<usize>,
    pub text_height_behavior: Option<TextHeightBehavior>,
    pub hyphens: Option<Hyphens>,
    pub locale: Option<String>,
    pub font_family: Option<FontFamily>,
    pub font_size: f32,
    pub font_weight: Option<FontWeight>,
    pub font_style: Option<FontStyle>,
    pub height: Option<LineHeight>,
    pub strut_style: Option<StrutStyle>,
}

impl TextStyle {
    /// Flutter's `getParagraphStyle`: resolve overrides, use 14 logical
    /// pixels for an unspecified size, then apply the supplied text scaler.
    #[must_use]
    pub fn get_paragraph_style(&self, options: ParagraphStyleOptions) -> ParagraphStyle {
        debug_assert!(options.max_lines != Some(0), "max lines must be positive");
        debug_assert!(
            !matches!(options.height, Some(LineHeight::Multiplier(v) | LineHeight::Absolute(v)) if v.is_nan()),
            "TextStyle.height must not be NaN."
        );
        let size = options
            .font_size
            .or_else(|| self.has_explicit_size.then_some(self.size))
            .unwrap_or(WidgetDefaults::DEFAULT.text_size);
        ParagraphStyle {
            text_align: options.text_align,
            text_direction: options.text_direction,
            ellipsis: options.ellipsis,
            max_lines: options.max_lines,
            text_height_behavior: options.text_height_behavior.or_else(|| {
                self.leading_distribution
                    .map(|leading_distribution| TextHeightBehavior {
                        leading_distribution,
                        ..TextHeightBehavior::default()
                    })
            }),
            hyphens: options.hyphens,
            locale: options.locale,
            font_family: options
                .font_family
                .or_else(|| self.has_explicit_family.then(|| self.family.clone())),
            font_size: options.text_scaler.scale(size),
            font_weight: options
                .font_weight
                .or_else(|| self.has_explicit_weight.then_some(self.weight)),
            font_style: options
                .font_style
                .or_else(|| self.has_explicit_style.then_some(self.style)),
            height: options.height.or(self.line_height),
            strut_style: options
                .strut_style
                .map(|style| style.scaled(options.text_scaler)),
        }
    }
}
