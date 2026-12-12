//! Integration tests of `incular-scroll`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "activity.rs"]
mod activity;
#[path = "attachment.rs"]
mod attachment;
#[path = "deferred_loading.rs"]
mod deferred_loading;
#[path = "flutter350_bouncing_overscroll_at_rest.rs"]
mod flutter350_bouncing_overscroll_at_rest;
#[path = "flutter350_clamping_double_precision.rs"]
mod flutter350_clamping_double_precision;
#[path = "flutter350_scroll_activity_allocations.rs"]
mod flutter350_scroll_activity_allocations;
#[path = "flutter350_scroll_controller_allocations.rs"]
mod flutter350_scroll_controller_allocations;
#[path = "flutter350_scroll_physics_boundaries.rs"]
mod flutter350_scroll_physics_boundaries;
#[path = "flutter350_scroll_physics_composition.rs"]
mod flutter350_scroll_physics_composition;
#[path = "flutter350_scroll_physics_page_precedence.rs"]
mod flutter350_scroll_physics_page_precedence;
#[path = "flutter350_signed_fixed_bounds.rs"]
mod flutter350_signed_fixed_bounds;
#[path = "flutter350_sliver_protocol_values.rs"]
mod flutter350_sliver_protocol_values;
#[path = "flutter350_upstream_clamping_simulation.rs"]
mod flutter350_upstream_clamping_simulation;
#[path = "flutter350_upstream_overscroll_offsets.rs"]
mod flutter350_upstream_overscroll_offsets;
#[path = "flutter350_upstream_scroll_rubber_band.rs"]
mod flutter350_upstream_scroll_rubber_band;
#[path = "flutter_ballistics.rs"]
mod flutter_ballistics;
#[path = "flutter_scroll_metrics.rs"]
mod flutter_scroll_metrics;
#[path = "flutter_upstream_bouncing.rs"]
mod flutter_upstream_bouncing;
#[path = "jump_and_pages.rs"]
mod jump_and_pages;
#[path = "measured_extent_estimate.rs"]
mod measured_extent_estimate;
#[path = "nested_scroll_view.rs"]
mod nested_scroll_view;
#[path = "physics_audit.rs"]
mod physics_audit;
#[path = "scroll.rs"]
mod scroll;
#[path = "sliver.rs"]
mod sliver;
#[path = "sliver_paint_bounds.rs"]
mod sliver_paint_bounds;
