//! Integration tests of `incular`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "agents_guide.rs"]
mod agents_guide;
#[path = "api_contracts.rs"]
mod api_contracts;
#[path = "architecture_contract.rs"]
mod architecture_contract;
#[path = "control_behavior.rs"]
mod control_behavior;
#[path = "control_interaction.rs"]
mod control_interaction;
#[path = "direct_property_pixels.rs"]
mod direct_property_pixels;
#[path = "external_data_transfer.rs"]
mod external_data_transfer;
#[path = "external_texture_widget.rs"]
mod external_texture_widget;
#[path = "facade_surface.rs"]
mod facade_surface;
#[path = "file_dialogs.rs"]
mod file_dialogs;
#[path = "flutter350_accessibility_contrast_pixels.rs"]
mod flutter350_accessibility_contrast_pixels;
#[path = "flutter350_affine_widget_raster.rs"]
mod flutter350_affine_widget_raster;
#[path = "flutter350_automatic_horizontal_scrollbar_pixels.rs"]
mod flutter350_automatic_horizontal_scrollbar_pixels;
#[path = "flutter350_automatic_scrollbar_idle_pixels.rs"]
mod flutter350_automatic_scrollbar_idle_pixels;
#[path = "flutter350_automatic_scrollbar_padding_pixels.rs"]
mod flutter350_automatic_scrollbar_padding_pixels;
#[path = "flutter350_backdrop_morphology_pixels.rs"]
mod flutter350_backdrop_morphology_pixels;
#[path = "flutter350_banner_shadow_pixels.rs"]
mod flutter350_banner_shadow_pixels;
#[path = "flutter350_bidi_cursor_raster.rs"]
mod flutter350_bidi_cursor_raster;
#[path = "flutter350_blur_anisotropy_pixels.rs"]
mod flutter350_blur_anisotropy_pixels;
#[path = "flutter350_border_constructor_raster.rs"]
mod flutter350_border_constructor_raster;
#[path = "flutter350_box_shadow_pixels.rs"]
mod flutter350_box_shadow_pixels;
#[path = "flutter350_clip_original_pixels.rs"]
mod flutter350_clip_original_pixels;
#[path = "flutter350_clipboard_caret_raster.rs"]
mod flutter350_clipboard_caret_raster;
#[path = "flutter350_color_filter_sepia_raster.rs"]
mod flutter350_color_filter_sepia_raster;
#[path = "flutter350_colored_box_aa_pixels.rs"]
mod flutter350_colored_box_aa_pixels;
#[path = "flutter350_container_child_clip_pixels.rs"]
mod flutter350_container_child_clip_pixels;
#[path = "flutter350_container_decoration_clip_goldens.rs"]
mod flutter350_container_decoration_clip_goldens;
#[path = "flutter350_continuous_border_pixels.rs"]
mod flutter350_continuous_border_pixels;
#[path = "flutter350_custom_paint_atlas.rs"]
mod flutter350_custom_paint_atlas;
#[path = "flutter350_custom_selectable_handle_pixels.rs"]
mod flutter350_custom_selectable_handle_pixels;
#[path = "flutter350_debug_overflow_stripe_pixels.rs"]
mod flutter350_debug_overflow_stripe_pixels;
#[path = "flutter350_decoration_image_lerp_pixels.rs"]
mod flutter350_decoration_image_lerp_pixels;
#[path = "flutter350_deep_sliver_pixels.rs"]
mod flutter350_deep_sliver_pixels;
#[path = "flutter350_default_color_pixels.rs"]
mod flutter350_default_color_pixels;
#[path = "flutter350_directional_decoration_painter_pixels.rs"]
mod flutter350_directional_decoration_painter_pixels;
#[path = "flutter350_disposable_context_facade.rs"]
mod flutter350_disposable_context_facade;
#[path = "flutter350_elliptical_sliver_clip_pixels.rs"]
mod flutter350_elliptical_sliver_clip_pixels;
#[path = "flutter350_explicit_scrollbar_padding_pixels.rs"]
mod flutter350_explicit_scrollbar_padding_pixels;
#[path = "flutter350_filter_widget_goldens.rs"]
mod flutter350_filter_widget_goldens;
#[path = "flutter350_fitted_box_clip_pixels.rs"]
mod flutter350_fitted_box_clip_pixels;
#[path = "flutter350_flow_semantic_frame.rs"]
mod flutter350_flow_semantic_frame;
#[path = "flutter350_fractional_rect_coverage.rs"]
mod flutter350_fractional_rect_coverage;
#[path = "flutter350_gradient_hard_stops.rs"]
mod flutter350_gradient_hard_stops;
#[path = "flutter350_image_filter_mixed_axes.rs"]
mod flutter350_image_filter_mixed_axes;
#[path = "flutter350_image_filter_original_pixels.rs"]
mod flutter350_image_filter_original_pixels;
#[path = "flutter350_image_filter_quality_pixels.rs"]
mod flutter350_image_filter_quality_pixels;
#[path = "flutter350_magnifier_golden.rs"]
mod flutter350_magnifier_golden;
#[path = "flutter350_matrix_filter_original_pixels.rs"]
mod flutter350_matrix_filter_original_pixels;
#[path = "flutter350_nested_filter_pixels.rs"]
mod flutter350_nested_filter_pixels;
#[path = "flutter350_opacity_original_pixels.rs"]
mod flutter350_opacity_original_pixels;
#[path = "flutter350_opaque_border_pixels.rs"]
mod flutter350_opaque_border_pixels;
#[path = "flutter350_original_inline_text_pixels.rs"]
mod flutter350_original_inline_text_pixels;
#[path = "flutter350_original_selection_pixels.rs"]
mod flutter350_original_selection_pixels;
#[path = "flutter350_original_text_pixels.rs"]
mod flutter350_original_text_pixels;
#[path = "flutter350_outline_interpolation_raster.rs"]
mod flutter350_outline_interpolation_raster;
#[path = "flutter350_oversized_image_pixels.rs"]
mod flutter350_oversized_image_pixels;
#[path = "flutter350_page_fractional_text_pixels.rs"]
mod flutter350_page_fractional_text_pixels;
#[path = "flutter350_page_route_barrier_pixels.rs"]
mod flutter350_page_route_barrier_pixels;
#[path = "flutter350_password_echo_pixels.rs"]
mod flutter350_password_echo_pixels;
#[path = "flutter350_physical_clip_pixels.rs"]
mod flutter350_physical_clip_pixels;
#[path = "flutter350_physical_overflow_pixels.rs"]
mod flutter350_physical_overflow_pixels;
#[path = "flutter350_placeholder_stroke_pixels.rs"]
mod flutter350_placeholder_stroke_pixels;
#[path = "flutter350_plain_editable_focus_surface.rs"]
mod flutter350_plain_editable_focus_surface;
#[path = "flutter350_raw_image_ownership_pixels.rs"]
mod flutter350_raw_image_ownership_pixels;
#[path = "flutter350_restorable_value_facade.rs"]
mod flutter350_restorable_value_facade;
#[path = "flutter350_reversed_lazy_sliver_pixels.rs"]
mod flutter350_reversed_lazy_sliver_pixels;
#[path = "flutter350_scrollbar_radius_raster.rs"]
mod flutter350_scrollbar_radius_raster;
#[path = "flutter350_semantics_publication.rs"]
mod flutter350_semantics_publication;
#[path = "flutter350_shader_mask_original_pixels.rs"]
mod flutter350_shader_mask_original_pixels;
#[path = "flutter350_shared_page_controller.rs"]
mod flutter350_shared_page_controller;
#[path = "flutter350_shrink_wrap_overscroll_pixels.rs"]
mod flutter350_shrink_wrap_overscroll_pixels;
#[path = "flutter350_signed_border_raster.rs"]
mod flutter350_signed_border_raster;
#[path = "flutter350_sliver_opacity_snapshot_pixels.rs"]
mod flutter350_sliver_opacity_snapshot_pixels;
#[path = "flutter350_snapshot_widget_pixels.rs"]
mod flutter350_snapshot_widget_pixels;
#[path = "flutter350_star_border_pixels.rs"]
mod flutter350_star_border_pixels;
#[path = "flutter350_superellipse_border_pixels.rs"]
mod flutter350_superellipse_border_pixels;
#[path = "flutter350_text_decoration_spaces.rs"]
mod flutter350_text_decoration_spaces;
#[path = "flutter350_text_foreground_raster.rs"]
mod flutter350_text_foreground_raster;
#[path = "flutter350_texture_widget_pixels.rs"]
mod flutter350_texture_widget_pixels;
#[path = "flutter350_unique_widget_facade.rs"]
mod flutter350_unique_widget_facade;
#[path = "flutter350_visibility_placement_pixels.rs"]
mod flutter350_visibility_placement_pixels;
#[path = "flutter350_widget_preview_factory.rs"]
mod flutter350_widget_preview_factory;
#[path = "flutter350_zero_area_paragraph_clip.rs"]
mod flutter350_zero_area_paragraph_clip;
#[path = "flutter_directionality.rs"]
mod flutter_directionality;
#[path = "forms_focus_surface.rs"]
mod forms_focus_surface;
#[path = "foundation_error_facade.rs"]
mod foundation_error_facade;
#[path = "foundation_license_facade.rs"]
mod foundation_license_facade;
#[path = "frame_allocations.rs"]
mod frame_allocations;
#[path = "heroes.rs"]
mod heroes;
#[path = "idle_frame_allocations.rs"]
mod idle_frame_allocations;
#[path = "issue_dataset.rs"]
mod issue_dataset;
#[path = "material_behavior.rs"]
mod material_behavior;
#[path = "material_menu.rs"]
mod material_menu;
#[path = "material_stress.rs"]
mod material_stress;
#[path = "material_surface.rs"]
mod material_surface;
#[path = "modal_layers.rs"]
mod modal_layers;
#[path = "preferences.rs"]
mod preferences;
#[path = "public_api.rs"]
mod public_api;
#[path = "query.rs"]
mod query;
#[path = "reconciliation_allocations.rs"]
mod reconciliation_allocations;
#[path = "semantics_geometry_frames.rs"]
mod semantics_geometry_frames;
#[path = "semantics_incremental_consistency.rs"]
mod semantics_incremental_consistency;
#[path = "shared_routes.rs"]
mod shared_routes;
#[path = "short_forms.rs"]
mod short_forms;
#[path = "store.rs"]
mod store;
#[path = "test_placement.rs"]
mod test_placement;
#[path = "text_field_allocations.rs"]
mod text_field_allocations;
#[path = "text_overflow_surface.rs"]
mod text_overflow_surface;
#[path = "theme_invalidation.rs"]
mod theme_invalidation;
#[path = "token_screens.rs"]
mod token_screens;
#[path = "translations.rs"]
mod translations;
#[path = "typed_form.rs"]
mod typed_form;
#[path = "typed_router_pages.rs"]
mod typed_router_pages;
#[path = "typed_router_tabs.rs"]
mod typed_router_tabs;
#[path = "typed_routes.rs"]
mod typed_routes;
#[path = "widgets_api.rs"]
mod widgets_api;
#[path = "workspace_layout.rs"]
mod workspace_layout;
