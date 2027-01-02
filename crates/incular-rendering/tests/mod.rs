//! Integration tests of `incular-rendering`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "backdrop_key.rs"]
mod backdrop_key;
#[path = "backdrop_plan.rs"]
mod backdrop_plan;
#[path = "bounds_memo_pages.rs"]
mod bounds_memo_pages;
#[path = "canvas_blend_modes.rs"]
mod canvas_blend_modes;
#[path = "canvas_layer_filters.rs"]
mod canvas_layer_filters;
#[path = "canvas_vertices.rs"]
mod canvas_vertices;
#[path = "color_filter_mode.rs"]
mod color_filter_mode;
#[path = "compositor_culling.rs"]
mod compositor_culling;
#[path = "deep_layers.rs"]
mod deep_layers;
#[path = "effect_transform_reuse.rs"]
mod effect_transform_reuse;
#[path = "flatten_reuse.rs"]
mod flatten_reuse;
#[path = "flutter350_affine_paint_culling.rs"]
mod flutter350_affine_paint_culling;
#[path = "flutter350_annotated_region_search.rs"]
mod flutter350_annotated_region_search;
#[path = "flutter350_canvas_affine_state.rs"]
mod flutter350_canvas_affine_state;
#[path = "flutter350_canvas_clip_bounds.rs"]
mod flutter350_canvas_clip_bounds;
#[path = "flutter350_debug_opacity.rs"]
mod flutter350_debug_opacity;
#[path = "flutter350_debug_padding.rs"]
mod flutter350_debug_padding;
#[path = "flutter350_empty_opacity_layers.rs"]
mod flutter350_empty_opacity_layers;
#[path = "flutter350_endpoint_arcs.rs"]
mod flutter350_endpoint_arcs;
#[path = "flutter350_image_filter_config.rs"]
mod flutter350_image_filter_config;
#[path = "flutter350_implicit_fill_close.rs"]
mod flutter350_implicit_fill_close;
#[path = "flutter350_implicit_path_origins.rs"]
mod flutter350_implicit_path_origins;
#[path = "flutter350_layer_annotations.rs"]
mod flutter350_layer_annotations;
#[path = "flutter350_layer_clip_diagnostics.rs"]
mod flutter350_layer_clip_diagnostics;
#[path = "flutter350_layer_composition_callbacks.rs"]
mod flutter350_layer_composition_callbacks;
#[path = "flutter350_layer_invalidation.rs"]
mod flutter350_layer_invalidation;
#[path = "flutter350_layer_mutations.rs"]
mod flutter350_layer_mutations;
#[path = "flutter350_layer_resource_lifetimes.rs"]
mod flutter350_layer_resource_lifetimes;
#[path = "flutter350_layer_topology.rs"]
mod flutter350_layer_topology;
#[path = "flutter350_oval_arcs.rs"]
mod flutter350_oval_arcs;
#[path = "flutter350_overlay_partition_order.rs"]
mod flutter350_overlay_partition_order;
#[path = "flutter350_painting_context_hints.rs"]
mod flutter350_painting_context_hints;
#[path = "flutter350_path_curve_bounds.rs"]
mod flutter350_path_curve_bounds;
#[path = "flutter350_path_metrics.rs"]
mod flutter350_path_metrics;
#[path = "flutter350_rectangle_path_boundary.rs"]
mod flutter350_rectangle_path_boundary;
#[path = "flutter350_selection_utils.rs"]
mod flutter350_selection_utils;
#[path = "flutter350_standard_path_shapes.rs"]
mod flutter350_standard_path_shapes;
#[path = "flutter350_transform_diagnostics.rs"]
mod flutter350_transform_diagnostics;
#[path = "flutter350_viewport_axis_debug.rs"]
mod flutter350_viewport_axis_debug;
#[path = "gradient_rotation.rs"]
mod gradient_rotation;
#[path = "gradient_tiling.rs"]
mod gradient_tiling;
#[path = "list_culling.rs"]
mod list_culling;
#[path = "path_boolean.rs"]
mod path_boolean;
#[path = "path_data.rs"]
mod path_data;
#[path = "path_shapes.rs"]
mod path_shapes;
#[path = "prefetch_pictures.rs"]
mod prefetch_pictures;
#[path = "projective_layers.rs"]
mod projective_layers;
#[path = "rendering.rs"]
mod rendering;
#[path = "rendering_defaults.rs"]
mod rendering_defaults;
#[path = "scene_revision.rs"]
mod scene_revision;
#[path = "shared_pictures.rs"]
mod shared_pictures;
#[path = "slot_reuse.rs"]
mod slot_reuse;
#[path = "slots.rs"]
mod slots;
#[path = "subtree_reuse.rs"]
mod subtree_reuse;
