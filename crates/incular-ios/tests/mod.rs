//! Integration tests of `incular-ios`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "accessibility.rs"]
mod accessibility;
#[path = "hardware_keys.rs"]
mod hardware_keys;
#[path = "keyboard_inset.rs"]
mod keyboard_inset;
#[path = "pointer_shape.rs"]
mod pointer_shape;
#[path = "spelling.rs"]
mod spelling;
