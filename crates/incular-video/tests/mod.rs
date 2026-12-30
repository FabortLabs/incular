//! Integration tests of `incular-video`, compiled into the workspace test
//! binary (`crates/incular-tests`). Every `*.rs` file in this directory is
//! listed here; `crates/incular-tests/tests/registration.rs` fails when one is
//! missing.

#[path = "dma_buf.rs"]
mod dma_buf;
#[path = "frames.rs"]
mod frames;
#[path = "view.rs"]
mod view;
