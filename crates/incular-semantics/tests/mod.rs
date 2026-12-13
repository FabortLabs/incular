//! Integration tests of `incular-semantics`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "flutter350_attributed_string.rs"]
mod flutter350_attributed_string;
#[path = "flutter350_child_configurations.rs"]
mod flutter350_child_configurations;
#[path = "flutter350_contrast_sampling.rs"]
mod flutter350_contrast_sampling;
#[path = "flutter350_custom_semantics_action.rs"]
mod flutter350_custom_semantics_action;
#[path = "flutter350_detached_semantics.rs"]
mod flutter350_detached_semantics;
#[path = "flutter350_semantic_label_builder.rs"]
mod flutter350_semantic_label_builder;
#[path = "flutter350_semantics_configuration.rs"]
mod flutter350_semantics_configuration;
#[path = "semantics.rs"]
mod semantics;
