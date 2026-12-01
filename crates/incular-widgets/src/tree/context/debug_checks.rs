//! Non-subscribing debug assertions over actual mounted context scopes.

use incular_core::{
    DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty, DiagnosticsTreeStyle, ErrorDiagnostic,
    FlutterError,
};

use super::{BuildContext, MediaQueryScope, RuntimeEnvironment, Widget, WidgetKind};
use crate::tree::global_keys::parent_description;

/// Verifies that the current element is a Table or has a mounted Table
/// ancestor. The check ignores lookup-only boundaries and is inert in release.
pub fn debug_check_has_table(context: &BuildContext<'_>) -> Result<bool, FlutterError> {
    let is_table = |widget: &Widget| matches!(widget.kind(), WidgetKind::Table { .. });
    if !cfg!(debug_assertions)
        || context.current_widget().is_some_and(is_table)
        || context.find_ancestor_widget(is_table).is_some()
    {
        return Ok(true);
    }
    Err(missing_scope(
        context,
        "Table",
        "No Table widget found.",
        None,
    ))
}

/// Verifies that the current element supplies a MediaQuery or has an
/// inherited MediaQuery. A host's fallback viewport is not a MediaQuery.
/// The check never subscribes to changes and is inert in release builds.
pub fn debug_check_has_media_query(context: &BuildContext<'_>) -> Result<bool, FlutterError> {
    if !cfg!(debug_assertions)
        || context
            .current_widget()
            .is_some_and(|widget| widget.environment_value::<RuntimeEnvironment>().is_some())
        || context.find::<MediaQueryScope>().is_some()
    {
        return Ok(true);
    }
    Err(missing_scope(
        context,
        "MediaQuery",
        "No MediaQuery widget ancestor found.",
        Some(
            "No MediaQuery ancestor could be found starting from the context that was passed to \
             MediaQuery.of(). This can happen because the context used is not a descendant of a \
             View widget, which introduces a MediaQuery.",
        ),
    ))
}

fn missing_scope(
    context: &BuildContext<'_>,
    ancestor: &str,
    summary: &str,
    hint: Option<&str>,
) -> FlutterError {
    let current = context.current_widget();
    let runtime_name = current.map_or("BuildContext", Widget::ancestry_diagnostic_name);
    let widget = current.map_or_else(|| runtime_name.to_owned(), parent_description);
    let mut chain = vec![widget.clone()];
    context.visit_ancestor_elements(|_, ancestor| {
        if chain.len() == 10 {
            chain.push("⋯".to_owned());
            return false;
        }
        chain.push(parent_description(ancestor));
        true
    });
    if chain.len() <= 10 {
        chain.push(if chain.len() < 10 { "[root]" } else { "⋯" }.to_owned());
    }
    let chain = chain.join(" ← ");
    let offending = format!("The specific widget that could not find a {ancestor} ancestor was");
    let chain_label = "The ownership chain for the affected widget is";
    let mut parts = vec![
        ErrorDiagnostic::new(summary, DiagnosticLevel::Summary),
        ErrorDiagnostic::new(
            format!("{runtime_name} widgets require a {ancestor} widget ancestor."),
            DiagnosticLevel::Info,
        ),
        ErrorDiagnostic::new(format!("{offending}: {widget}"), DiagnosticLevel::Info).with_node(
            DiagnosticsNode::property(
                &DiagnosticsProperty::message_property(offending, widget)
                    .style(DiagnosticsTreeStyle::ErrorProperty),
            )
            .with_runtime_type("DiagnosticsProperty<Element>"),
        ),
        ErrorDiagnostic::new(format!("{chain_label}: \"{chain}\""), DiagnosticLevel::Info)
            .with_node(DiagnosticsNode::property(&DiagnosticsProperty::string(
                chain_label,
                Some(chain),
            ))),
    ];
    if let Some(hint) = hint {
        parts.push(ErrorDiagnostic::new(hint, DiagnosticLevel::Hint));
    }
    FlutterError::try_from_parts(parts).expect("ancestor diagnostics have one leading summary")
}
