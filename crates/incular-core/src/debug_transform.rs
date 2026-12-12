//! Flutter-compatible matrix diagnostics, separate from transform math.

use std::{fmt, ops::Deref};

use crate::{DiagnosticLevel, DiagnosticsProperty, Matrix4, debug_format_double};

fn formatted_rows(transform: &Matrix4) -> [String; 4] {
    let columns = transform.columns();
    std::array::from_fn(|row| {
        let entries: [String; 4] =
            std::array::from_fn(|column| debug_format_double(Some(columns[column * 4 + row])));
        entries.join(",")
    })
}

/// Describes the displayed rows of a column-major transformation matrix.
/// Returns the single line `null` if there is no transform.
#[must_use]
pub fn debug_describe_transform(transform: Option<&Matrix4>) -> Vec<String> {
    let Some(transform) = transform else {
        return vec!["null".into()];
    };
    formatted_rows(transform)
        .into_iter()
        .enumerate()
        .map(|(row, values)| format!("[{row}] {values}"))
        .collect()
}

pub(crate) fn describe_compact(transform: &Matrix4) -> String {
    format!("[{}]", formatted_rows(transform).join("; "))
}

/// A named nullable transform property, rendered as rows in a sparse tree
/// or a compact matrix in a single-line tree.
#[derive(Clone, Debug)]
pub struct TransformProperty(DiagnosticsProperty<Matrix4>);

impl TransformProperty {
    /// Captures the supplied matrix without formatting it.
    #[must_use]
    pub fn new(name: impl Into<String>, value: Option<Matrix4>) -> Self {
        Self(DiagnosticsProperty::transform(name, value))
    }

    /// Sets the default value used when filtering the property.
    #[must_use]
    pub fn default_value(self, value: Option<Matrix4>) -> Self {
        Self(self.0.default_value(value))
    }

    /// Chooses whether the name is included in the formatted diagnostic.
    #[must_use]
    pub fn show_name(self, show: bool) -> Self {
        Self(self.0.show_name(show))
    }

    /// Sets the visibility of a non-default value.
    #[must_use]
    pub fn level(self, level: DiagnosticLevel) -> Self {
        Self(self.0.level(level))
    }
}

impl Deref for TransformProperty {
    type Target = DiagnosticsProperty<Matrix4>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Display for TransformProperty {
    /// Alternate display (`{:#}`) uses the single-line parent format.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}
