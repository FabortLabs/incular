//! Diagnostics and cycle prevention for widgets that supply a build callback.

use incular_core::{
    DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty, DiagnosticsTreeStyle, ErrorDiagnostic,
    FlutterError,
};

use super::{TreeError, Widget, WidgetKind};

/// Checks a builder's result for the two Flutter debug assertions: a missing
/// widget or the exact widget that is building. Equal but separately
/// constructed descriptors are allowed. This helper is a no-op in release;
/// the mounted builder rejects an actual self-return in all builds.
pub fn debug_widget_builder_value(
    owner: &Widget,
    built: Option<&Widget>,
) -> Result<(), FlutterError> {
    if cfg!(debug_assertions) {
        match built {
            None => return Err(builder_error(owner, true)),
            Some(built) if owner.ptr_eq(built) => return Err(builder_error(owner, false)),
            Some(_) => {}
        }
    }
    Ok(())
}

pub(super) fn validate_layout_builder_child(
    owner: &Widget,
    child: &Widget,
) -> Result<(), TreeError> {
    if owner.ptr_eq(child) {
        return Err(TreeError::LayoutDiagnostics(builder_error(owner, false)));
    }
    // A static child was supplied before its own shell existed and cannot hold
    // that same shell. For arbitrary callbacks, also inspect the declarative
    // edges so wrapping context.widget does not mount a recursive subtree.
    if matches!(
        owner.kind(),
        WidgetKind::LayoutBuilder {
            static_child: Some(_),
            ..
        }
    ) {
        return Ok(());
    }
    let mut pending = Vec::new();
    let mut children = child.children_refs().into_iter();
    loop {
        if let Some(child) = children.next() {
            if owner.ptr_eq(child) {
                return Err(TreeError::LayoutDiagnostics(builder_error(owner, false)));
            }
            let descendants = child.children_refs().into_iter();
            if descendants.len() != 0 {
                if children.len() != 0 {
                    pending.push(children);
                }
                children = descendants;
            }
        } else if let Some(siblings) = pending.pop() {
            children = siblings;
        } else {
            return Ok(());
        }
    }
}

fn builder_error(owner: &Widget, missing: bool) -> FlutterError {
    let summary = if missing {
        "A build function returned null."
    } else {
        "A build function returned context.widget."
    };
    let name = super::global_keys::parent_description(owner);
    let mut parts = vec![
        ErrorDiagnostic::new(summary, DiagnosticLevel::Summary),
        ErrorDiagnostic::new(
            format!("The offending widget is: {name}"),
            DiagnosticLevel::Info,
        )
        .with_node(
            DiagnosticsNode::property(
                &DiagnosticsProperty::message_property("The offending widget is", name)
                    .show_name(true)
                    .style(DiagnosticsTreeStyle::ErrorProperty),
            )
            .with_runtime_type("DiagnosticsProperty<Widget>"),
        ),
    ];
    if missing {
        parts.extend([
            ErrorDiagnostic::new("Build functions must never return null.", DiagnosticLevel::Info),
            ErrorDiagnostic::new(
                "To return an empty space that causes the building widget to fill available room, \
                 return \"Container()\". To return an empty space that takes as little room as possible, \
                 return \"Container(width: 0.0, height: 0.0)\".",
                DiagnosticLevel::Hint,
            ),
        ]);
    } else {
        parts.push(ErrorDiagnostic::new(
            "Build functions must never return their BuildContext parameter's widget or a child that \
             contains \"context.widget\". Doing so introduces a loop in the widget tree that can cause \
             the app to crash.",
            DiagnosticLevel::Info,
        ));
    }
    FlutterError::try_from_parts(parts).expect("builder diagnostics have one leading summary")
}
