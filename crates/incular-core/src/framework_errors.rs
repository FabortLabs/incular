//! Structured framework reports built on the shared diagnostics renderer.

use std::{fmt, rc::Rc};

use crate::{DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty, DiagnosticsTreeStyle};

/// One levelled line or paragraph in a framework error report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorDiagnostic {
    text: String,
    level: DiagnosticLevel,
}

impl ErrorDiagnostic {
    #[must_use]
    pub fn new(text: impl Into<String>, level: DiagnosticLevel) -> Self {
        Self {
            text: text.into(),
            level,
        }
    }

    #[must_use]
    pub const fn level(&self) -> DiagnosticLevel {
        self.level
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        DiagnosticsNode::property(&DiagnosticsProperty::message(&self.text).level(self.level))
    }
}

impl fmt::Display for ErrorDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}

/// Descriptive context or supporting text at the informational level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorDescription(String);

impl ErrorDescription {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ErrorDescription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<ErrorDescription> for ErrorDiagnostic {
    fn from(value: ErrorDescription) -> Self {
        Self::new(value.0, DiagnosticLevel::Info)
    }
}

/// A human-facing framework failure, with one summary followed by details.
#[derive(Clone, Debug)]
pub struct FlutterError {
    diagnostics: Vec<ErrorDiagnostic>,
}

impl FlutterError {
    #[must_use]
    pub fn new(message: impl AsRef<str>) -> Self {
        let diagnostics = message
            .as_ref()
            .split('\n')
            .enumerate()
            .map(|(line, text)| {
                ErrorDiagnostic::new(
                    text,
                    if line == 0 {
                        DiagnosticLevel::Summary
                    } else {
                        DiagnosticLevel::Info
                    },
                )
            })
            .collect();
        Self { diagnostics }
    }

    #[must_use]
    pub fn diagnostics(&self) -> &[ErrorDiagnostic] {
        &self.diagnostics
    }

    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        DiagnosticsNode::new("FlutterError", "FlutterError").with_properties(
            self.diagnostics
                .iter()
                .map(ErrorDiagnostic::to_diagnostics_node)
                .collect(),
        )
    }

    #[must_use]
    pub fn to_string_deep(&self) -> String {
        self.to_diagnostics_node()
            .to_string_deep(DiagnosticLevel::Info)
    }
}

impl fmt::Display for FlutterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            if index != 0 {
                formatter.write_str("\n")?;
            }
            write!(formatter, "{diagnostic}")?;
        }
        Ok(())
    }
}

impl std::error::Error for FlutterError {}

/// Context for a message reported by the framework. The supporting
/// diagnostics are collected only for the full report.
#[derive(Clone)]
pub struct FlutterErrorDetails {
    message: String,
    library: Option<String>,
    context: Option<ErrorDescription>,
    information: Option<Rc<dyn Fn() -> Vec<ErrorDiagnostic>>>,
}

impl FlutterErrorDetails {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            library: None,
            context: None,
            information: None,
        }
    }

    #[must_use]
    pub fn library(mut self, name: impl Into<String>) -> Self {
        self.library = Some(name.into());
        self
    }

    #[must_use]
    pub fn context(mut self, context: ErrorDescription) -> Self {
        self.context = Some(context);
        self
    }

    #[must_use]
    pub fn information_collector(
        mut self,
        collector: impl Fn() -> Vec<ErrorDiagnostic> + 'static,
    ) -> Self {
        self.information = Some(Rc::new(collector));
        self
    }

    #[must_use]
    pub fn to_string_short(&self) -> String {
        self.library.as_ref().map_or_else(
            || "Exception caught".to_owned(),
            |library| format!("Exception caught by {library}"),
        )
    }

    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        let library = self.library.as_deref().unwrap_or("Flutter framework");
        let context = self
            .context
            .as_ref()
            .map_or_else(String::new, |value| format!(" {value}"));
        let mut properties = vec![
            ErrorDiagnostic::new(
                format!("The following message was thrown{context}:"),
                DiagnosticLevel::Info,
            )
            .to_diagnostics_node(),
            ErrorDiagnostic::new(&self.message, DiagnosticLevel::Summary).to_diagnostics_node(),
        ];
        if let Some(collect) = &self.information {
            properties.push(ErrorDiagnostic::new("", DiagnosticLevel::Info).to_diagnostics_node());
            properties.extend(collect().iter().map(ErrorDiagnostic::to_diagnostics_node));
        }
        DiagnosticsNode::new(
            format!("Exception caught by {library}"),
            "FlutterErrorDetails",
        )
        .style(DiagnosticsTreeStyle::Error)
        .with_properties(properties)
    }
}

impl fmt::Display for FlutterErrorDetails {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if cfg!(debug_assertions) {
            formatter.write_str(
                &self
                    .to_diagnostics_node()
                    .to_string_deep(DiagnosticLevel::Info),
            )
        } else {
            formatter.write_str(&self.message)
        }
    }
}
