//! Integration tests of `incular-macos`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "application_shell.rs"]
mod application_shell;
#[path = "application_shell_capabilities.rs"]
mod application_shell_capabilities;

#[path = "text_input_state.rs"]
mod text_input_state;
