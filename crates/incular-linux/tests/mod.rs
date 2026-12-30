//! Integration tests of `incular-linux`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "application_shell.rs"]
mod application_shell;
#[path = "application_shell_capabilities.rs"]
mod application_shell_capabilities;
#[path = "media_playback.rs"]
mod media_playback;
#[path = "power.rs"]
mod power;
