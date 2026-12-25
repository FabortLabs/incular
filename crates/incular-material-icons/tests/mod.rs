//! Integration tests of `incular-material-icons`, compiled into the workspace
//! test binary (`crates/incular-tests`). Every `*.rs` file in this directory
//! is listed here; `crates/incular-tests/tests/registration.rs` fails when one
//! is missing.

#[path = "icons.rs"]
mod icons;
