//! Integration tests of `incular-android`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "activity_reports.rs"]
mod activity_reports;
#[path = "back_bridge.rs"]
mod back_bridge;
