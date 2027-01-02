//! Integration tests of `incular-web`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "base_path.rs"]
mod base_path;
#[path = "child_order.rs"]
mod child_order;
#[path = "native_html_view.rs"]
mod native_html_view;
#[path = "page_services.rs"]
mod page_services;
#[path = "semantic_values.rs"]
mod semantic_values;
#[path = "wheel_events.rs"]
mod wheel_events;
