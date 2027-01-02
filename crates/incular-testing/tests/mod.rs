//! Integration tests of `incular-testing`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here, except `pictures.rs`, a test target of its own;
//! `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "compare.rs"]
mod compare;
#[path = "test_app.rs"]
mod test_app;
#[path = "headless_interaction.rs"]
mod headless_interaction;
