//! Integration tests of `incular-material`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "app_bar_system_overlay_style.rs"]
mod app_bar_system_overlay_style;
#[path = "app_bar_toolbar.rs"]
mod app_bar_toolbar;
#[path = "badge_defaults.rs"]
mod badge_defaults;
#[path = "button_defaults.rs"]
mod button_defaults;
#[path = "card_defaults.rs"]
mod card_defaults;
#[path = "card_policies.rs"]
mod card_policies;
#[path = "carousel.rs"]
mod carousel;
#[path = "catalog_components.rs"]
mod catalog_components;
#[path = "catalog_motion.rs"]
mod catalog_motion;
#[path = "checkbox_error.rs"]
mod checkbox_error;
#[path = "chip_defaults.rs"]
mod chip_defaults;
#[path = "dialog_defaults.rs"]
mod dialog_defaults;
#[path = "divider_defaults.rs"]
mod divider_defaults;
#[path = "drawer_defaults.rs"]
mod drawer_defaults;
#[path = "fab_defaults.rs"]
mod fab_defaults;
#[path = "ink.rs"]
mod ink;
#[path = "length_formatting.rs"]
mod length_formatting;
#[path = "list_tile_defaults.rs"]
mod list_tile_defaults;
#[path = "list_tile_focus.rs"]
mod list_tile_focus;
#[path = "material_surface_tint.rs"]
mod material_surface_tint;
#[path = "menu_accelerators.rs"]
mod menu_accelerators;
#[path = "migrated_tests.rs"]
mod migrated_tests;
#[path = "navigation_drawer.rs"]
mod navigation_drawer;
#[path = "overscroll_selection.rs"]
mod overscroll_selection;
#[path = "page_transitions.rs"]
mod page_transitions;
#[path = "presentation_defaults.rs"]
mod presentation_defaults;
#[path = "progress_defaults.rs"]
mod progress_defaults;
#[path = "reactive_state.rs"]
mod reactive_state;
#[path = "scaffold_extensions.rs"]
mod scaffold_extensions;
#[path = "scaffold_insets.rs"]
mod scaffold_insets;
#[path = "scaffold_safe_area.rs"]
mod scaffold_safe_area;
#[path = "selection_metrics.rs"]
mod selection_metrics;
#[path = "shown_popups.rs"]
mod shown_popups;
#[path = "sliver_app_bar.rs"]
mod sliver_app_bar;
#[path = "sliver_app_bar_collapse.rs"]
mod sliver_app_bar_collapse;
#[path = "sliver_app_bar_snap.rs"]
mod sliver_app_bar_snap;
#[path = "system_environment.rs"]
mod system_environment;
#[path = "text_field_focus.rs"]
mod text_field_focus;
#[path = "text_magnifier.rs"]
mod text_magnifier;
#[path = "text_selection_handles.rs"]
mod text_selection_handles;
#[path = "text_selection_toolbar.rs"]
mod text_selection_toolbar;
#[path = "theme_data_safety.rs"]
mod theme_data_safety;
#[path = "tooltip_defaults.rs"]
mod tooltip_defaults;
#[path = "unstyled_look.rs"]
mod unstyled_look;
#[path = "w7_animated_theme.rs"]
mod w7_animated_theme;
#[path = "w7_menu_anchor.rs"]
mod w7_menu_anchor;
#[path = "w7_progress.rs"]
mod w7_progress;
#[path = "w7_radio_group.rs"]
mod w7_radio_group;
#[path = "w7_slider_behavior.rs"]
mod w7_slider_behavior;
#[path = "w7_tabs.rs"]
mod w7_tabs;
#[path = "w7_theme_resolution.rs"]
mod w7_theme_resolution;
