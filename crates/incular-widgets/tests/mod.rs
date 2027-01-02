//! Integration tests of `incular-widgets`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "action_focus.rs"]
mod action_focus;
#[path = "action_owner_index.rs"]
mod action_owner_index;
#[path = "action_presentation.rs"]
mod action_presentation;
#[path = "action_wrappers.rs"]
mod action_wrappers;
#[path = "advanced_input.rs"]
mod advanced_input;
#[path = "advanced_scrolling.rs"]
mod advanced_scrolling;
#[path = "advanced_scrolling_retained_integration.rs"]
mod advanced_scrolling_retained_integration;
#[path = "advanced_slivers.rs"]
mod advanced_slivers;
#[path = "animate.rs"]
mod animate;
#[path = "animated_builders.rs"]
mod animated_builders;
#[path = "animated_cross_fade.rs"]
mod animated_cross_fade;
#[path = "animated_list_edits.rs"]
mod animated_list_edits;
#[path = "animated_size.rs"]
mod animated_size;
#[path = "animated_switcher.rs"]
mod animated_switcher;
#[path = "animation_ticker.rs"]
mod animation_ticker;
#[path = "app_shell.rs"]
mod app_shell;
#[path = "app_title_presence.rs"]
mod app_title_presence;
#[path = "async_builders.rs"]
mod async_builders;
#[path = "back_gesture.rs"]
mod back_gesture;
#[path = "backdrop_group.rs"]
mod backdrop_group;
#[path = "box_decoration_painting.rs"]
mod box_decoration_painting;
#[path = "box_shadow_paint.rs"]
mod box_shadow_paint;
#[path = "canvas_text.rs"]
mod canvas_text;
#[path = "child_semantics_configurations_boundaries.rs"]
mod child_semantics_configurations_boundaries;
#[path = "clip_opacity.rs"]
mod clip_opacity;
#[path = "color_glyph_foreground.rs"]
mod color_glyph_foreground;
#[path = "completed_module_integration.rs"]
mod completed_module_integration;
#[path = "container_corner_radii.rs"]
mod container_corner_radii;
#[path = "custom_layouts.rs"]
mod custom_layouts;
#[path = "custom_paint_clip_delegates.rs"]
mod custom_paint_clip_delegates;
#[path = "custom_paint_semantics.rs"]
mod custom_paint_semantics;
#[path = "deep_tree_lifecycle.rs"]
mod deep_tree_lifecycle;
#[path = "default_asset_bundle.rs"]
mod default_asset_bundle;
#[path = "detector_hover.rs"]
mod detector_hover;
#[path = "devtools.rs"]
mod devtools;
#[path = "devtools_edit.rs"]
mod devtools_edit;
#[path = "devtools_picture_owners.rs"]
mod devtools_picture_owners;
#[path = "devtools_tree_variants.rs"]
mod devtools_tree_variants;
#[path = "devtools_trees.rs"]
mod devtools_trees;
#[path = "dismissible.rs"]
mod dismissible;
#[path = "display_feature_sub_screen.rs"]
mod display_feature_sub_screen;
#[path = "dnd.rs"]
mod dnd;
#[path = "drag_boundary.rs"]
mod drag_boundary;
#[path = "drag_drop_options.rs"]
mod drag_drop_options;
#[path = "drag_feedback.rs"]
mod drag_feedback;
#[path = "drag_target_paths.rs"]
mod drag_target_paths;
#[path = "draggable_sheet.rs"]
mod draggable_sheet;
#[path = "dx_layers.rs"]
mod dx_layers;
#[path = "editable_text.rs"]
mod editable_text;
#[path = "editable_text_alignment.rs"]
mod editable_text_alignment;
#[path = "editable_text_bidi.rs"]
mod editable_text_bidi;
#[path = "editable_text_direction.rs"]
mod editable_text_direction;
#[path = "editable_text_direction_repro.rs"]
mod editable_text_direction_repro;
#[path = "editable_text_input_traits.rs"]
mod editable_text_input_traits;
#[path = "editable_text_interaction.rs"]
mod editable_text_interaction;
#[path = "editable_text_paragraph_layout.rs"]
mod editable_text_paragraph_layout;
#[path = "element_memory.rs"]
mod element_memory;
#[path = "ensure_visible.rs"]
mod ensure_visible;
#[path = "environment.rs"]
mod environment;
#[path = "equal_subtrees.rs"]
mod equal_subtrees;
#[path = "explicit_child_keys.rs"]
mod explicit_child_keys;
#[path = "explicit_transitions.rs"]
mod explicit_transitions;
#[path = "external_drop.rs"]
mod external_drop;
#[path = "fade_in_image.rs"]
mod fade_in_image;
#[path = "flex_hit_index.rs"]
mod flex_hit_index;
#[path = "flex_layout.rs"]
mod flex_layout;
#[path = "floating_headers.rs"]
mod floating_headers;
#[path = "flutter350_absolute_brush_interpolation.rs"]
mod flutter350_absolute_brush_interpolation;
#[path = "flutter350_absorb_pointer_upstream_parity.rs"]
mod flutter350_absorb_pointer_upstream_parity;
#[path = "flutter350_accessibility_evaluation.rs"]
mod flutter350_accessibility_evaluation;
#[path = "flutter350_accessibility_focus_state.rs"]
mod flutter350_accessibility_focus_state;
#[path = "flutter350_accessibility_title.rs"]
mod flutter350_accessibility_title;
#[path = "flutter350_action_listener.rs"]
mod flutter350_action_listener;
#[path = "flutter350_action_scope_state.rs"]
mod flutter350_action_scope_state;
#[path = "flutter350_align_sized_box_parity.rs"]
mod flutter350_align_sized_box_parity;
#[path = "flutter350_animated_container.rs"]
mod flutter350_animated_container;
#[path = "flutter350_animated_image_filtered.rs"]
mod flutter350_animated_image_filtered;
#[path = "flutter350_animated_positioned.rs"]
mod flutter350_animated_positioned;
#[path = "flutter350_animated_size_upstream_parity.rs"]
mod flutter350_animated_size_upstream_parity;
#[path = "flutter350_animated_switcher_upstream_parity.rs"]
mod flutter350_animated_switcher_upstream_parity;
#[path = "flutter350_annotated_region_widgets.rs"]
mod flutter350_annotated_region_widgets;
#[path = "flutter350_aspect_ratio.rs"]
mod flutter350_aspect_ratio;
#[path = "flutter350_async_bundled_image.rs"]
mod flutter350_async_bundled_image;
#[path = "flutter350_autofill_groups.rs"]
mod flutter350_autofill_groups;
#[path = "flutter350_automatic_notched_shape.rs"]
mod flutter350_automatic_notched_shape;
#[path = "flutter350_back_observer_failures.rs"]
mod flutter350_back_observer_failures;
#[path = "flutter350_backdrop_filter_updates.rs"]
mod flutter350_backdrop_filter_updates;
#[path = "flutter350_baseline_policy_selection.rs"]
mod flutter350_baseline_policy_selection;
#[path = "flutter350_beveled_border_paint.rs"]
mod flutter350_beveled_border_paint;
#[path = "flutter350_border_contracts.rs"]
mod flutter350_border_contracts;
#[path = "flutter350_border_interpolation_identity.rs"]
mod flutter350_border_interpolation_identity;
#[path = "flutter350_border_radius_values.rs"]
mod flutter350_border_radius_values;
#[path = "flutter350_border_side_edges.rs"]
mod flutter350_border_side_edges;
#[path = "flutter350_border_side_paint.rs"]
mod flutter350_border_side_paint;
#[path = "flutter350_box_border_interpolation.rs"]
mod flutter350_box_border_interpolation;
#[path = "flutter350_box_border_mixed_lerp.rs"]
mod flutter350_box_border_mixed_lerp;
#[path = "flutter350_box_border_paint_validation.rs"]
mod flutter350_box_border_paint_validation;
#[path = "flutter350_box_border_paths.rs"]
mod flutter350_box_border_paths;
#[path = "flutter350_box_border_stack.rs"]
mod flutter350_box_border_stack;
#[path = "flutter350_box_border_values.rs"]
mod flutter350_box_border_values;
#[path = "flutter350_box_constraints_rendering.rs"]
mod flutter350_box_constraints_rendering;
#[path = "flutter350_box_decoration_contracts.rs"]
mod flutter350_box_decoration_contracts;
#[path = "flutter350_box_decoration_geometry.rs"]
mod flutter350_box_decoration_geometry;
#[path = "flutter350_box_fill_stroke_inset.rs"]
mod flutter350_box_fill_stroke_inset;
#[path = "flutter350_box_scroll_direction.rs"]
mod flutter350_box_scroll_direction;
#[path = "flutter350_box_shadow_interpolation.rs"]
mod flutter350_box_shadow_interpolation;
#[path = "flutter350_build_context_lifetime.rs"]
mod flutter350_build_context_lifetime;
#[path = "flutter350_build_context_phase.rs"]
mod flutter350_build_context_phase;
#[path = "flutter350_build_scope_lifecycle.rs"]
mod flutter350_build_scope_lifecycle;
#[path = "flutter350_bundled_asset_image.rs"]
mod flutter350_bundled_asset_image;
#[path = "flutter350_cached_render_geometry.rs"]
mod flutter350_cached_render_geometry;
#[path = "flutter350_childless_intrinsic_proxies.rs"]
mod flutter350_childless_intrinsic_proxies;
#[path = "flutter350_circular_notched_rectangle.rs"]
mod flutter350_circular_notched_rectangle;
#[path = "flutter350_clip_hit_upstream_parity.rs"]
mod flutter350_clip_hit_upstream_parity;
#[path = "flutter350_clipboard_status_notifier.rs"]
mod flutter350_clipboard_status_notifier;
#[path = "flutter350_competing_taps.rs"]
mod flutter350_competing_taps;
#[path = "flutter350_composited_proxy_measurement.rs"]
mod flutter350_composited_proxy_measurement;
#[path = "flutter350_compound_border_interpolation.rs"]
mod flutter350_compound_border_interpolation;
#[path = "flutter350_constraints_transform.rs"]
mod flutter350_constraints_transform;
#[path = "flutter350_container_decoration.rs"]
mod flutter350_container_decoration;
#[path = "flutter350_container_hit_testing.rs"]
mod flutter350_container_hit_testing;
#[path = "flutter350_container_layout.rs"]
mod flutter350_container_layout;
#[path = "flutter350_container_render_diagnostics.rs"]
mod flutter350_container_render_diagnostics;
#[path = "flutter350_container_shape_clip.rs"]
mod flutter350_container_shape_clip;
#[path = "flutter350_container_transform_alignment.rs"]
mod flutter350_container_transform_alignment;
#[path = "flutter350_context_menu_button_item.rs"]
mod flutter350_context_menu_button_item;
#[path = "flutter350_context_menu_controller.rs"]
mod flutter350_context_menu_controller;
#[path = "flutter350_continuous_border.rs"]
mod flutter350_continuous_border;
#[path = "flutter350_corner_radius_contracts.rs"]
mod flutter350_corner_radius_contracts;
#[path = "flutter350_custom_box_border.rs"]
mod flutter350_custom_box_border;
#[path = "flutter350_custom_paint_parity.rs"]
mod flutter350_custom_paint_parity;
#[path = "flutter350_custom_paint_stack.rs"]
mod flutter350_custom_paint_stack;
#[path = "flutter350_custom_painter_hit.rs"]
mod flutter350_custom_painter_hit;
#[path = "flutter350_custom_painter_repaint.rs"]
mod flutter350_custom_painter_repaint;
#[path = "flutter350_custom_scroll_direction.rs"]
mod flutter350_custom_scroll_direction;
#[path = "flutter350_custom_sliver_grid.rs"]
mod flutter350_custom_sliver_grid;
#[path = "flutter350_debug_overflow_indicator.rs"]
mod flutter350_debug_overflow_indicator;
#[path = "flutter350_decorated_sliver.rs"]
mod flutter350_decorated_sliver;
#[path = "flutter350_decoration_image_color_effects.rs"]
mod flutter350_decoration_image_color_effects;
#[path = "flutter350_decoration_image_crossfade.rs"]
mod flutter350_decoration_image_crossfade;
#[path = "flutter350_decoration_image_paint.rs"]
mod flutter350_decoration_image_paint;
#[path = "flutter350_decoration_shadow_masks.rs"]
mod flutter350_decoration_shadow_masks;
#[path = "flutter350_decoration_value_contracts.rs"]
mod flutter350_decoration_value_contracts;
#[path = "flutter350_default_text_style.rs"]
mod flutter350_default_text_style;
#[path = "flutter350_dense_variable_viewport.rs"]
mod flutter350_dense_variable_viewport;
#[path = "flutter350_directional_border_paint.rs"]
mod flutter350_directional_border_paint;
#[path = "flutter350_directional_decoration_gradient.rs"]
mod flutter350_directional_decoration_gradient;
#[path = "flutter350_directional_decoration_radius.rs"]
mod flutter350_directional_decoration_radius;
#[path = "flutter350_directional_image_paint.rs"]
mod flutter350_directional_image_paint;
#[path = "flutter350_dirty_build_scope_reparent.rs"]
mod flutter350_dirty_build_scope_reparent;
#[path = "flutter350_dismissible_collapse.rs"]
mod flutter350_dismissible_collapse;
#[path = "flutter350_dismissible_list_axis.rs"]
mod flutter350_dismissible_list_axis;
#[path = "flutter350_dry_intrinsic_proxies.rs"]
mod flutter350_dry_intrinsic_proxies;
#[path = "flutter350_duplicate_global_keys.rs"]
mod flutter350_duplicate_global_keys;
#[path = "flutter350_dynamic_global_key_conflicts.rs"]
mod flutter350_dynamic_global_key_conflicts;
#[path = "flutter350_dynamic_intrinsics.rs"]
mod flutter350_dynamic_intrinsics;
#[path = "flutter350_dynamic_outline_same_family.rs"]
mod flutter350_dynamic_outline_same_family;
#[path = "flutter350_dynamic_repaint_boundary.rs"]
mod flutter350_dynamic_repaint_boundary;
#[path = "flutter350_edge_insets_rounded_rect.rs"]
mod flutter350_edge_insets_rounded_rect;
#[path = "flutter350_editable_caret_margin.rs"]
mod flutter350_editable_caret_margin;
#[path = "flutter350_editable_composing_rect.rs"]
mod flutter350_editable_composing_rect;
#[path = "flutter350_editable_cursor_paint.rs"]
mod flutter350_editable_cursor_paint;
#[path = "flutter350_editable_custom_painters.rs"]
mod flutter350_editable_custom_painters;
#[path = "flutter350_editable_fixed_viewport.rs"]
mod flutter350_editable_fixed_viewport;
#[path = "flutter350_editable_intrinsics.rs"]
mod flutter350_editable_intrinsics;
#[path = "flutter350_editable_paint_clip.rs"]
mod flutter350_editable_paint_clip;
#[path = "flutter350_editable_scroll_extent.rs"]
mod flutter350_editable_scroll_extent;
#[path = "flutter350_editable_selection_endpoints.rs"]
mod flutter350_editable_selection_endpoints;
#[path = "flutter350_element_diagnostics.rs"]
mod flutter350_element_diagnostics;
#[path = "flutter350_empty_render_diagnostics.rs"]
mod flutter350_empty_render_diagnostics;
#[path = "flutter350_error_widget_build_boundary.rs"]
mod flutter350_error_widget_build_boundary;
#[path = "flutter350_expandable_semantics.rs"]
mod flutter350_expandable_semantics;
#[path = "flutter350_explicit_transition_geometry.rs"]
mod flutter350_explicit_transition_geometry;
#[path = "flutter350_explicit_view_identity.rs"]
mod flutter350_explicit_view_identity;
#[path = "flutter350_fade_in_image_network.rs"]
mod flutter350_fade_in_image_network;
#[path = "flutter350_fittedbox_baseline.rs"]
mod flutter350_fittedbox_baseline;
#[path = "flutter350_fittedbox_clip.rs"]
mod flutter350_fittedbox_clip;
#[path = "flutter350_fittedbox_directional.rs"]
mod flutter350_fittedbox_directional;
#[path = "flutter350_fittedbox_empty.rs"]
mod flutter350_fittedbox_empty;
#[path = "flutter350_fittedbox_layout.rs"]
mod flutter350_fittedbox_layout;
#[path = "flutter350_fixed_sliver_open_end.rs"]
mod flutter350_fixed_sliver_open_end;
#[path = "flutter350_fixed_sliver_retention.rs"]
mod flutter350_fixed_sliver_retention;
#[path = "flutter350_flex_builder_parent_data.rs"]
mod flutter350_flex_builder_parent_data;
#[path = "flutter350_flex_widget_identity.rs"]
mod flutter350_flex_widget_identity;
#[path = "flutter350_flow_clip.rs"]
mod flutter350_flow_clip;
#[path = "flutter350_flow_upstream_parity.rs"]
mod flutter350_flow_upstream_parity;
#[path = "flutter350_flutter_logo_decoration.rs"]
mod flutter350_flutter_logo_decoration;
#[path = "flutter350_focus_geometry.rs"]
mod flutter350_focus_geometry;
#[path = "flutter350_force_press.rs"]
mod flutter350_force_press;
#[path = "flutter350_form_contracts.rs"]
mod flutter350_form_contracts;
#[path = "flutter350_form_errors.rs"]
mod flutter350_form_errors;
#[path = "flutter350_form_registry.rs"]
mod flutter350_form_registry;
#[path = "flutter350_fractional_direction.rs"]
mod flutter350_fractional_direction;
#[path = "flutter350_future_as_stream.rs"]
mod flutter350_future_as_stream;
#[path = "flutter350_future_builder_snapshots.rs"]
mod flutter350_future_builder_snapshots;
#[path = "flutter350_gesture_device_allowlist.rs"]
mod flutter350_gesture_device_allowlist;
#[path = "flutter350_global_key_layout_order.rs"]
mod flutter350_global_key_layout_order;
#[path = "flutter350_global_key_trace.rs"]
mod flutter350_global_key_trace;
#[path = "flutter350_global_object_key_diagnostics.rs"]
mod flutter350_global_object_key_diagnostics;
#[path = "flutter350_global_object_keys.rs"]
mod flutter350_global_object_keys;
#[path = "flutter350_global_sliver_block.rs"]
mod flutter350_global_sliver_block;
#[path = "flutter350_glyph_icon.rs"]
mod flutter350_glyph_icon;
#[path = "flutter350_gradient_diagnostics.rs"]
mod flutter350_gradient_diagnostics;
#[path = "flutter350_gradient_identity.rs"]
mod flutter350_gradient_identity;
#[path = "flutter350_grid_cross_axis.rs"]
mod flutter350_grid_cross_axis;
#[path = "flutter350_grid_paper.rs"]
mod flutter350_grid_paper;
#[path = "flutter350_grid_view_clip.rs"]
mod flutter350_grid_view_clip;
#[path = "flutter350_icon_theme_data.rs"]
mod flutter350_icon_theme_data;
#[path = "flutter350_ignore_baseline.rs"]
mod flutter350_ignore_baseline;
#[path = "flutter350_image_constructors.rs"]
mod flutter350_image_constructors;
#[path = "flutter350_image_icon.rs"]
mod flutter350_image_icon;
#[path = "flutter350_image_package_asset.rs"]
mod flutter350_image_package_asset;
#[path = "flutter350_image_provider_configuration.rs"]
mod flutter350_image_provider_configuration;
#[path = "flutter350_image_provider_reconfiguration.rs"]
mod flutter350_image_provider_reconfiguration;
#[path = "flutter350_image_resize_layout.rs"]
mod flutter350_image_resize_layout;
#[path = "flutter350_implicit_on_end_upstream_parity.rs"]
mod flutter350_implicit_on_end_upstream_parity;
#[path = "flutter350_implicit_semantics_merge.rs"]
mod flutter350_implicit_semantics_merge;
#[path = "flutter350_implicit_transition_samples.rs"]
mod flutter350_implicit_transition_samples;
#[path = "flutter350_indexed_child_errors.rs"]
mod flutter350_indexed_child_errors;
#[path = "flutter350_indexed_stack_diagnostics.rs"]
mod flutter350_indexed_stack_diagnostics;
#[path = "flutter350_inherited_diagnostics.rs"]
mod flutter350_inherited_diagnostics;
#[path = "flutter350_inherited_flips.rs"]
mod flutter350_inherited_flips;
#[path = "flutter350_inherited_listenable.rs"]
mod flutter350_inherited_listenable;
#[path = "flutter350_inherited_model_scopes.rs"]
mod flutter350_inherited_model_scopes;
#[path = "flutter350_inherited_notifications.rs"]
mod flutter350_inherited_notifications;
#[path = "flutter350_inherited_render.rs"]
mod flutter350_inherited_render;
#[path = "flutter350_inherited_reparent.rs"]
mod flutter350_inherited_reparent;
#[path = "flutter350_inline_paragraph_intrinsics.rs"]
mod flutter350_inline_paragraph_intrinsics;
#[path = "flutter350_inline_paragraph_paint_order.rs"]
mod flutter350_inline_paragraph_paint_order;
#[path = "flutter350_inline_paragraph_semantics_visibility.rs"]
mod flutter350_inline_paragraph_semantics_visibility;
#[path = "flutter350_inline_span_comparison.rs"]
mod flutter350_inline_span_comparison;
#[path = "flutter350_inspector_builder_trace.rs"]
mod flutter350_inspector_builder_trace;
#[path = "flutter350_inspector_creation_location.rs"]
mod flutter350_inspector_creation_location;
#[path = "flutter350_inspector_deep_link.rs"]
mod flutter350_inspector_deep_link;
#[path = "flutter350_inspector_object_groups.rs"]
mod flutter350_inspector_object_groups;
#[path = "flutter350_inspector_project_roots.rs"]
mod flutter350_inspector_project_roots;
#[path = "flutter350_inspector_serialization.rs"]
mod flutter350_inspector_serialization;
#[path = "flutter350_interactive_viewer_geometry.rs"]
mod flutter350_interactive_viewer_geometry;
#[path = "flutter350_intrinsic_height.rs"]
mod flutter350_intrinsic_height;
#[path = "flutter350_layout_builder_global_key_handoffs.rs"]
mod flutter350_layout_builder_global_key_handoffs;
#[path = "flutter350_layout_builder_intrinsic_boundary.rs"]
mod flutter350_layout_builder_intrinsic_boundary;
#[path = "flutter350_layout_builder_rebuild_key.rs"]
mod flutter350_layout_builder_rebuild_key;
#[path = "flutter350_layout_notifications.rs"]
mod flutter350_layout_notifications;
#[path = "flutter350_layoutbuilder_baseline_parity.rs"]
mod flutter350_layoutbuilder_baseline_parity;
#[path = "flutter350_layoutbuilder_dependencies.rs"]
mod flutter350_layoutbuilder_dependencies;
#[path = "flutter350_linear_border.rs"]
mod flutter350_linear_border;
#[path = "flutter350_linear_border_tight_geometry.rs"]
mod flutter350_linear_border_tight_geometry;
#[path = "flutter350_linear_gradients.rs"]
mod flutter350_linear_gradients;
#[path = "flutter350_list_body_parity.rs"]
mod flutter350_list_body_parity;
#[path = "flutter350_list_builder_cache.rs"]
mod flutter350_list_builder_cache;
#[path = "flutter350_list_builder_errors.rs"]
mod flutter350_list_builder_errors;
#[path = "flutter350_list_constructor_assertions.rs"]
mod flutter350_list_constructor_assertions;
#[path = "flutter350_list_view_cache_lifecycle.rs"]
mod flutter350_list_view_cache_lifecycle;
#[path = "flutter350_list_view_corrections.rs"]
mod flutter350_list_view_corrections;
#[path = "flutter350_list_view_input_and_extents.rs"]
mod flutter350_list_view_input_and_extents;
#[path = "flutter350_listener_parity.rs"]
mod flutter350_listener_parity;
#[path = "flutter350_localizations_resolver.rs"]
mod flutter350_localizations_resolver;
#[path = "flutter350_localized_text_rendering.rs"]
mod flutter350_localized_text_rendering;
#[path = "flutter350_logical_box_border.rs"]
mod flutter350_logical_box_border;
#[path = "flutter350_lookup_boundary.rs"]
mod flutter350_lookup_boundary;
#[path = "flutter350_matrix_filter_quality.rs"]
mod flutter350_matrix_filter_quality;
#[path = "flutter350_media_query_aspect_matrix.rs"]
mod flutter350_media_query_aspect_matrix;
#[path = "flutter350_media_query_insets.rs"]
mod flutter350_media_query_insets;
#[path = "flutter350_media_query_lookup.rs"]
mod flutter350_media_query_lookup;
#[path = "flutter350_mixed_corner_radius.rs"]
mod flutter350_mixed_corner_radius;
#[path = "flutter350_mixed_decoration_transition.rs"]
mod flutter350_mixed_decoration_transition;
#[path = "flutter350_mounted_box_borders.rs"]
mod flutter350_mounted_box_borders;
#[path = "flutter350_mounted_child_semantic_configurations.rs"]
mod flutter350_mounted_child_semantic_configurations;
#[path = "flutter350_mounted_force_pressure.rs"]
mod flutter350_mounted_force_pressure;
#[path = "flutter350_mounted_image_stream.rs"]
mod flutter350_mounted_image_stream;
#[path = "flutter350_mounted_intrinsic_flex.rs"]
mod flutter350_mounted_intrinsic_flex;
#[path = "flutter350_mounted_shape_decoration_paint.rs"]
mod flutter350_mounted_shape_decoration_paint;
#[path = "flutter350_mouse_region_overlap.rs"]
mod flutter350_mouse_region_overlap;
#[path = "flutter350_multi_child_layout_parity.rs"]
mod flutter350_multi_child_layout_parity;
#[path = "flutter350_multichild_keyed.rs"]
mod flutter350_multichild_keyed;
#[path = "flutter350_navigation_toolbar_parity.rs"]
mod flutter350_navigation_toolbar_parity;
#[path = "flutter350_negative_shadow_spread.rs"]
mod flutter350_negative_shadow_spread;
#[path = "flutter350_nested_pointer_signal.rs"]
mod flutter350_nested_pointer_signal;
#[path = "flutter350_network_provider_widget.rs"]
mod flutter350_network_provider_widget;
#[path = "flutter350_nullable_border_tweens.rs"]
mod flutter350_nullable_border_tweens;
#[path = "flutter350_nullable_decoration.rs"]
mod flutter350_nullable_decoration;
#[path = "flutter350_nullable_scroll_builders.rs"]
mod flutter350_nullable_scroll_builders;
#[path = "flutter350_object_keys.rs"]
mod flutter350_object_keys;
#[path = "flutter350_obscured_paint.rs"]
mod flutter350_obscured_paint;
#[path = "flutter350_opacity_child_work.rs"]
mod flutter350_opacity_child_work;
#[path = "flutter350_opacity_repaint.rs"]
mod flutter350_opacity_repaint;
#[path = "flutter350_outlined_border_defaults.rs"]
mod flutter350_outlined_border_defaults;
#[path = "flutter350_overflow_bar_parity.rs"]
mod flutter350_overflow_bar_parity;
#[path = "flutter350_overflow_box_baseline.rs"]
mod flutter350_overflow_box_baseline;
#[path = "flutter350_overflow_intrinsic_dimensions.rs"]
mod flutter350_overflow_intrinsic_dimensions;
#[path = "flutter350_overlay_repaint_isolation.rs"]
mod flutter350_overlay_repaint_isolation;
#[path = "flutter350_overscroll_edge_routing.rs"]
mod flutter350_overscroll_edge_routing;
#[path = "flutter350_overscroll_glow_timing.rs"]
mod flutter350_overscroll_glow_timing;
#[path = "flutter350_overscroll_lifecycle.rs"]
mod flutter350_overscroll_lifecycle;
#[path = "flutter350_packaged_font_frame.rs"]
mod flutter350_packaged_font_frame;
#[path = "flutter350_padding_dry_intrinsics.rs"]
mod flutter350_padding_dry_intrinsics;
#[path = "flutter350_padding_intrinsic_extent.rs"]
mod flutter350_padding_intrinsic_extent;
#[path = "flutter350_painting_context_layers.rs"]
mod flutter350_painting_context_layers;
#[path = "flutter350_pan_wins_after_tap.rs"]
mod flutter350_pan_wins_after_tap;
#[path = "flutter350_paragraph_base_direction.rs"]
mod flutter350_paragraph_base_direction;
#[path = "flutter350_paragraph_device_ratio.rs"]
mod flutter350_paragraph_device_ratio;
#[path = "flutter350_paragraph_diagnostics.rs"]
mod flutter350_paragraph_diagnostics;
#[path = "flutter350_paragraph_intrinsic_queries.rs"]
mod flutter350_paragraph_intrinsic_queries;
#[path = "flutter350_paragraph_widget_identity.rs"]
mod flutter350_paragraph_widget_identity;
#[path = "flutter350_parent_data_diagnostics.rs"]
mod flutter350_parent_data_diagnostics;
#[path = "flutter350_password_spell_check.rs"]
mod flutter350_password_spell_check;
#[path = "flutter350_pattern_text_formatters.rs"]
mod flutter350_pattern_text_formatters;
#[path = "flutter350_physical_clip_updates.rs"]
mod flutter350_physical_clip_updates;
#[path = "flutter350_physical_model_clip.rs"]
mod flutter350_physical_model_clip;
#[path = "flutter350_pipeline_owner.rs"]
mod flutter350_pipeline_owner;
#[path = "flutter350_placeholder.rs"]
mod flutter350_placeholder;
#[path = "flutter350_platform_menu_shortcut_wire.rs"]
mod flutter350_platform_menu_shortcut_wire;
#[path = "flutter350_pop_scope_mount_lifetime.rs"]
mod flutter350_pop_scope_mount_lifetime;
#[path = "flutter350_precache_image.rs"]
mod flutter350_precache_image;
#[path = "flutter350_preview_composition.rs"]
mod flutter350_preview_composition;
#[path = "flutter350_preview_diagnostic.rs"]
mod flutter350_preview_diagnostic;
#[path = "flutter350_preview_gallery.rs"]
mod flutter350_preview_gallery;
#[path = "flutter350_preview_host_theme.rs"]
mod flutter350_preview_host_theme;
#[path = "flutter350_preview_inspector.rs"]
mod flutter350_preview_inspector;
#[path = "flutter350_primary_scroll_scope.rs"]
mod flutter350_primary_scroll_scope;
#[path = "flutter350_primitive_border_boundaries.rs"]
mod flutter350_primitive_border_boundaries;
#[path = "flutter350_provider_image_paint_options.rs"]
mod flutter350_provider_image_paint_options;
#[path = "flutter350_proxy_baselines.rs"]
mod flutter350_proxy_baselines;
#[path = "flutter350_proxy_layer_reuse.rs"]
mod flutter350_proxy_layer_reuse;
#[path = "flutter350_radial_gradients.rs"]
mod flutter350_radial_gradients;
#[path = "flutter350_range_maintaining.rs"]
mod flutter350_range_maintaining;
#[path = "flutter350_raw_gesture_deadlines.rs"]
mod flutter350_raw_gesture_deadlines;
#[path = "flutter350_raw_menu_close_parity.rs"]
mod flutter350_raw_menu_close_parity;
#[path = "flutter350_raw_menu_deferred_timing.rs"]
mod flutter350_raw_menu_deferred_timing;
#[path = "flutter350_raw_scrollbar_padding.rs"]
mod flutter350_raw_scrollbar_padding;
#[path = "flutter350_raw_scrollbar_paint.rs"]
mod flutter350_raw_scrollbar_paint;
#[path = "flutter350_raw_tap_button_groups.rs"]
mod flutter350_raw_tap_button_groups;
#[path = "flutter350_relative_rect.rs"]
mod flutter350_relative_rect;
#[path = "flutter350_render_box_diagnostics.rs"]
mod flutter350_render_box_diagnostics;
#[path = "flutter350_render_box_edges.rs"]
mod flutter350_render_box_edges;
#[path = "flutter350_render_checked_intrinsics.rs"]
mod flutter350_render_checked_intrinsics;
#[path = "flutter350_render_coordinates.rs"]
mod flutter350_render_coordinates;
#[path = "flutter350_render_empty_layout_diagnostics.rs"]
mod flutter350_render_empty_layout_diagnostics;
#[path = "flutter350_render_error_box.rs"]
mod flutter350_render_error_box;
#[path = "flutter350_render_flex_intrinsics.rs"]
mod flutter350_render_flex_intrinsics;
#[path = "flutter350_render_intrinsic_constraints.rs"]
mod flutter350_render_intrinsic_constraints;
#[path = "flutter350_render_layout_edge_cases.rs"]
mod flutter350_render_layout_edge_cases;
#[path = "flutter350_render_lifecycle.rs"]
mod flutter350_render_lifecycle;
#[path = "flutter350_render_mutation_boundaries.rs"]
mod flutter350_render_mutation_boundaries;
#[path = "flutter350_render_opacity.rs"]
mod flutter350_render_opacity;
#[path = "flutter350_render_parent_and_layer_lifetime.rs"]
mod flutter350_render_parent_and_layer_lifetime;
#[path = "flutter350_render_parent_data_retirement.rs"]
mod flutter350_render_parent_data_retirement;
#[path = "flutter350_render_pipeline_order.rs"]
mod flutter350_render_pipeline_order;
#[path = "flutter350_render_proxy_parity.rs"]
mod flutter350_render_proxy_parity;
#[path = "flutter350_render_proxy_properties.rs"]
mod flutter350_render_proxy_properties;
#[path = "flutter350_render_reattach.rs"]
mod flutter350_render_reattach;
#[path = "flutter350_render_shader_mask_properties.rs"]
mod flutter350_render_shader_mask_properties;
#[path = "flutter350_render_stack.rs"]
mod flutter350_render_stack;
#[path = "flutter350_render_table_updates.rs"]
mod flutter350_render_table_updates;
#[path = "flutter350_render_transform_coordinates.rs"]
mod flutter350_render_transform_coordinates;
#[path = "flutter350_render_viewport_geometry.rs"]
mod flutter350_render_viewport_geometry;
#[path = "flutter350_render_wrap_intrinsics.rs"]
mod flutter350_render_wrap_intrinsics;
#[path = "flutter350_rendering_allocation_events.rs"]
mod flutter350_rendering_allocation_events;
#[path = "flutter350_repaint_boundaries.rs"]
mod flutter350_repaint_boundaries;
#[path = "flutter350_reparent_state.rs"]
mod flutter350_reparent_state;
#[path = "flutter350_restoration_scope_widgets.rs"]
mod flutter350_restoration_scope_widgets;
#[path = "flutter350_retained_paragraph_geometry.rs"]
mod flutter350_retained_paragraph_geometry;
#[path = "flutter350_rich_paragraph_pronunciation.rs"]
mod flutter350_rich_paragraph_pronunciation;
#[path = "flutter350_rich_text_layout.rs"]
mod flutter350_rich_text_layout;
#[path = "flutter350_rich_text_paint_invalidation.rs"]
mod flutter350_rich_text_paint_invalidation;
#[path = "flutter350_rich_text_semantics_fragments.rs"]
mod flutter350_rich_text_semantics_fragments;
#[path = "flutter350_rotated_box_intrinsics.rs"]
mod flutter350_rotated_box_intrinsics;
#[path = "flutter350_rounded_circle_outline.rs"]
mod flutter350_rounded_circle_outline;
#[path = "flutter350_rtl_padding_and_margin.rs"]
mod flutter350_rtl_padding_and_margin;
#[path = "flutter350_safe_area.rs"]
mod flutter350_safe_area;
#[path = "flutter350_sampled_singular_transform.rs"]
mod flutter350_sampled_singular_transform;
#[path = "flutter350_scale_lifecycle.rs"]
mod flutter350_scale_lifecycle;
#[path = "flutter350_scroll_activity_restore.rs"]
mod flutter350_scroll_activity_restore;
#[path = "flutter350_scroll_cache_extent.rs"]
mod flutter350_scroll_cache_extent;
#[path = "flutter350_scroll_cache_extent_api.rs"]
mod flutter350_scroll_cache_extent_api;
#[path = "flutter350_scroll_notifications.rs"]
mod flutter350_scroll_notifications;
#[path = "flutter350_scroll_physics_position.rs"]
mod flutter350_scroll_physics_position;
#[path = "flutter350_scroll_semantics_traversal_order.rs"]
mod flutter350_scroll_semantics_traversal_order;
#[path = "flutter350_scroll_wheel_arbitration.rs"]
mod flutter350_scroll_wheel_arbitration;
#[path = "flutter350_scroll_wheel_basics.rs"]
mod flutter350_scroll_wheel_basics;
#[path = "flutter350_scrollable_axis_lookup.rs"]
mod flutter350_scrollable_axis_lookup;
#[path = "flutter350_scrollable_deferred_loading.rs"]
mod flutter350_scrollable_deferred_loading;
#[path = "flutter350_scrollable_details.rs"]
mod flutter350_scrollable_details;
#[path = "flutter350_scrollable_geometry_api.rs"]
mod flutter350_scrollable_geometry_api;
#[path = "flutter350_scrollable_restoration.rs"]
mod flutter350_scrollable_restoration;
#[path = "flutter350_scrollable_touch_physics.rs"]
mod flutter350_scrollable_touch_physics;
#[path = "flutter350_scrollbar_painter.rs"]
mod flutter350_scrollbar_painter;
#[path = "flutter350_selectable_toolbar_items.rs"]
mod flutter350_selectable_toolbar_items;
#[path = "flutter350_selection_container_registration.rs"]
mod flutter350_selection_container_registration;
#[path = "flutter350_semantic_boundary_updates.rs"]
mod flutter350_semantic_boundary_updates;
#[path = "flutter350_semantic_tree_lifecycle_and_order.rs"]
mod flutter350_semantic_tree_lifecycle_and_order;
#[path = "flutter350_semantics_heading_geometry.rs"]
mod flutter350_semantics_heading_geometry;
#[path = "flutter350_semantics_layout_sized.rs"]
mod flutter350_semantics_layout_sized;
#[path = "flutter350_semantics_role_checks.rs"]
mod flutter350_semantics_role_checks;
#[path = "flutter350_services_text_formatter_parity.rs"]
mod flutter350_services_text_formatter_parity;
#[path = "flutter350_shape_border_lerp.rs"]
mod flutter350_shape_border_lerp;
#[path = "flutter350_shape_decoration_constructor.rs"]
mod flutter350_shape_decoration_constructor;
#[path = "flutter350_shape_decoration_image.rs"]
mod flutter350_shape_decoration_image;
#[path = "flutter350_shape_decoration_morph.rs"]
mod flutter350_shape_decoration_morph;
#[path = "flutter350_shape_fill_stroke_inset.rs"]
mod flutter350_shape_fill_stroke_inset;
#[path = "flutter350_shape_gradient_transition.rs"]
mod flutter350_shape_gradient_transition;
#[path = "flutter350_shape_hit_and_clip.rs"]
mod flutter350_shape_hit_and_clip;
#[path = "flutter350_shared_gesture_settings.rs"]
mod flutter350_shared_gesture_settings;
#[path = "flutter350_shrink_viewport_clip_policy.rs"]
mod flutter350_shrink_viewport_clip_policy;
#[path = "flutter350_signed_wheel_geometry.rs"]
mod flutter350_signed_wheel_geometry;
#[path = "flutter350_simple_semantics_tree.rs"]
mod flutter350_simple_semantics_tree;
#[path = "flutter350_single_child_primary_scope.rs"]
mod flutter350_single_child_primary_scope;
#[path = "flutter350_singular_transforms.rs"]
mod flutter350_singular_transforms;
#[path = "flutter350_sliver_child_builders.rs"]
mod flutter350_sliver_child_builders;
#[path = "flutter350_sliver_clip.rs"]
mod flutter350_sliver_clip;
#[path = "flutter350_sliver_constrained_cross_axis.rs"]
mod flutter350_sliver_constrained_cross_axis;
#[path = "flutter350_sliver_cross_axis_edges.rs"]
mod flutter350_sliver_cross_axis_edges;
#[path = "flutter350_sliver_cross_axis_floating.rs"]
mod flutter350_sliver_cross_axis_floating;
#[path = "flutter350_sliver_cross_axis_focus.rs"]
mod flutter350_sliver_cross_axis_focus;
#[path = "flutter350_sliver_cross_axis_input.rs"]
mod flutter350_sliver_cross_axis_input;
#[path = "flutter350_sliver_fill_viewport.rs"]
mod flutter350_sliver_fill_viewport;
#[path = "flutter350_sliver_list_blocks.rs"]
mod flutter350_sliver_list_blocks;
#[path = "flutter350_sliver_main_axis_group.rs"]
mod flutter350_sliver_main_axis_group;
#[path = "flutter350_sliver_obstruction.rs"]
mod flutter350_sliver_obstruction;
#[path = "flutter350_sliver_opacity_layers.rs"]
mod flutter350_sliver_opacity_layers;
#[path = "flutter350_sliver_padding.rs"]
mod flutter350_sliver_padding;
#[path = "flutter350_sliver_padding_correction.rs"]
mod flutter350_sliver_padding_correction;
#[path = "flutter350_sliver_padding_hit.rs"]
mod flutter350_sliver_padding_hit;
#[path = "flutter350_sliver_painter_lifecycle.rs"]
mod flutter350_sliver_painter_lifecycle;
#[path = "flutter350_sliver_persistent_header.rs"]
mod flutter350_sliver_persistent_header;
#[path = "flutter350_sliver_reentry_corrections.rs"]
mod flutter350_sliver_reentry_corrections;
#[path = "flutter350_sliver_safe_area.rs"]
mod flutter350_sliver_safe_area;
#[path = "flutter350_sliver_semantics_visibility.rs"]
mod flutter350_sliver_semantics_visibility;
#[path = "flutter350_sliver_viewport_correction.rs"]
mod flutter350_sliver_viewport_correction;
#[path = "flutter350_sliver_visibility_policy.rs"]
mod flutter350_sliver_visibility_policy;
#[path = "flutter350_slivers_mounted_viewport.rs"]
mod flutter350_slivers_mounted_viewport;
#[path = "flutter350_slotted_render_object.rs"]
mod flutter350_slotted_render_object;
#[path = "flutter350_snapshot_controller.rs"]
mod flutter350_snapshot_controller;
#[path = "flutter350_snapshot_painter.rs"]
mod flutter350_snapshot_painter;
#[path = "flutter350_spell_check_at_caret.rs"]
mod flutter350_spell_check_at_caret;
#[path = "flutter350_spell_check_spans.rs"]
mod flutter350_spell_check_spans;
#[path = "flutter350_spell_style_unset_selection.rs"]
mod flutter350_spell_style_unset_selection;
#[path = "flutter350_stack_clip_coverage.rs"]
mod flutter350_stack_clip_coverage;
#[path = "flutter350_stack_directional.rs"]
mod flutter350_stack_directional;
#[path = "flutter350_stack_layout_parity.rs"]
mod flutter350_stack_layout_parity;
#[path = "flutter350_stack_parent_data.rs"]
mod flutter350_stack_parent_data;
#[path = "flutter350_stadium_morph.rs"]
mod flutter350_stadium_morph;
#[path = "flutter350_star_border_signed_insets.rs"]
mod flutter350_star_border_signed_insets;
#[path = "flutter350_star_border_values.rs"]
mod flutter350_star_border_values;
#[path = "flutter350_star_circle_morph.rs"]
mod flutter350_star_circle_morph;
#[path = "flutter350_star_outline.rs"]
mod flutter350_star_outline;
#[path = "flutter350_state_setter_disposal.rs"]
mod flutter350_state_setter_disposal;
#[path = "flutter350_static_scope_layout.rs"]
mod flutter350_static_scope_layout;
#[path = "flutter350_stream_builder_snapshots.rs"]
mod flutter350_stream_builder_snapshots;
#[path = "flutter350_stream_regressions.rs"]
mod flutter350_stream_regressions;
#[path = "flutter350_superellipse_corner_grid.rs"]
mod flutter350_superellipse_corner_grid;
#[path = "flutter350_sweep_gradients.rs"]
mod flutter350_sweep_gradients;
#[path = "flutter350_symmetric_border_edges.rs"]
mod flutter350_symmetric_border_edges;
#[path = "flutter350_system_font_dirty_boundary.rs"]
mod flutter350_system_font_dirty_boundary;
#[path = "flutter350_table_baseline_alignment.rs"]
mod flutter350_table_baseline_alignment;
#[path = "flutter350_table_border.rs"]
mod flutter350_table_border;
#[path = "flutter350_table_direction_and_rows.rs"]
mod flutter350_table_direction_and_rows;
#[path = "flutter350_table_inspector.rs"]
mod flutter350_table_inspector;
#[path = "flutter350_table_intrinsic_column_shrink.rs"]
mod flutter350_table_intrinsic_column_shrink;
#[path = "flutter350_table_intrinsics_parity.rs"]
mod flutter350_table_intrinsics_parity;
#[path = "flutter350_table_retention_semantics.rs"]
mod flutter350_table_retention_semantics;
#[path = "flutter350_tap_drag_arena_competition.rs"]
mod flutter350_tap_drag_arena_competition;
#[path = "flutter350_text_background.rs"]
mod flutter350_text_background;
#[path = "flutter350_text_decorations.rs"]
mod flutter350_text_decorations;
#[path = "flutter350_text_foreground.rs"]
mod flutter350_text_foreground;
#[path = "flutter350_text_fragment_labels.rs"]
mod flutter350_text_fragment_labels;
#[path = "flutter350_text_media_scaling.rs"]
mod flutter350_text_media_scaling;
#[path = "flutter350_text_retained_edges.rs"]
mod flutter350_text_retained_edges;
#[path = "flutter350_text_selection_toolbar_layout.rs"]
mod flutter350_text_selection_toolbar_layout;
#[path = "flutter350_text_style_sources.rs"]
mod flutter350_text_style_sources;
#[path = "flutter350_text_style_tween.rs"]
mod flutter350_text_style_tween;
#[path = "flutter350_title_switcher.rs"]
mod flutter350_title_switcher;
#[path = "flutter350_trackpad_scale.rs"]
mod flutter350_trackpad_scale;
#[path = "flutter350_transform_filters.rs"]
mod flutter350_transform_filters;
#[path = "flutter350_transform_pivots.rs"]
mod flutter350_transform_pivots;
#[path = "flutter350_transformed_clip_geometry.rs"]
mod flutter350_transformed_clip_geometry;
#[path = "flutter350_transformed_monodrag.rs"]
mod flutter350_transformed_monodrag;
#[path = "flutter350_tree_sliver_controller.rs"]
mod flutter350_tree_sliver_controller;
#[path = "flutter350_tree_sliver_rendering.rs"]
mod flutter350_tree_sliver_rendering;
#[path = "flutter350_tree_sliver_style.rs"]
mod flutter350_tree_sliver_style;
#[path = "flutter350_tween_animation_builder.rs"]
mod flutter350_tween_animation_builder;
#[path = "flutter350_two_dimensional_builder_errors.rs"]
mod flutter350_two_dimensional_builder_errors;
#[path = "flutter350_two_dimensional_delegate_allocations.rs"]
mod flutter350_two_dimensional_delegate_allocations;
#[path = "flutter350_two_dimensional_delegate_bounds.rs"]
mod flutter350_two_dimensional_delegate_bounds;
#[path = "flutter350_two_dimensional_delegate_rebuild.rs"]
mod flutter350_two_dimensional_delegate_rebuild;
#[path = "flutter350_two_dimensional_diagonal_pan.rs"]
mod flutter350_two_dimensional_diagonal_pan;
#[path = "flutter350_two_dimensional_ensure_visible.rs"]
mod flutter350_two_dimensional_ensure_visible;
#[path = "flutter350_two_dimensional_keep_alive.rs"]
mod flutter350_two_dimensional_keep_alive;
#[path = "flutter350_two_dimensional_keyed_cells.rs"]
mod flutter350_two_dimensional_keyed_cells;
#[path = "flutter350_two_dimensional_locked_drag.rs"]
mod flutter350_two_dimensional_locked_drag;
#[path = "flutter350_two_dimensional_measurement.rs"]
mod flutter350_two_dimensional_measurement;
#[path = "flutter350_two_dimensional_order_and_hits.rs"]
mod flutter350_two_dimensional_order_and_hits;
#[path = "flutter350_two_dimensional_paint_clip.rs"]
mod flutter350_two_dimensional_paint_clip;
#[path = "flutter350_two_dimensional_parent_geometry.rs"]
mod flutter350_two_dimensional_parent_geometry;
#[path = "flutter350_two_dimensional_repaint_boundaries.rs"]
mod flutter350_two_dimensional_repaint_boundaries;
#[path = "flutter350_two_dimensional_restoration.rs"]
mod flutter350_two_dimensional_restoration;
#[path = "flutter350_two_dimensional_reveal_query.rs"]
mod flutter350_two_dimensional_reveal_query;
#[path = "flutter350_two_dimensional_scope.rs"]
mod flutter350_two_dimensional_scope;
#[path = "flutter350_two_dimensional_scroll_semantics.rs"]
mod flutter350_two_dimensional_scroll_semantics;
#[path = "flutter350_two_dimensional_show_on_screen.rs"]
mod flutter350_two_dimensional_show_on_screen;
#[path = "flutter350_two_dimensional_viewport_guards.rs"]
mod flutter350_two_dimensional_viewport_guards;
#[path = "flutter350_two_dimensional_viewport_resize.rs"]
mod flutter350_two_dimensional_viewport_resize;
#[path = "flutter350_two_dimensional_wheel_signals.rs"]
mod flutter350_two_dimensional_wheel_signals;
#[path = "flutter350_typed_widget_keys.rs"]
mod flutter350_typed_widget_keys;
#[path = "flutter350_undo_history_controller.rs"]
mod flutter350_undo_history_controller;
#[path = "flutter350_unique_widget.rs"]
mod flutter350_unique_widget;
#[path = "flutter350_upstream_formatter_filter_edges.rs"]
mod flutter350_upstream_formatter_filter_edges;
#[path = "flutter350_upstream_text_formatters.rs"]
mod flutter350_upstream_text_formatters;
#[path = "flutter350_value_listenable_builder.rs"]
mod flutter350_value_listenable_builder;
#[path = "flutter350_view_anchor_lifecycle.rs"]
mod flutter350_view_anchor_lifecycle;
#[path = "flutter350_viewport_constraints.rs"]
mod flutter350_viewport_constraints;
#[path = "flutter350_viewport_order.rs"]
mod flutter350_viewport_order;
#[path = "flutter350_viewport_paint_clip.rs"]
mod flutter350_viewport_paint_clip;
#[path = "flutter350_viewport_semantics_cache.rs"]
mod flutter350_viewport_semantics_cache;
#[path = "flutter350_visibility_compositor.rs"]
mod flutter350_visibility_compositor;
#[path = "flutter350_visual_proxy_intrinsics.rs"]
mod flutter350_visual_proxy_intrinsics;
#[path = "flutter350_wheel_paint_matrices.rs"]
mod flutter350_wheel_paint_matrices;
#[path = "flutter350_widget_allocation_publishers.rs"]
mod flutter350_widget_allocation_publishers;
#[path = "flutter350_widget_debug_ancestors.rs"]
mod flutter350_widget_debug_ancestors;
#[path = "flutter350_widget_debug_builder.rs"]
mod flutter350_widget_debug_builder;
#[path = "flutter350_widget_debug_keys.rs"]
mod flutter350_widget_debug_keys;
#[path = "flutter350_widget_inspector_layout_depth.rs"]
mod flutter350_widget_inspector_layout_depth;
#[path = "flutter350_widget_shader_mask.rs"]
mod flutter350_widget_shader_mask;
#[path = "flutter350_widget_sliver_blocks.rs"]
mod flutter350_widget_sliver_blocks;
#[path = "flutter350_widget_span_elision.rs"]
mod flutter350_widget_span_elision;
#[path = "flutter350_widget_span_scaling.rs"]
mod flutter350_widget_span_scaling;
#[path = "flutter350_widget_state_property.rs"]
mod flutter350_widget_state_property;
#[path = "flutter350_widget_states_controller.rs"]
mod flutter350_widget_states_controller;
#[path = "flutter350_wrap_clip.rs"]
mod flutter350_wrap_clip;
#[path = "flutter350_wrap_constraints_parity.rs"]
mod flutter350_wrap_constraints_parity;
#[path = "flutter_box_constraints_parity.rs"]
mod flutter_box_constraints_parity;
#[path = "flutter_box_fit_paint_parity.rs"]
mod flutter_box_fit_paint_parity;
#[path = "flutter_custom_single_layout_parity.rs"]
mod flutter_custom_single_layout_parity;
#[path = "flutter_flex_baseline_geometry_parity.rs"]
mod flutter_flex_baseline_geometry_parity;
#[path = "flutter_indexed_stack_parity.rs"]
mod flutter_indexed_stack_parity;
#[path = "flutter_layout_parity.rs"]
mod flutter_layout_parity;
#[path = "flutter_limited_box_geometry_parity.rs"]
mod flutter_limited_box_geometry_parity;
#[path = "flutter_multichild_layout_parity.rs"]
mod flutter_multichild_layout_parity;
#[path = "flutter_notification_upstream_parity.rs"]
mod flutter_notification_upstream_parity;
#[path = "flutter_paint_hit_scroll_regressions.rs"]
mod flutter_paint_hit_scroll_regressions;
#[path = "flutter_rotated_drag_parity.rs"]
mod flutter_rotated_drag_parity;
#[path = "flutter_shortcut_activator_parity.rs"]
mod flutter_shortcut_activator_parity;
#[path = "flutter_sized_overflow_geometry_parity.rs"]
mod flutter_sized_overflow_geometry_parity;
#[path = "flutter_spacer_flex_geometry_parity.rs"]
mod flutter_spacer_flex_geometry_parity;
#[path = "flutter_stateful_lifecycle_upstream_parity.rs"]
mod flutter_stateful_lifecycle_upstream_parity;
#[path = "flutter_text_formatters.rs"]
mod flutter_text_formatters;
#[path = "flutter_tier3_parity.rs"]
mod flutter_tier3_parity;
#[path = "focus_directional.rs"]
mod focus_directional;
#[path = "focus_geometry_refresh.rs"]
mod focus_geometry_refresh;
#[path = "focus_keyboard.rs"]
mod focus_keyboard;
#[path = "focus_traversal_group.rs"]
mod focus_traversal_group;
#[path = "force_press.rs"]
mod force_press;
#[path = "forms.rs"]
mod forms;
#[path = "frame_budgets.rs"]
mod frame_budgets;
#[path = "generated_subtree_keys.rs"]
mod generated_subtree_keys;
#[path = "gesture_buttons.rs"]
mod gesture_buttons;
#[path = "gesture_local_positions.rs"]
mod gesture_local_positions;
#[path = "gesture_settings.rs"]
mod gesture_settings;
#[path = "global_keyed_sliver_children.rs"]
mod global_keyed_sliver_children;
#[path = "global_keys.rs"]
mod global_keys;
#[path = "glowing_overscroll.rs"]
mod glowing_overscroll;
#[path = "gpu_fade.rs"]
mod gpu_fade;
#[path = "icon_geometry.rs"]
mod icon_geometry;
#[path = "idle_motion.rs"]
mod idle_motion;
#[path = "image_layout.rs"]
mod image_layout;
#[path = "implicit_animations.rs"]
mod implicit_animations;
#[path = "infinite_dimensions.rs"]
mod infinite_dimensions;
#[path = "inherited_context_contracts.rs"]
mod inherited_context_contracts;
#[path = "inherited_data.rs"]
mod inherited_data;
#[path = "interactive_viewer.rs"]
mod interactive_viewer;
#[path = "item_scroll.rs"]
mod item_scroll;
#[path = "keep.rs"]
mod keep;
#[path = "layout_basic.rs"]
mod layout_basic;
#[path = "layout_builder_invalidation.rs"]
mod layout_builder_invalidation;
#[path = "layout_container.rs"]
mod layout_container;
#[path = "layout_defaults.rs"]
mod layout_defaults;
#[path = "layout_dependencies.rs"]
mod layout_dependencies;
#[path = "layout_errors.rs"]
mod layout_errors;
#[path = "layout_flex.rs"]
mod layout_flex;
#[path = "layout_motion.rs"]
mod layout_motion;
#[path = "layout_padding_sizing.rs"]
mod layout_padding_sizing;
#[path = "layout_stack.rs"]
mod layout_stack;
#[path = "layout_table.rs"]
mod layout_table;
#[path = "layout_wrap.rs"]
mod layout_wrap;
#[path = "lazy_layers.rs"]
mod lazy_layers;
#[path = "length_formatter.rs"]
mod length_formatter;
#[path = "linked_layers.rs"]
mod linked_layers;
#[path = "logo_and_size_notifier.rs"]
mod logo_and_size_notifier;
#[path = "magnifier.rs"]
mod magnifier;
#[path = "masonry.rs"]
mod masonry;
#[path = "media_query_flags.rs"]
mod media_query_flags;
#[path = "meta_data.rs"]
mod meta_data;
#[path = "motion.rs"]
mod motion;
#[path = "motion_devtools.rs"]
mod motion_devtools;
#[path = "motion_tooling.rs"]
mod motion_tooling;
#[path = "mouse_region_enter_order.rs"]
mod mouse_region_enter_order;
#[path = "navigation_platform_scopes.rs"]
mod navigation_platform_scopes;
#[path = "navigation_scopes.rs"]
mod navigation_scopes;
#[path = "network_image.rs"]
mod network_image;
#[path = "neutral_defaults.rs"]
mod neutral_defaults;
#[path = "notification_retention.rs"]
mod notification_retention;
#[path = "overlay_layout_builder.rs"]
mod overlay_layout_builder;
#[path = "overlay_tooltip_lifecycle.rs"]
mod overlay_tooltip_lifecycle;
#[path = "overscroll_render.rs"]
mod overscroll_render;
#[path = "paint_options.rs"]
mod paint_options;
#[path = "paint_skipping.rs"]
mod paint_skipping;
#[path = "painting_effects.rs"]
mod painting_effects;
#[path = "physical_models.rs"]
mod physical_models;
#[path = "platform_route_history.rs"]
mod platform_route_history;
#[path = "platform_view.rs"]
mod platform_view;
#[path = "pointer_event_fields.rs"]
mod pointer_event_fields;
#[path = "pointer_focus_wrappers.rs"]
mod pointer_focus_wrappers;
#[path = "pointer_hit_test.rs"]
mod pointer_hit_test;
#[path = "pointer_hover.rs"]
mod pointer_hover;
#[path = "pointer_signal_resolver.rs"]
mod pointer_signal_resolver;
#[path = "positioned_hit_testing.rs"]
mod positioned_hit_testing;
#[path = "presence.rs"]
mod presence;
#[path = "presentation_defaults.rs"]
mod presentation_defaults;
#[path = "provider_image.rs"]
mod provider_image;
#[path = "proxy_constraints.rs"]
mod proxy_constraints;
#[path = "raw_arena_recognizers.rs"]
mod raw_arena_recognizers;
#[path = "raw_autocomplete.rs"]
mod raw_autocomplete;
#[path = "raw_menu_anchor.rs"]
mod raw_menu_anchor;
#[path = "raw_tooltip.rs"]
mod raw_tooltip;
#[path = "recursion.rs"]
mod recursion;
#[path = "relayout_boundaries.rs"]
mod relayout_boundaries;
#[path = "render_box.rs"]
mod render_box;
#[path = "render_invalidation.rs"]
mod render_invalidation;
#[path = "reorder.rs"]
mod reorder;
#[path = "reorderable.rs"]
mod reorderable;
#[path = "repeating_animation.rs"]
mod repeating_animation;
#[path = "resizing_headers.rs"]
mod resizing_headers;
#[path = "rich_text_widget_span.rs"]
mod rich_text_widget_span;
#[path = "route_information_uri.rs"]
mod route_information_uri;
#[path = "router_back_priority.rs"]
mod router_back_priority;
#[path = "safe_area.rs"]
mod safe_area;
#[path = "scroll_animate_to.rs"]
mod scroll_animate_to;
#[path = "scroll_aware_image.rs"]
mod scroll_aware_image;
#[path = "scroll_behavior.rs"]
mod scroll_behavior;
#[path = "scroll_grid_single.rs"]
mod scroll_grid_single;
#[path = "scroll_pages_reorder.rs"]
mod scroll_pages_reorder;
#[path = "scroll_parity_page_wheel.rs"]
mod scroll_parity_page_wheel;
#[path = "scroll_scrollbar_2d.rs"]
mod scroll_scrollbar_2d;
#[path = "scroll_semantics_scaling.rs"]
mod scroll_semantics_scaling;
#[path = "scroll_viewport_lists.rs"]
mod scroll_viewport_lists;
#[path = "scrollable_options.rs"]
mod scrollable_options;
#[path = "scrollbar_pointer_kind.rs"]
mod scrollbar_pointer_kind;
#[path = "selectable_text_pointer.rs"]
mod selectable_text_pointer;
#[path = "selection_area_lifetime.rs"]
mod selection_area_lifetime;
#[path = "selection_repaint.rs"]
mod selection_repaint;
#[path = "selection_screen_order.rs"]
mod selection_screen_order;
#[path = "semantic_roots.rs"]
mod semantic_roots;
#[path = "semantics.rs"]
mod semantics;
#[path = "semantics_flutter_parity.rs"]
mod semantics_flutter_parity;
#[path = "semantics_leaf_updates.rs"]
mod semantics_leaf_updates;
#[path = "semantics_memory.rs"]
mod semantics_memory;
#[path = "shader_backdrop.rs"]
mod shader_backdrop;
#[path = "shape_borders.rs"]
mod shape_borders;
#[path = "shape_decoration.rs"]
mod shape_decoration;
#[path = "shared.rs"]
mod shared;
#[path = "shared_label_style.rs"]
mod shared_label_style;
#[path = "sliver_child_delegates.rs"]
mod sliver_child_delegates;
#[path = "sliver_fixes.rs"]
mod sliver_fixes;
#[path = "sliver_paint_order.rs"]
mod sliver_paint_order;
#[path = "sliver_semantics.rs"]
mod sliver_semantics;
#[path = "snap_headers.rs"]
mod snap_headers;
#[path = "spatial_hit_index.rs"]
mod spatial_hit_index;
#[path = "spell_check.rs"]
mod spell_check;
#[path = "stack_layout.rs"]
mod stack_layout;
#[path = "stateful_builder_relayout.rs"]
mod stateful_builder_relayout;
#[path = "stateful_builder_state_lifetime.rs"]
mod stateful_builder_state_lifetime;
#[path = "stretch_overscroll.rs"]
mod stretch_overscroll;
#[path = "subtree_skipping.rs"]
mod subtree_skipping;
#[path = "subtree_validation_cache.rs"]
mod subtree_validation_cache;
#[path = "svg.rs"]
mod svg;
#[path = "tap_cancel_arena.rs"]
mod tap_cancel_arena;
#[path = "text_color.rs"]
mod text_color;
#[path = "text_height_behavior.rs"]
mod text_height_behavior;
#[path = "text_scale.rs"]
mod text_scale;
#[path = "text_shadow_alignment.rs"]
mod text_shadow_alignment;
#[path = "ticker_mode.rs"]
mod ticker_mode;
#[path = "toolbar_options.rs"]
mod toolbar_options;
#[path = "transaction.rs"]
mod transaction;
#[path = "transform_geometry.rs"]
mod transform_geometry;
#[path = "transient_placement.rs"]
mod transient_placement;
#[path = "transient_surfaces.rs"]
mod transient_surfaces;
#[path = "transition.rs"]
mod transition;
#[path = "tree_editing_semantics_gestures.rs"]
mod tree_editing_semantics_gestures;
#[path = "tree_error_policy.rs"]
mod tree_error_policy;
#[path = "tree_layout_painting.rs"]
mod tree_layout_painting;
#[path = "tree_performance_contracts.rs"]
mod tree_performance_contracts;
#[path = "tree_reconciliation.rs"]
mod tree_reconciliation;
#[path = "tree_rendering.rs"]
mod tree_rendering;
#[path = "tree_scrolling_slivers.rs"]
mod tree_scrolling_slivers;
#[path = "two_dimensional_pinned.rs"]
mod two_dimensional_pinned;
#[path = "update_allocations.rs"]
mod update_allocations;
#[path = "utility_coverage.rs"]
mod utility_coverage;
#[path = "view_lookup.rs"]
mod view_lookup;
#[path = "view_transition.rs"]
mod view_transition;
#[path = "viewport_center.rs"]
mod viewport_center;
#[path = "visibility.rs"]
mod visibility;
#[path = "visibility_options.rs"]
mod visibility_options;
#[path = "wheel_axis_routing.rs"]
mod wheel_axis_routing;
#[path = "wheel_scrolling.rs"]
mod wheel_scrolling;
#[path = "widget_structure_contracts.rs"]
mod widget_structure_contracts;
#[path = "window_chrome.rs"]
mod window_chrome;
#[path = "wrap_table_layout.rs"]
mod wrap_table_layout;
