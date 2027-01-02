//! Integration tests of `incular-host`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "compositor.rs"]
mod compositor;
#[path = "gpu_recovery.rs"]
mod gpu_recovery;
#[path = "hidden_trim.rs"]
mod hidden_trim;
#[path = "platform_views.rs"]
mod platform_views;
#[path = "presentation_retry.rs"]
mod presentation_retry;

#[path = "frame_rate.rs"]
mod frame_rate;
