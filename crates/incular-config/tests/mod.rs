//! Integration tests of `incular-config`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "constraints.rs"]
mod constraints;
#[path = "flutter350_alignment_contracts.rs"]
mod flutter350_alignment_contracts;
#[path = "flutter350_alignment_geometry.rs"]
mod flutter350_alignment_geometry;
#[path = "flutter350_basic_locale_resolution.rs"]
mod flutter350_basic_locale_resolution;
#[path = "flutter350_box_constraint_operations.rs"]
mod flutter350_box_constraint_operations;
#[path = "flutter350_constraints_diagnostics.rs"]
mod flutter350_constraints_diagnostics;
#[path = "flutter350_constraints_infinite_lerp.rs"]
mod flutter350_constraints_infinite_lerp;
#[path = "flutter350_constraints_normalization.rs"]
mod flutter350_constraints_normalization;
#[path = "flutter350_edge_insets_contracts.rs"]
mod flutter350_edge_insets_contracts;
#[path = "flutter350_edge_insets_geometry.rs"]
mod flutter350_edge_insets_geometry;
#[path = "flutter350_edge_insets_parity.rs"]
mod flutter350_edge_insets_parity;
#[path = "flutter350_fractional_offset.rs"]
mod flutter350_fractional_offset;
#[path = "flutter350_geometry_lerp_identity.rs"]
mod flutter350_geometry_lerp_identity;
#[path = "flutter350_view_configuration.rs"]
mod flutter350_view_configuration;
#[path = "formats.rs"]
mod formats;
#[path = "lerp_extrapolation.rs"]
mod lerp_extrapolation;
#[path = "public_api.rs"]
mod public_api;
#[path = "target_platform.rs"]
mod target_platform;
