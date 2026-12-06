//! Integration tests of `incular-layout`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "flex_allocations.rs"]
mod flex_allocations;
#[path = "flutter350_baseline_offset.rs"]
mod flutter350_baseline_offset;
#[path = "flutter350_dependent_box.rs"]
mod flutter350_dependent_box;
#[path = "flutter350_table_composite_widths.rs"]
mod flutter350_table_composite_widths;
#[path = "intrinsic_step.rs"]
mod intrinsic_step;
#[path = "layout_options_defaults.rs"]
mod layout_options_defaults;
#[path = "public_api.rs"]
mod public_api;
#[path = "stack.rs"]
mod stack;
