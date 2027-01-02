//! Integration tests of `incular-core`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "advanced_input.rs"]
mod advanced_input;
#[path = "arena_pages.rs"]
mod arena_pages;
#[path = "compact_sort.rs"]
mod compact_sort;
#[path = "consumer_storage.rs"]
mod consumer_storage;
#[path = "flutter350_app_build_version.rs"]
mod flutter350_app_build_version;
#[path = "flutter350_bit_field.rs"]
mod flutter350_bit_field;
#[path = "flutter350_caching_iterable.rs"]
mod flutter350_caching_iterable;
#[path = "flutter350_change_notifier_disposal.rs"]
mod flutter350_change_notifier_disposal;
#[path = "flutter350_change_notifier_parity.rs"]
mod flutter350_change_notifier_parity;
#[path = "flutter350_color_channel_options.rs"]
mod flutter350_color_channel_options;
#[path = "flutter350_color_interpolation_bytes.rs"]
mod flutter350_color_interpolation_bytes;
#[path = "flutter350_color_swatch.rs"]
mod flutter350_color_swatch;
#[path = "flutter350_compute.rs"]
mod flutter350_compute;
#[path = "flutter350_debug_double_precision.rs"]
mod flutter350_debug_double_precision;
#[path = "flutter350_debug_instrumentation.rs"]
mod flutter350_debug_instrumentation;
#[path = "flutter350_debug_print.rs"]
mod flutter350_debug_print;
#[path = "flutter350_diagnostic_enum_and_integer.rs"]
mod flutter350_diagnostic_enum_and_integer;
#[path = "flutter350_diagnostic_messages_and_flags.rs"]
mod flutter350_diagnostic_messages_and_flags;
#[path = "flutter350_diagnostic_object_flags.rs"]
mod flutter350_diagnostic_object_flags;
#[path = "flutter350_diagnostic_properties.rs"]
mod flutter350_diagnostic_properties;
#[path = "flutter350_diagnostic_tree.rs"]
mod flutter350_diagnostic_tree;
#[path = "flutter350_foundation_annotations.rs"]
mod flutter350_foundation_annotations;
#[path = "flutter350_foundation_clamp.rs"]
mod flutter350_foundation_clamp;
#[path = "flutter350_foundation_collections.rs"]
mod flutter350_foundation_collections;
#[path = "flutter350_foundation_serialization.rs"]
mod flutter350_foundation_serialization;
#[path = "flutter350_framework_console.rs"]
mod flutter350_framework_console;
#[path = "flutter350_framework_errors.rs"]
mod flutter350_framework_errors;
#[path = "flutter350_framework_live_stack.rs"]
mod flutter350_framework_live_stack;
#[path = "flutter350_framework_version.rs"]
mod flutter350_framework_version;
#[path = "flutter350_hue_conversion.rs"]
mod flutter350_hue_conversion;
#[path = "flutter350_hue_short_arc.rs"]
mod flutter350_hue_short_arc;
#[path = "flutter350_keyboard_key_ids.rs"]
mod flutter350_keyboard_key_ids;
#[path = "flutter350_keyboard_key_labels.rs"]
mod flutter350_keyboard_key_labels;
#[path = "flutter350_lazy_diagnostic_properties.rs"]
mod flutter350_lazy_diagnostic_properties;
#[path = "flutter350_lerp_duration.rs"]
mod flutter350_lerp_duration;
#[path = "flutter350_licenses.rs"]
mod flutter350_licenses;
#[path = "flutter350_matrix_utils.rs"]
mod flutter350_matrix_utils;
#[path = "flutter350_memory_allocations.rs"]
mod flutter350_memory_allocations;
#[path = "flutter350_merged_listenable.rs"]
mod flutter350_merged_listenable;
#[path = "flutter350_notifier_dispatch_parity.rs"]
mod flutter350_notifier_dispatch_parity;
#[path = "flutter350_observer_lists.rs"]
mod flutter350_observer_lists;
#[path = "flutter350_persistent_hash_map.rs"]
mod flutter350_persistent_hash_map;
#[path = "flutter350_stack_diagnostics.rs"]
mod flutter350_stack_diagnostics;
#[path = "flutter350_stack_frame.rs"]
mod flutter350_stack_frame;
#[path = "flutter350_synchronous_future.rs"]
mod flutter350_synchronous_future;
#[path = "flutter350_timeline.rs"]
mod flutter350_timeline;
#[path = "flutter350_wide_color.rs"]
mod flutter350_wide_color;
#[path = "flutter_color_interpolation.rs"]
mod flutter_color_interpolation;
#[path = "hot_reload.rs"]
mod hot_reload;
#[path = "inherited_lookup.rs"]
mod inherited_lookup;
#[path = "lerp_extrapolation.rs"]
mod lerp_extrapolation;
#[path = "memory.rs"]
mod memory;
#[path = "public_api.rs"]
mod public_api;
#[path = "reactivity.rs"]
mod reactivity;
#[path = "shortcut_letter.rs"]
mod shortcut_letter;
#[path = "transform_bounds.rs"]
mod transform_bounds;
#[path = "transform_lerp.rs"]
mod transform_lerp;
#[path = "transform_rect_bbox.rs"]
mod transform_rect_bbox;
