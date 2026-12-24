//! Window-local state available to mounted widgets.

use std::sync::Arc;

use incular_core::{BuildContext as DependencyContext, Size};
use incular_platform::{WindowId, WindowKind};

use crate::BuildContext;

/// The state of the native window containing a widget.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowScopeData {
    pub id: WindowId,
    /// What the window is for: Flutter's window controller class.
    pub kind: WindowKind,
    /// The window this one belongs to, if any.
    pub parent: Option<WindowId>,
    pub title: Arc<str>,
    pub content_size: Size,
    pub is_activated: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub is_fullscreen: bool,
    /// Whether the containing native host has finished closing.
    pub is_destroyed: bool,
}

#[derive(Clone, Default, PartialEq)]
struct HostWindowScope(Option<WindowScopeData>);

/// Typed access to the containing native window. Individual accessors
/// subscribe only to the requested aspect.
pub struct WindowScope;

macro_rules! window_aspects {
    ($(($field:ident, $Aspect:ident, $ty:ty, $required:ident, $optional:ident)),+ $(,)?) => {
        $(#[derive(Clone, PartialEq)]
        struct $Aspect($ty);)+

        impl WindowScope {
            $(
                #[must_use]
                pub fn $optional(context: &BuildContext<'_>) -> Option<$ty> {
                    Self::aspect::<$Aspect>(context).map(|value| value.0)
                }

                /// Panics when the context is not attached to a native window.
                #[must_use]
                pub fn $required(context: &BuildContext<'_>) -> $ty {
                    Self::$optional(context).expect("WindowScope has no containing native window")
                }
            )+
        }

        pub(crate) fn publish(root: &DependencyContext, state: Option<WindowScopeData>) {
            if let Some(data) = state.as_ref() {
                $(root.set($Aspect(data.$field.clone()));)+
            }
            root.set(HostWindowScope(state));
        }
    };
}

window_aspects!(
    (kind, KindAspect, WindowKind, kind_of, maybe_kind_of),
    (title, TitleAspect, Arc<str>, title_of, maybe_title_of),
    (
        content_size,
        ContentSizeAspect,
        Size,
        content_size_of,
        maybe_content_size_of
    ),
    (
        is_activated,
        ActivatedAspect,
        bool,
        is_activated_of,
        maybe_is_activated_of
    ),
    (
        is_minimized,
        MinimizedAspect,
        bool,
        is_minimized_of,
        maybe_is_minimized_of
    ),
    (
        is_maximized,
        MaximizedAspect,
        bool,
        is_maximized_of,
        maybe_is_maximized_of
    ),
    (
        is_fullscreen,
        FullscreenAspect,
        bool,
        is_fullscreen_of,
        maybe_is_fullscreen_of
    ),
    (
        is_destroyed,
        DestroyedAspect,
        bool,
        is_destroyed_of,
        maybe_is_destroyed_of
    ),
);

impl WindowScope {
    /// The containing window, which never changes while the widget is mounted.
    pub(crate) fn id_of(context: &BuildContext<'_>) -> Option<WindowId> {
        Some(context.find::<HostWindowScope>()?.0?.id)
    }

    /// Returns the current window snapshot and subscribes to all changes.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<WindowScopeData> {
        context.depend_on::<HostWindowScope>()?.0
    }

    /// Panics if there is no containing native window.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> WindowScopeData {
        Self::maybe_of(context).expect("WindowScope has no containing native window")
    }

    fn aspect<T: std::any::Any + Clone>(context: &BuildContext<'_>) -> Option<T> {
        let hosted = context
            .inherited_provider::<HostWindowScope>()
            .is_some_and(|provider| provider.value().0.is_some());
        if hosted {
            context.depend_on::<T>()
        } else {
            // A detached tree can later be adopted by an Application.
            let _ = context.depend_on::<HostWindowScope>();
            None
        }
    }
}
