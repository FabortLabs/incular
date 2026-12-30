//! Integration tests of `incular-android`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "accessibility.rs"]
mod accessibility;
#[path = "activity_reports.rs"]
mod activity_reports;
#[path = "activity_requests.rs"]
mod activity_requests;
#[path = "back_bridge.rs"]
mod back_bridge;
#[path = "permissions.rs"]
mod permissions;
