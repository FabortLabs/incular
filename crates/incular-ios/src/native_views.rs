//! Native views inside an Incular layout.
//!
//! A `UiKitView` widget names a view type. [`register_view_factory`] says
//! how to make one; without a factory the type may also be the name of a
//! UIKit class, such as `"UIDatePicker"`, that needs nothing but a frame.
//!
//! The views show above everything Incular draws. A touch on one goes to
//! Incular's gesture recognizers first, and [`GesturePolicy`] says how the
//! view is kept from a gesture that Incular won.

pub use incular_host::NativeViewRequest;

/// How a native view is kept from a gesture that Incular won.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GesturePolicy {
    /// The view's recognizers are blocked at once.
    #[default]
    Eager,
    /// The view's recognizers are blocked when the fingers leave the screen.
    /// Choose it when a view does not react to a touch after Incular took
    /// one.
    WaitUntilTouchesEnded,
    /// They are not blocked: a view gets each touch that begins on it,
    /// unless an Incular widget covers it there.
    Share,
}

/// Makes the views of `UiKitView` widgets with `view_type` with `factory`
/// from now on. Call it on the main thread, before `incular::run` for
/// example.
#[cfg(target_os = "ios")]
pub fn register_view_factory(
    view_type: impl Into<String>,
    policy: GesturePolicy,
    factory: impl Fn(NativeViewRequest<'_>) -> objc2::rc::Retained<objc2_ui_kit::UIView> + 'static,
) {
    crate::shell::register_view_factory(view_type.into(), policy, factory);
}
