//! Integration tests of `incular-mobile`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "engine.rs"]
mod engine;
#[path = "environment.rs"]
mod environment;
#[path = "text_offsets.rs"]
mod text_offsets;
#[path = "touch_input.rs"]
mod touch_input;
