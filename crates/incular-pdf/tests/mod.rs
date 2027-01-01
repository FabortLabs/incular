//! Integration tests of `incular-pdf`, compiled into the workspace test
//! binary (`crates/incular-tests`). Every `*.rs` file in this directory is
//! listed here; `crates/incular-tests/tests/registration.rs` fails when one is
//! missing.

#[path = "document.rs"]
mod document;
#[path = "painting.rs"]
mod painting;
#[path = "support.rs"]
mod support;
