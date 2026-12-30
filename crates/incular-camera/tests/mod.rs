//! Integration tests of `incular-camera`, compiled into the workspace test
//! binary (`crates/incular-tests`). Every `*.rs` file in this directory is
//! listed here; `crates/incular-tests/tests/registration.rs` fails when one is
//! missing.

#[path = "camera.rs"]
mod camera;
#[path = "video4linux.rs"]
mod video4linux;
