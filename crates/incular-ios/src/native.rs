//! UIKit's own objects, for crates that call Apple's API. An app reaches it as
//! `incular::ios::native`.
//!
//! [`on_ui_thread`](incular_platform::device::on_ui_thread) leads to the main
//! thread from any other.

use objc2::{MainThreadMarker, rc::Retained};
use objc2_ui_kit::UIViewController;

/// The view controller to present another from: the application's, or the one
/// that is presented over it. `None` before the application has a scene.
#[must_use]
pub fn view_controller(_main_thread: MainThreadMarker) -> Option<Retained<UIViewController>> {
    crate::shell::front_controller()
}
