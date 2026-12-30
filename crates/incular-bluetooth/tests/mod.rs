//! This crate's integration tests, one module per file. `crates/incular-tests` compiles them.

#[path = "bluetooth.rs"]
mod bluetooth;
#[cfg(target_os = "linux")]
#[path = "bluez.rs"]
mod bluez;
