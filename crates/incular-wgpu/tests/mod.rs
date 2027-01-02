//! Integration tests of `incular-wgpu`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "adaptive_cache_budgets.rs"]
mod adaptive_cache_budgets;
#[path = "affine_oval_coverage.rs"]
mod affine_oval_coverage;
#[path = "affine_rectangle_coverage.rs"]
mod affine_rectangle_coverage;
#[path = "alpha_shadow_targets.rs"]
mod alpha_shadow_targets;
#[path = "batch_reordering_readback.rs"]
mod batch_reordering_readback;
#[path = "built_in_shaders.rs"]
mod built_in_shaders;
#[path = "canvas_blend_modes.rs"]
mod canvas_blend_modes;
#[path = "canvas_layer_image_filters.rs"]
mod canvas_layer_image_filters;
#[path = "clip_geometry.rs"]
mod clip_geometry;
#[path = "color_filter_stage.rs"]
mod color_filter_stage;
#[path = "color_glyphs.rs"]
pub(crate) mod color_glyphs;
#[path = "compact_glyphs.rs"]
mod compact_glyphs;
#[path = "compound_stroke_scan.rs"]
mod compound_stroke_scan;
#[path = "convex_clip_coverage.rs"]
mod convex_clip_coverage;
#[path = "culling_batching_cost.rs"]
mod culling_batching_cost;
#[path = "deferred_pipeline.rs"]
mod deferred_pipeline;
#[path = "destination_composition_frames.rs"]
mod destination_composition_frames;
#[path = "draw_breakdown.rs"]
mod draw_breakdown;
#[path = "driver_workarounds.rs"]
mod driver_workarounds;
#[path = "effect_sampling.rs"]
mod effect_sampling;
#[path = "elliptical_rrect_clip.rs"]
mod elliptical_rrect_clip;
#[path = "external_texture.rs"]
mod external_texture;
#[path = "filter_damage_sparse.rs"]
mod filter_damage_sparse;
#[path = "flutter350_backdrop_source_layer.rs"]
mod flutter350_backdrop_source_layer;
#[path = "flutter350_canvas_arc.rs"]
mod flutter350_canvas_arc;
#[path = "flutter350_canvas_clip_difference.rs"]
mod flutter350_canvas_clip_difference;
#[path = "flutter350_canvas_color_filter.rs"]
mod flutter350_canvas_color_filter;
#[path = "flutter350_canvas_coverage_blends.rs"]
mod flutter350_canvas_coverage_blends;
#[path = "flutter350_canvas_destination_alpha.rs"]
mod flutter350_canvas_destination_alpha;
#[path = "flutter350_canvas_drrect.rs"]
mod flutter350_canvas_drrect;
#[path = "flutter350_canvas_dstout.rs"]
mod flutter350_canvas_dstout;
#[path = "flutter350_canvas_gradient_filter.rs"]
mod flutter350_canvas_gradient_filter;
#[path = "flutter350_canvas_gradient_origin.rs"]
mod flutter350_canvas_gradient_origin;
#[path = "flutter350_canvas_image_regions.rs"]
mod flutter350_canvas_image_regions;
#[path = "flutter350_canvas_oval.rs"]
mod flutter350_canvas_oval;
#[path = "flutter350_canvas_points.rs"]
mod flutter350_canvas_points;
#[path = "flutter350_canvas_rect.rs"]
mod flutter350_canvas_rect;
#[path = "flutter350_canvas_rsuperellipse.rs"]
mod flutter350_canvas_rsuperellipse;
#[path = "flutter350_canvas_save_layer.rs"]
mod flutter350_canvas_save_layer;
#[path = "flutter350_canvas_src.rs"]
mod flutter350_canvas_src;
#[path = "flutter350_canvas_vertices.rs"]
mod flutter350_canvas_vertices;
#[path = "flutter350_debug_clip_bypass.rs"]
mod flutter350_debug_clip_bypass;
#[path = "flutter350_glyph_hints.rs"]
mod flutter350_glyph_hints;
#[path = "flutter350_half_alpha_blending.rs"]
mod flutter350_half_alpha_blending;
#[path = "flutter350_image_edge_coverage.rs"]
mod flutter350_image_edge_coverage;
#[path = "flutter350_layer_image_capture.rs"]
mod flutter350_layer_image_capture;
#[path = "flutter350_notch_difference_readback.rs"]
mod flutter350_notch_difference_readback;
#[path = "flutter350_outline_topology.rs"]
mod flutter350_outline_topology;
#[path = "flutter350_overlay_partition_readback.rs"]
mod flutter350_overlay_partition_readback;
#[path = "flutter350_raw_image_filter_quality.rs"]
mod flutter350_raw_image_filter_quality;
#[path = "flutter350_retained_layer_image.rs"]
mod flutter350_retained_layer_image;
#[path = "flutter350_rotated_bevel_coverage_components.rs"]
mod flutter350_rotated_bevel_coverage_components;
#[path = "flutter350_rotated_fill_scan_phase.rs"]
mod flutter350_rotated_fill_scan_phase;
#[path = "flutter350_shader_warm_up.rs"]
mod flutter350_shader_warm_up;
#[path = "flutter350_viewport_stretch.rs"]
mod flutter350_viewport_stretch;
#[path = "frame_outcomes.rs"]
mod frame_outcomes;
#[path = "frame_submissions.rs"]
mod frame_submissions;
#[path = "frame_timing.rs"]
mod frame_timing;
#[path = "glyph_position.rs"]
mod glyph_position;
#[path = "glyph_prefetch.rs"]
mod glyph_prefetch;
#[path = "glyph_uploads.rs"]
mod glyph_uploads;
#[path = "gradient_path_cost.rs"]
mod gradient_path_cost;
#[path = "hairline_destination_readback.rs"]
mod hairline_destination_readback;
#[path = "headless_window_frames.rs"]
mod headless_window_frames;
#[path = "image_pages.rs"]
mod image_pages;
#[path = "indirect_validation.rs"]
mod indirect_validation;
#[path = "instance_upload_reuse.rs"]
mod instance_upload_reuse;
#[path = "lazy_glyph_rasterization.rs"]
mod lazy_glyph_rasterization;
#[path = "matrix_filter_ink.rs"]
mod matrix_filter_ink;
#[path = "memory_pressure.rs"]
mod memory_pressure;
#[path = "memory_report.rs"]
mod memory_report;
#[path = "mesh_arenas.rs"]
mod mesh_arenas;
#[path = "packed_streams.rs"]
mod packed_streams;
#[path = "parallel_paths.rs"]
mod parallel_paths;
#[path = "parallel_preparation.rs"]
mod parallel_preparation;
#[path = "parsed_font_retention.rs"]
mod parsed_font_retention;
#[path = "path_meshes.rs"]
mod path_meshes;
#[path = "path_placement_readback.rs"]
mod path_placement_readback;
#[path = "picture_batches.rs"]
mod picture_batches;
#[path = "picture_capture.rs"]
mod picture_capture;
#[path = "picture_destination_clip.rs"]
mod picture_destination_clip;
#[path = "pipeline_contracts.rs"]
mod pipeline_contracts;
#[path = "precompiled_shaders.rs"]
mod precompiled_shaders;
#[path = "projective_group_readback.rs"]
mod projective_group_readback;
#[path = "renderer.rs"]
mod renderer;
#[path = "rounded_rect_instances.rs"]
mod rounded_rect_instances;
#[path = "shader_dictionary.rs"]
mod shader_dictionary;
#[path = "shader_mask_blend.rs"]
mod shader_mask_blend;
#[path = "shader_mask_overflow.rs"]
mod shader_mask_overflow;
#[path = "shared_glyph_pages.rs"]
mod shared_glyph_pages;
#[path = "shared_gradient_textures.rs"]
mod shared_gradient_textures;
#[path = "shared_image_textures.rs"]
mod shared_image_textures;
#[path = "sibling_path_clips.rs"]
mod sibling_path_clips;
#[path = "slot_motion.rs"]
mod slot_motion;
#[path = "soft_clip_table.rs"]
mod soft_clip_table;
#[path = "subpixel_border_readback.rs"]
mod subpixel_border_readback;
#[path = "surface.rs"]
mod surface;
#[path = "surface_api.rs"]
mod surface_api;
#[path = "surface_ownership.rs"]
mod surface_ownership;
#[path = "sweep_sector_readback.rs"]
mod sweep_sector_readback;
#[path = "tile_raster.rs"]
mod tile_raster;
#[path = "uniform_layer_images.rs"]
mod uniform_layer_images;
#[path = "unsupported_effects.rs"]
mod unsupported_effects;
#[path = "variable_glyphs.rs"]
mod variable_glyphs;
#[path = "webgl_shaders.rs"]
mod webgl_shaders;

#[path = "scroll_reuse.rs"]
mod scroll_reuse;
