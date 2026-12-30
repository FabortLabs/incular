use crate::Widget;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum InspectorScope {
    Disabled,
    Enabled,
}

impl InspectorScope {
    #[cfg(feature = "devtools")]
    pub(crate) fn type_name(self) -> &'static str {
        match self {
            Self::Disabled => "DisableWidgetInspectorScope",
            Self::Enabled => "EnableWidgetInspectorScope",
        }
    }
}

/// Hides implementation widgets from visible inspector snapshots and child
/// queries until an [`EnableWidgetInspectorScope`] is reached. Logical
/// ancestry, layout, painting and input remain unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct DisableWidgetInspectorScope(Widget);

impl DisableWidgetInspectorScope {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self(child.into())
    }
}

impl From<DisableWidgetInspectorScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(scope: DisableWidgetInspectorScope) -> Self {
        Widget::environment_scope_with_notification(
            InspectorScope::Disabled,
            scope.0,
            |old, new| old != new,
        )
    }
}

/// Makes the wrapped subtree visible again to the inspector under a
/// [`DisableWidgetInspectorScope`].
#[derive(Clone, Debug, PartialEq)]
pub struct EnableWidgetInspectorScope(Widget);

impl EnableWidgetInspectorScope {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self(child.into())
    }
}

impl From<EnableWidgetInspectorScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(scope: EnableWidgetInspectorScope) -> Self {
        Widget::environment_scope_with_notification(InspectorScope::Enabled, scope.0, |old, new| {
            old != new
        })
    }
}
