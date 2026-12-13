//! Shared support for the workspace test binary.
//!
//! The tests themselves live beside the crates they test, in
//! `crates/<crate>/tests/`; `tests/main.rs` mounts each of those directories
//! as a module so the workspace links one test binary. This library holds
//! what used to be duplicated per test binary, such as the counting
//! allocator.

pub mod alloc;
