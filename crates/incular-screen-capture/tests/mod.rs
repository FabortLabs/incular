//! Integration tests of `incular-screen-capture`, compiled into the workspace
//! test binary (`crates/incular-tests`). Every `*.rs` file in this directory is
//! listed here; `crates/incular-tests/tests/registration.rs` fails when one is
//! missing.

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod macos;
#[path = "screen_capture.rs"]
mod screen_capture;
#[path = "x11.rs"]
mod x11;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod windows;
