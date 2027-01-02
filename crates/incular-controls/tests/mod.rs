//! Integration tests of `incular-controls`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "button_content_alignment.rs"]
mod button_content_alignment;
#[path = "chart.rs"]
mod chart;
#[path = "checkbox_contract.rs"]
mod checkbox_contract;
#[path = "context_menu_pointer.rs"]
mod context_menu_pointer;
#[path = "controls_test.rs"]
mod controls_test;
#[path = "data_grid.rs"]
mod data_grid;
#[path = "dock_area.rs"]
mod dock_area;
#[path = "dock_layout.rs"]
mod dock_layout;
#[path = "document_editor.rs"]
mod document_editor;
#[path = "menu_items.rs"]
mod menu_items;
#[path = "migrated_tests.rs"]
mod migrated_tests;
#[path = "modals.rs"]
mod modals;
#[path = "resize_rebuilds.rs"]
mod resize_rebuilds;
#[path = "right_to_left.rs"]
mod right_to_left;
#[path = "slider_thumb.rs"]
mod slider_thumb;
#[path = "theme_defaults.rs"]
mod theme_defaults;
#[path = "tree_view.rs"]
mod tree_view;
#[path = "w7_compound_controls.rs"]
mod w7_compound_controls;
#[path = "w7_form_text.rs"]
mod w7_form_text;
#[path = "w7_progress_contract.rs"]
mod w7_progress_contract;
#[path = "w7_theme_resolution.rs"]
mod w7_theme_resolution;
