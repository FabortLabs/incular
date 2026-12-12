//! Integration tests of `incular-navigation`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "back_button.rs"]
mod back_button;
#[path = "flutter350_overlay_entry_ownership.rs"]
mod flutter350_overlay_entry_ownership;
#[path = "flutter350_page_route_observer.rs"]
mod flutter350_page_route_observer;
#[path = "flutter350_route_settings.rs"]
mod flutter350_route_settings;
#[path = "flutter350_route_settings_diagnostics.rs"]
mod flutter350_route_settings_diagnostics;
#[path = "flutter_navigator_observer_upstream_parity.rs"]
mod flutter_navigator_observer_upstream_parity;
#[path = "navigation.rs"]
mod navigation;
#[path = "route_result.rs"]
mod route_result;
#[path = "transition_delegate.rs"]
mod transition_delegate;
