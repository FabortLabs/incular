//! What goes into a page for a reader, apart from the page.

/// Whether a page may carry `url` as a link. What runs a script or opens
/// another application's data does not become one.
pub(crate) fn is_safe_link(url: &str) -> bool {
    let scheme = url.split_once([':', '/', '?', '#']).map(|(start, _)| start);
    match scheme {
        Some(scheme) if url[scheme.len()..].starts_with(':') => ["http", "https", "mailto", "tel"]
            .iter()
            .any(|safe| scheme.eq_ignore_ascii_case(safe)),
        // An address within the page's own site. Browsers skip control
        // characters and white space in a scheme, so those don't pass.
        _ => !url.is_empty() && !url.contains(|c: char| c.is_control() || c.is_whitespace()),
    }
}

/// The values of a range input for a slider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SliderRange {
    pub(crate) value: f64,
    pub(crate) minimum: f64,
    pub(crate) maximum: f64,
    /// `None` if any value will do.
    pub(crate) step: Option<f64>,
}

impl SliderRange {
    /// A slider that doesn't tell its numbers stands between one step down
    /// and one step up.
    pub(crate) fn new(
        value: Option<f64>,
        minimum: Option<f64>,
        maximum: Option<f64>,
        step: Option<f64>,
    ) -> Self {
        match (value, minimum, maximum) {
            (Some(value), Some(minimum), Some(maximum))
                if value.is_finite()
                    && minimum.is_finite()
                    && maximum.is_finite()
                    && minimum < maximum =>
            {
                Self {
                    value: value.clamp(minimum, maximum),
                    minimum,
                    maximum,
                    step: step.filter(|step| step.is_finite() && *step > 0.),
                }
            }
            _ => Self {
                value: 1.,
                minimum: 0.,
                maximum: 2.,
                step: Some(1.),
            },
        }
    }
}
