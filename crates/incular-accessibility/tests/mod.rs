//! Integration tests of `incular-accessibility`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "accessibility.rs"]
mod accessibility;
#[path = "announcements.rs"]
mod announcements;
#[path = "custom_action_projection.rs"]
mod custom_action_projection;
#[path = "forest.rs"]
mod forest;
#[path = "incremental_projection.rs"]
mod incremental_projection;
#[path = "moved_nodes.rs"]
mod moved_nodes;
#[path = "semantics_flags.rs"]
mod semantics_flags;
