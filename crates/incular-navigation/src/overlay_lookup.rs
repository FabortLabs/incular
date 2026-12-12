use incular_core::{
    DiagnosticLevel, DiagnosticsNode, DiagnosticsTreeStyle, ErrorDiagnostic, FlutterError,
};
use incular_widgets::{BuildContext, LookupBoundary, Widget};

use crate::Overlay;

const MISSING: &str = "No Overlay widget found.";
const HIDDEN: &str = "No Overlay widget found within the closest LookupBoundary.";
const SHADOWED: &str = "There is an ancestor Overlay widget, but it is hidden by a LookupBoundary.";

impl Overlay {
    /// Finds the closest mounted Overlay in this lookup boundary, without
    /// subscribing to it.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        LookupBoundary::lookup(context)
    }

    /// Finds the furthest mounted Overlay in this lookup boundary, without
    /// subscribing to it. A view scope is not crossed.
    #[must_use]
    pub fn maybe_root_of(context: &BuildContext<'_>) -> Option<Self> {
        LookupBoundary::root_provider::<Self>(context).map(|provider| provider.value().clone())
    }

    /// Finds the nearest available Overlay or explains why lookup failed.
    pub fn of(context: &BuildContext<'_>) -> Result<Self, FlutterError> {
        Self::of_with_debug_context(context, false, None)
    }

    /// Selects the nearest or root Overlay and includes the requiring widget
    /// in any diagnostic.
    pub fn of_with_debug_context(
        context: &BuildContext<'_>,
        root_overlay: bool,
        required_for: Option<&Widget>,
    ) -> Result<Self, FlutterError> {
        let found = if root_overlay {
            Self::maybe_root_of(context)
        } else {
            Self::maybe_of(context)
        };
        found.ok_or_else(|| missing_overlay(context, required_for, false))
    }

    /// Checks the debug-only requirement that this context have an Overlay.
    /// Does not subscribe to the Overlay or change it.
    pub fn debug_check_has_overlay(context: &BuildContext<'_>) -> Result<(), FlutterError> {
        if cfg!(debug_assertions) && Self::maybe_of(context).is_none() {
            Err(missing_overlay(context, context.current_widget(), true))
        } else {
            Ok(())
        }
    }
}

fn missing_overlay(
    context: &BuildContext<'_>,
    required_for: Option<&Widget>,
    debug_check: bool,
) -> FlutterError {
    let hidden = LookupBoundary::debug_is_hiding_provider::<Overlay>(context);
    let mut diagnostics = vec![ErrorDiagnostic::new(
        if hidden { HIDDEN } else { MISSING },
        DiagnosticLevel::Summary,
    )];
    if hidden {
        diagnostics.push(ErrorDiagnostic::new(SHADOWED, DiagnosticLevel::Info));
    }
    let name = required_for.map_or("Some", Widget::ancestry_diagnostic_name);
    let location = if debug_check && hidden {
        " within the closest LookupBoundary"
    } else {
        " for correct operation"
    };
    diagnostics.push(ErrorDiagnostic::new(
        format!("{name} widgets require an Overlay widget ancestor{location}."),
        DiagnosticLevel::Info,
    ));

    if debug_check {
        diagnostics.push(ErrorDiagnostic::new(
            "An overlay lets widgets float on top of other widget children.\nTo introduce an Overlay widget, you can either directly include one, or use a widget that contains an Overlay itself, such as a Navigator or WidgetsApp.",
            DiagnosticLevel::Hint,
        ));
        diagnostics.push(widget_property(
            "The specific widget that could not find a Overlay ancestor was",
            name,
            "DiagnosticsProperty<Widget>",
        ));
        let mut ancestors = Vec::new();
        LookupBoundary::visit_ancestor_elements(context, |_, widget| {
            ancestors.push(widget.ancestry_diagnostic_name());
            true
        });
        diagnostics.push(widget_property(
            "The ancestors of this widget were",
            &ancestors.join("\n"),
            "DiagnosticsProperty<Ancestors>",
        ));
    } else {
        diagnostics.push(ErrorDiagnostic::new(
            "The most common way to add an Overlay to an application is to include a WidgetsApp or Navigator widget in the runApp() call.",
            DiagnosticLevel::Hint,
        ));
        if required_for.is_some() {
            diagnostics.push(widget_property(
                "The specific widget that failed to find an overlay was",
                name,
                "DiagnosticsProperty<Widget>",
            ));
        }
        if let Some(widget) = context.current_widget()
            && !required_for.is_some_and(|required| std::ptr::eq(required, widget))
        {
            diagnostics.push(widget_property(
                "The context from which that widget was searching for an overlay was",
                widget.ancestry_diagnostic_name(),
                "DiagnosticsProperty<Element>",
            ));
        }
    }
    FlutterError::try_from_parts(diagnostics).expect("one leading Overlay summary")
}

fn widget_property(label: &str, value: &str, diagnostic_type: &str) -> ErrorDiagnostic {
    ErrorDiagnostic::new(format!("{label}: {value}"), DiagnosticLevel::Info).with_node(
        DiagnosticsNode::new(value, diagnostic_type)
            .named(label)
            .style(DiagnosticsTreeStyle::ErrorProperty),
    )
}

pub(crate) fn insertion_error(
    kind: crate::OverlayInsertError,
    entry: crate::OverlayEntryId,
    target: u64,
    owner: Option<u64>,
) -> FlutterError {
    let mut diagnostics = vec![
        ErrorDiagnostic::new(kind.to_string(), DiagnosticLevel::Summary),
        widget_property(
            "The OverlayEntry was",
            &format!("{entry:?}"),
            "DiagnosticsProperty<OverlayEntry>",
        ),
        widget_property(
            "The Overlay the OverlayEntry was trying to insert to was",
            &format!("OverlayState#{target:x}"),
            "DiagnosticsProperty<OverlayState>",
        ),
    ];
    if kind == crate::OverlayInsertError::AlreadyInDifferentOverlay
        && let Some(owner) = owner
    {
        diagnostics.push(widget_property(
            "The OverlayEntry's current Overlay was",
            &format!("OverlayState#{owner:x}"),
            "DiagnosticsProperty<OverlayState>",
        ));
    }
    FlutterError::try_from_parts(diagnostics).expect("one leading Overlay summary")
}
