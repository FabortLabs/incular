//! Integration tests of `incular-desktop`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "advanced_input_capabilities.rs"]
mod advanced_input_capabilities;
#[path = "advanced_input_conversion.rs"]
mod advanced_input_conversion;
#[path = "application_activation.rs"]
mod application_activation;
#[path = "auxiliary_positioning.rs"]
mod auxiliary_positioning;
#[path = "backdrop_filter_execution.rs"]
mod backdrop_filter_execution;
#[path = "backdrop_result_reuse.rs"]
mod backdrop_result_reuse;
#[path = "clipboard_failure.rs"]
mod clipboard_failure;
#[path = "clipboard_plan.rs"]
mod clipboard_plan;
#[path = "content_protection.rs"]
mod content_protection;
#[path = "devtools_inspect.rs"]
mod devtools_inspect;
#[path = "devtools_launch.rs"]
mod devtools_launch;
#[path = "devtools_memory_report.rs"]
mod devtools_memory_report;
#[path = "display_registry.rs"]
mod display_registry;
#[path = "external_file_drag.rs"]
mod external_file_drag;
#[path = "file_dialog_capabilities.rs"]
mod file_dialog_capabilities;
#[path = "flutter350_animated_container_fill_pixels.rs"]
mod flutter350_animated_container_fill_pixels;
#[path = "flutter350_backdrop_editor_raster.rs"]
mod flutter350_backdrop_editor_raster;
#[path = "flutter350_boundary_reparent_pixels.rs"]
mod flutter350_boundary_reparent_pixels;
#[path = "flutter350_canvas_hard_oval.rs"]
mod flutter350_canvas_hard_oval;
#[path = "flutter350_canvas_hard_rounded_rect.rs"]
mod flutter350_canvas_hard_rounded_rect;
#[path = "flutter350_canvas_vector_antialias.rs"]
mod flutter350_canvas_vector_antialias;
#[path = "flutter350_clip_rrect_raster_modes.rs"]
mod flutter350_clip_rrect_raster_modes;
#[path = "flutter350_clip_rrect_saved_layer.rs"]
mod flutter350_clip_rrect_saved_layer;
#[path = "flutter350_color_filter_alpha_order_raster.rs"]
mod flutter350_color_filter_alpha_order_raster;
#[path = "flutter350_constant_hue_gradient_alpha.rs"]
mod flutter350_constant_hue_gradient_alpha;
#[path = "flutter350_convex_vertex_rows.rs"]
mod flutter350_convex_vertex_rows;
#[path = "flutter350_decorated_header_pixels.rs"]
mod flutter350_decorated_header_pixels;
#[path = "flutter350_diagonal_polygon_edge.rs"]
mod flutter350_diagonal_polygon_edge;
#[path = "flutter350_elliptical_border_radius_raster.rs"]
mod flutter350_elliptical_border_radius_raster;
#[path = "flutter350_fade_in_image_pixels.rs"]
mod flutter350_fade_in_image_pixels;
#[path = "flutter350_flutter_logo_pixels.rs"]
mod flutter350_flutter_logo_pixels;
#[path = "flutter350_follower_relink_raster.rs"]
mod flutter350_follower_relink_raster;
#[path = "flutter350_glyph_icon_clear_pixels.rs"]
mod flutter350_glyph_icon_clear_pixels;
#[path = "flutter350_gradient_stop_sampling.rs"]
mod flutter350_gradient_stop_sampling;
#[path = "flutter350_horizontal_polygon_edge.rs"]
mod flutter350_horizontal_polygon_edge;
#[path = "flutter350_image_filter_matrix_sampling.rs"]
mod flutter350_image_filter_matrix_sampling;
#[path = "flutter350_indexed_stack_raster.rs"]
mod flutter350_indexed_stack_raster;
#[path = "flutter350_invisible_border_raster.rs"]
mod flutter350_invisible_border_raster;
#[path = "flutter350_logo_beam_coverage.rs"]
mod flutter350_logo_beam_coverage;
#[path = "flutter350_logo_shade_triangle.rs"]
mod flutter350_logo_shade_triangle;
#[path = "flutter350_missing_provider_debug_pixels.rs"]
mod flutter350_missing_provider_debug_pixels;
#[path = "flutter350_opacity_raster.rs"]
mod flutter350_opacity_raster;
#[path = "flutter350_overlay_retarget_pixels.rs"]
mod flutter350_overlay_retarget_pixels;
#[path = "flutter350_overscroll_stretch_raster.rs"]
mod flutter350_overscroll_stretch_raster;
#[path = "flutter350_page_fractional_width_raster.rs"]
mod flutter350_page_fractional_width_raster;
#[path = "flutter350_perspective_transform.rs"]
mod flutter350_perspective_transform;
#[path = "flutter350_physical_shape_clipper_raster.rs"]
mod flutter350_physical_shape_clipper_raster;
#[path = "flutter350_provider_image_opacity_pixels.rs"]
mod flutter350_provider_image_opacity_pixels;
#[path = "flutter350_provider_image_rotated_edges.rs"]
mod flutter350_provider_image_rotated_edges;
#[path = "flutter350_raster_parity.rs"]
mod flutter350_raster_parity;
#[path = "flutter350_raw_image_nine_slice.rs"]
mod flutter350_raw_image_nine_slice;
#[path = "flutter350_rotated_logo_overlap.rs"]
mod flutter350_rotated_logo_overlap;
#[path = "flutter350_single_child_scroll_clip_raster.rs"]
mod flutter350_single_child_scroll_clip_raster;
#[path = "flutter350_stack_overflow_raster.rs"]
mod flutter350_stack_overflow_raster;
#[path = "flutter350_state_border_raster.rs"]
mod flutter350_state_border_raster;
#[path = "flutter350_transform_filter_grid.rs"]
mod flutter350_transform_filter_grid;
#[path = "flutter350_tree_sliver_pixels.rs"]
mod flutter350_tree_sliver_pixels;
#[path = "flutter350_two_dimensional_glow_pixels.rs"]
mod flutter350_two_dimensional_glow_pixels;
#[path = "glyph_run_culling.rs"]
mod glyph_run_culling;
#[path = "glyph_scissor.rs"]
mod glyph_scissor;
#[path = "hot_reload.rs"]
mod hot_reload;
#[path = "image_tint_execution.rs"]
mod image_tint_execution;
#[path = "in_place_resize.rs"]
mod in_place_resize;
#[path = "input_replay.rs"]
mod input_replay;
#[path = "offscreen_cache_budget.rs"]
mod offscreen_cache_budget;
#[path = "path_clip_fidelity_execution.rs"]
mod path_clip_fidelity_execution;
#[path = "platform_menus.rs"]
mod platform_menus;
#[path = "pointer_contract.rs"]
mod pointer_contract;
#[path = "pointer_input_native.rs"]
mod pointer_input_native;
#[path = "service_accessibility.rs"]
mod service_accessibility;
#[path = "slot_trimming.rs"]
mod slot_trimming;
#[path = "system_alert.rs"]
mod system_alert;
#[path = "translucent_color_blending.rs"]
mod translucent_color_blending;
#[path = "two_window_resource_churn.rs"]
mod two_window_resource_churn;
#[path = "unchanged_frames.rs"]
mod unchanged_frames;
#[path = "unsupported_effect_execution.rs"]
mod unsupported_effect_execution;
#[path = "wgpu_idle_probe.rs"]
mod wgpu_idle_probe;
#[path = "window_control.rs"]
mod window_control;
#[path = "winit_conversion.rs"]
mod winit_conversion;
