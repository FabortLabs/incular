use super::fonts::{FontFamily, FontVariation};
use super::text_style::TextStyle;
use incular_core::{
    DiagnosticLevel, DiagnosticValue, DiagnosticsNode, DiagnosticsProperty,
    DiagnosticsSerializationDelegate, DiagnosticsSerializationOptions, DiagnosticsTreeStyle,
};
use serde_json::{Map, Value, json};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

/// Immutable icon font metadata.
///
/// Icon glyphs use the normal text shaping pipeline: this value only carries
/// the code point and font selection metadata, then [`Self::text_style`]
/// produces the same [`TextStyle`] used by ordinary text. There is no second
/// icon renderer or path model to keep synchronized with text.
#[derive(Clone, Debug, PartialEq)]
pub struct IconData {
    code_point: u32,
    font_family: Option<FontFamily>,
    font_package: Option<String>,
    font_family_fallback: Arc<[FontFamily]>,
    match_text_direction: bool,
    font_variations: Arc<[FontVariation]>,
}

impl IconData {
    #[must_use]
    pub fn new(code_point: u32) -> Self {
        Self {
            code_point,
            font_family: None,
            font_package: None,
            font_family_fallback: Arc::from([]),
            match_text_direction: false,
            font_variations: Arc::from([]),
        }
    }

    #[must_use]
    pub const fn code_point(&self) -> u32 {
        self.code_point
    }

    #[must_use]
    pub fn glyph(&self) -> Option<char> {
        char::from_u32(self.code_point)
    }

    #[must_use]
    pub fn glyph_text(&self) -> Option<String> {
        self.glyph().map(|glyph| glyph.to_string())
    }

    #[must_use]
    pub fn font_family_value(&self) -> Option<&FontFamily> {
        self.font_family.as_ref()
    }

    #[must_use]
    pub fn font_family_fallback_value(&self) -> &[FontFamily] {
        &self.font_family_fallback
    }

    #[must_use]
    pub fn font_package_value(&self) -> Option<&str> {
        self.font_package.as_deref()
    }

    #[must_use]
    pub const fn match_text_direction_value(&self) -> bool {
        self.match_text_direction
    }

    #[must_use]
    pub fn font_variations(&self) -> &[FontVariation] {
        &self.font_variations
    }

    #[must_use]
    pub fn family(mut self, family: FontFamily) -> Self {
        self.font_family = Some(family);
        self
    }

    #[must_use]
    pub fn font_family(mut self, family: impl Into<String>) -> Self {
        self.font_family = Some(FontFamily::named(family));
        self
    }

    #[must_use]
    pub fn font_package(mut self, package: impl Into<String>) -> Self {
        self.font_package = Some(package.into());
        self
    }

    /// Names considered in order when the primary font cannot shape the glyph.
    #[must_use]
    pub fn font_family_fallback<I, S>(mut self, families: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.font_family_fallback = families.into_iter().map(FontFamily::named).collect();
        self
    }

    #[must_use]
    pub fn match_text_direction(mut self, match_text_direction: bool) -> Self {
        self.match_text_direction = match_text_direction;
        self
    }

    #[must_use]
    pub fn variations<I>(mut self, variations: I) -> Self
    where
        I: IntoIterator<Item = FontVariation>,
    {
        self.font_variations = variations.into_iter().collect::<Vec<_>>().into();
        self
    }

    /// Builds the ordinary text style used to shape this glyph.
    #[must_use]
    pub fn text_style(&self, size: f32) -> TextStyle {
        let mut style = TextStyle::default().font_size(size);
        if let Some(family) = &self.font_family {
            style = style.family(family.clone());
        }
        if !self.font_family_fallback.is_empty() {
            style = style.fallback_families(self.font_family_fallback.iter().map(FontFamily::name));
        }
        if let Some(package) = &self.font_package {
            style = style.font_package(package);
        }
        if !self.font_variations.is_empty() {
            style = style.font_variation_settings(&self.font_variations);
        }
        style
    }
}

impl fmt::Display for IconData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IconData(U+{:05X})", self.code_point)
    }
}

impl Hash for IconData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.code_point.hash(state);
        self.font_family.hash(state);
        self.font_package.hash(state);
        self.font_family_fallback.hash(state);
        self.match_text_direction.hash(state);
        self.font_variations.len().hash(state);
        for variation in &self.font_variations[..] {
            variation.axis.hash(state);
            // Floating point equality does not distinguish signed zeros.
            let value = if variation.value == 0. {
                0.
            } else {
                variation.value
            };
            value.to_bits().hash(state);
        }
    }
}

impl DiagnosticValue for IconData {
    const TYPE_NAME: &'static str = "IconData";

    fn to_diagnostic_json(&self) -> Value {
        Value::Null
    }

    fn has_json_value(&self) -> bool {
        false
    }

    fn diagnostic_text(&self) -> String {
        self.to_string()
    }
}

/// A named icon diagnostics property with a structured inspector code point.
#[derive(Clone, Debug)]
pub struct IconDataProperty(DiagnosticsProperty<IconData>);

impl IconDataProperty {
    #[must_use]
    pub fn new(name: impl Into<String>, value: Option<IconData>) -> Self {
        Self(DiagnosticsProperty::new(name, value))
    }

    #[must_use]
    pub fn if_null(self, description: impl Into<String>) -> Self {
        Self(self.0.if_null(description))
    }

    #[must_use]
    pub fn show_name(self, show: bool) -> Self {
        Self(self.0.show_name(show))
    }

    #[must_use]
    pub fn style(self, style: DiagnosticsTreeStyle) -> Self {
        Self(self.0.style(style))
    }

    #[must_use]
    pub fn level(self, level: DiagnosticLevel) -> Self {
        Self(self.0.level(level))
    }

    #[must_use]
    pub fn diagnostics_node(&self) -> DiagnosticsNode {
        let node = DiagnosticsNode::property(&self.0).with_runtime_type("IconDataProperty");
        if let Some(value) = self.value() {
            node.with_detail(
                "valueProperties",
                json!({ "codePoint": value.code_point() }),
            )
        } else {
            node
        }
    }

    #[must_use]
    pub fn to_json_map(
        &self,
        delegate: &impl DiagnosticsSerializationDelegate,
    ) -> Map<String, Value> {
        self.diagnostics_node()
            .to_json(DiagnosticsSerializationOptions::default(), delegate)
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        Value::Object(self.to_json_map(&()))
    }
}

impl Deref for IconDataProperty {
    type Target = DiagnosticsProperty<IconData>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Display for IconDataProperty {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}
