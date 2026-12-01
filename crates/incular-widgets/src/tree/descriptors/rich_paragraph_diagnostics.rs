use incular_core::{DiagnosticsNode, DiagnosticsProperty};
use incular_text::{Hyphens, StrutStyle, TextAlign, TextOverflow, TextScalerKind, TextWidthBasis};

use super::RichParagraph;

impl RichParagraph {
    /// Returns the paragraph's declared layout and typography diagnostics.
    /// Defaults are omitted except where Flutter describes a default policy
    /// such as wrapping, unlimited lines, or the literal paragraph text.
    #[must_use]
    pub fn diagnostic_properties(&self) -> Vec<DiagnosticsNode> {
        let mut properties = Vec::with_capacity(12);
        if self.text.text_align != TextAlign::Start {
            properties.push(message("textAlign", lower_initial(self.text.text_align)));
        }
        if let Some(direction) = self.text_direction {
            properties.push(message("textDirection", lower_initial(direction)));
        }
        properties.push(DiagnosticsNode::property(
            &DiagnosticsProperty::flag(
                "softWrap",
                Some(self.text.soft_wrap),
                Some("wrapping at box width"),
                Some("no wrapping except at line break characters"),
            )
            .show_name(true),
        ));
        if self.text.overflow != TextOverflow::Clip {
            properties.push(message("overflow", lower_initial(self.text.overflow)));
        }
        let scaler = self.text.text_scaler;
        let kind = scaler.kind();
        if kind != TextScalerKind::NoScaling {
            properties.push(message(
                "textScaler",
                format!("{} ({}x)", lower_initial(kind), scaler.factor()),
            ));
        }
        properties.push(DiagnosticsNode::property(
            &DiagnosticsProperty::integer(
                "maxLines",
                self.text
                    .max_lines
                    .and_then(|value| i64::try_from(value).ok()),
            )
            .if_null("unlimited"),
        ));
        if self.text.text_width_basis != TextWidthBasis::Parent {
            properties.push(message(
                "textWidthBasis",
                lower_initial(self.text.text_width_basis),
            ));
        }
        properties.push(DiagnosticsNode::property(&DiagnosticsProperty::string(
            "text",
            Some(self.text.plain_text()),
        )));
        if let Some(locale) = &self.locale {
            properties.push(message("locale", locale.to_string().replace('-', "_")));
        }
        if let Some(strut) = &self.strut {
            properties.push(message("strutStyle", describe_strut(strut)));
        }
        if let Some(height) = self.text_height_behavior {
            properties.push(message(
                "textHeightBehavior",
                format!(
                    "TextHeightBehavior(applyHeightToFirstAscent: {}, applyHeightToLastDescent: {}, leadingDistribution: {})",
                    height.apply_height_to_first_ascent,
                    height.apply_height_to_last_descent,
                    lower_initial(height.leading_distribution),
                ),
            ));
        }
        if self.text.hyphens != Hyphens::Manual {
            properties.push(message("hyphens", lower_initial(self.text.hyphens)));
        }
        properties
    }
}

fn message(name: &str, value: impl Into<String>) -> DiagnosticsNode {
    DiagnosticsNode::property(&DiagnosticsProperty::message_property(name, value).show_name(true))
}

fn lower_initial(value: impl std::fmt::Debug) -> String {
    let mut name = format!("{value:?}");
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_lowercase();
    }
    name
}

fn describe_strut(strut: &StrutStyle) -> String {
    let mut parts = Vec::new();
    if let Some(family) = &strut.font_family {
        parts.push(format!("family: {}", family.name()));
    }
    if !strut.font_family_fallback.is_empty() {
        let families: Vec<_> = strut
            .font_family_fallback
            .iter()
            .map(|family| family.name())
            .collect();
        parts.push(format!("familyFallback: {families:?}"));
    }
    if let Some(size) = strut.font_size {
        parts.push(format!("size: {size:?}"));
    }
    if let Some(weight) = strut.font_weight {
        parts.push(format!("weight: {}", weight.value()));
    }
    if let Some(style) = strut.font_style {
        parts.push(format!("style: {}", lower_initial(style)));
    }
    if let Some(height) = strut.height {
        parts.push(format!("height: {height:?}"));
    }
    if let Some(leading) = strut.leading {
        parts.push(format!("leading: {leading:?}"));
    }
    if let Some(distribution) = strut.leading_distribution {
        parts.push(format!(
            "leadingDistribution: {}",
            lower_initial(distribution)
        ));
    }
    if let Some(force) = strut.force_strut_height {
        parts.push(format!("forceStrutHeight: {force}"));
    }
    format!("StrutStyle({})", parts.join(", "))
}
