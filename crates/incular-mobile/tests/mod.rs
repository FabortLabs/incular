//! Integration tests of `incular-mobile`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "character_rects.rs"]
mod character_rects;
#[path = "delayed_frame_wake.rs"]
mod delayed_frame_wake;
#[path = "device_losses.rs"]
mod device_losses;
#[path = "engine.rs"]
mod engine;
#[path = "environment.rs"]
mod environment;
#[path = "semantics.rs"]
mod semantics;
#[path = "services.rs"]
mod services;
#[path = "system_chrome.rs"]
mod system_chrome;
#[path = "text_mirror.rs"]
mod text_mirror;
#[path = "text_offsets.rs"]
mod text_offsets;
#[path = "touch_input.rs"]
mod touch_input;
