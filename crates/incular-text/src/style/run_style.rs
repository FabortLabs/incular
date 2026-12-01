use std::fmt;

use incular_config::WidgetDefaults;
use incular_core::Color;

use super::text_style::FlutterStyleColor;
use super::{
    FontFamily, FontStyle, FontWeight, LineHeight, TextBaseline, TextDecoration,
    TextDecorationStyle, TextLeadingDistribution, TextScaler, TextShadow, TextStyle,
};

/// Engine-facing style of a single text run, before inheritance fills in
/// unspecified values. This view borrows names and lists and keeps solid
/// paint separate from a plain text color.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextRunStyle<'a> {
    pub color: Option<Color>,
    pub decoration: Option<TextDecoration>,
    pub decoration_color: Option<Color>,
    pub decoration_style: Option<TextDecorationStyle>,
    pub decoration_thickness: Option<f32>,
    pub font_weight: Option<FontWeight>,
    pub font_style: Option<FontStyle>,
    pub text_baseline: Option<TextBaseline>,
    pub font_family: Option<&'a str>,
    pub font_family_fallback: Option<&'a [FontFamily]>,
    pub font_size: Option<f32>,
    pub letter_spacing: Option<f32>,
    pub word_spacing: Option<f32>,
    pub height: Option<LineHeight>,
    pub leading_distribution: Option<TextLeadingDistribution>,
    pub locale: Option<&'a str>,
    /// Solid background paint, also produced from a plain background color.
    pub background: Option<Color>,
    /// Solid foreground paint; takes precedence over `color`.
    pub foreground: Option<Color>,
    pub foreground_paint: Option<&'a incular_rendering::Paint>,
    pub shadows: Option<&'a [TextShadow]>,
    /// Font engine settings retain the native OpenType settings syntax.
    pub font_features: Option<&'a str>,
    pub font_variations: Option<&'a str>,
}

impl TextStyle {
    /// Flutter's `getTextStyle` with unscaled font size.
    #[must_use]
    pub fn get_text_style(&self) -> TextRunStyle<'_> {
        self.get_scaled_text_style(TextScaler::no_scaling())
    }

    /// Resolves Flutter's legacy linear size override without changing the
    /// source style or the other painted run properties.
    #[must_use]
    pub fn get_text_style_with_scale_factor(&self, factor: f32) -> TextRunStyle<'_> {
        self.get_scaled_text_style(TextScaler::linear(factor))
    }

    /// Projects to the same run-level inputs with the requested text scaler.
    /// A scaler is applied to an explicit font size only; other metrics do
    /// not change. Use `get_paragraph_style` for paragraph defaults.
    #[must_use]
    pub fn get_scaled_text_style(&self, scaler: TextScaler) -> TextRunStyle<'_> {
        TextRunStyle {
            color: (self.foreground.is_none()
                && (self.has_explicit_color || self.color != Color::WHITE))
                .then_some(self.color),
            decoration: self.decoration,
            decoration_color: self.decoration_color,
            decoration_style: self.decoration_style,
            decoration_thickness: self.decoration_thickness,
            font_weight: self.specified_weight(),
            font_style: (self.has_explicit_style || self.style != FontStyle::Normal)
                .then_some(self.style),
            text_baseline: self.text_baseline,
            font_family: (self.has_explicit_family || self.family != FontFamily::SystemUi)
                .then(|| self.family.name()),
            font_family_fallback: (self.has_explicit_fallback_families
                || !self.fallback_families.is_empty())
            .then_some(self.fallback_families.as_ref()),
            font_size: (self.has_explicit_size || self.size != WidgetDefaults::DEFAULT.text_size)
                .then(|| scaler.scale(self.size)),
            letter_spacing: (self.has_explicit_letter_spacing || self.letter_spacing != 0.)
                .then_some(self.letter_spacing),
            word_spacing: self.word_spacing,
            height: self.line_height,
            leading_distribution: self.leading_distribution,
            locale: self.locale.as_deref(),
            background: self.effective_background_color(),
            foreground: self.foreground,
            foreground_paint: self.foreground_paint.as_deref(),
            shadows: (self.has_explicit_shadows || !self.shadows.is_empty())
                .then_some(self.shadows.as_ref()),
            font_features: self.font_features.as_deref(),
            font_variations: self.font_variations.as_deref(),
        }
    }
}

fn enum_name<T: fmt::Debug>(prefix: &str, value: T) -> String {
    let mut value = format!("{value:?}");
    if let Some(first) = value.get_mut(..1) {
        first.make_ascii_lowercase();
    }
    format!("{prefix}.{value}")
}

fn decoration_name(value: TextDecoration) -> String {
    let parts: Vec<_> = [
        (TextDecoration::UNDERLINE, "underline"),
        (TextDecoration::OVERLINE, "overline"),
        (TextDecoration::LINE_THROUGH, "lineThrough"),
    ]
    .into_iter()
    .filter_map(|(kind, name)| value.contains(kind).then_some(name))
    .collect();
    match parts.as_slice() {
        [] => "TextDecoration.none".into(),
        [name] => format!("TextDecoration.{name}"),
        _ => format!("TextDecoration.combine([{}])", parts.join(", ")),
    }
}

fn solid_paint(color: Color) -> String {
    if color == Color::BLACK {
        "Paint()".into()
    } else {
        format!("Paint({})", FlutterStyleColor(color))
    }
}

impl fmt::Display for TextRunStyle<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let properties = [
            (
                "color",
                self.color.map(|value| FlutterStyleColor(value).to_string()),
            ),
            ("decoration", self.decoration.map(decoration_name)),
            (
                "decorationColor",
                self.decoration_color
                    .map(|value| FlutterStyleColor(value).to_string()),
            ),
            (
                "decorationStyle",
                self.decoration_style
                    .map(|value| enum_name("TextDecorationStyle", value)),
            ),
            (
                "decorationThickness",
                self.decoration_thickness.map(|value| format!("{value:?}")),
            ),
            (
                "fontWeight",
                self.font_weight.map(|value| {
                    let weight = value.value();
                    if (100..=900).contains(&weight) && weight.is_multiple_of(100) {
                        format!("FontWeight.w{weight}")
                    } else {
                        format!("FontWeight({weight})")
                    }
                }),
            ),
            (
                "fontStyle",
                self.font_style.map(|value| enum_name("FontStyle", value)),
            ),
            (
                "textBaseline",
                self.text_baseline
                    .map(|value| enum_name("TextBaseline", value)),
            ),
            (
                "fontFamily",
                self.font_family
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned),
            ),
            (
                "fontFamilyFallback",
                self.font_family_fallback
                    .filter(|names| !names.is_empty())
                    .map(|families| {
                        let families: Vec<_> = families.iter().map(FontFamily::name).collect();
                        format!("[{}]", families.join(", "))
                    }),
            ),
            ("fontSize", self.font_size.map(|value| format!("{value:?}"))),
            (
                "letterSpacing",
                self.letter_spacing.map(|value| format!("{value:?}x")),
            ),
            (
                "wordSpacing",
                self.word_spacing.map(|value| format!("{value:?}x")),
            ),
            (
                "height",
                self.height.map(|value| match value {
                    LineHeight::Normal => "kTextHeightNone".into(),
                    LineHeight::Multiplier(value) => format!("{value:?}x"),
                    LineHeight::Absolute(value) => format!("{value:?}px"),
                }),
            ),
            (
                "leadingDistribution",
                self.leading_distribution
                    .map(|value| enum_name("TextLeadingDistribution", value)),
            ),
            ("locale", self.locale.map(str::to_owned)),
            ("background", self.background.map(solid_paint)),
            ("foreground", self.foreground.map(solid_paint)),
            (
                "shadows",
                self.shadows.map(|shadows| {
                    let shadows: Vec<_> = shadows
                        .iter()
                        .map(|shadow| {
                            format!(
                                "TextShadow({}, Offset({:.1}, {:.1}), {:?})",
                                FlutterStyleColor(shadow.color),
                                shadow.offset.x,
                                shadow.offset.y,
                                shadow.blur_radius
                            )
                        })
                        .collect();
                    format!("[{}]", shadows.join(", "))
                }),
            ),
            ("fontFeatures", self.font_features.map(str::to_owned)),
            ("fontVariations", self.font_variations.map(str::to_owned)),
        ];
        f.write_str("TextStyle(")?;
        for (i, (name, value)) in properties.iter().enumerate() {
            if i != 0 {
                f.write_str(", ")?;
            }
            write!(f, "{name}: {}", value.as_deref().unwrap_or("unspecified"))?;
        }
        f.write_str(")")
    }
}
