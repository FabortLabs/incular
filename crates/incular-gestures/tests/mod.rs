//! Integration tests of `incular-gestures`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "button_taps.rs"]
mod button_taps;
#[path = "device_gesture_settings.rs"]
mod device_gesture_settings;
#[path = "drag_start_behavior.rs"]
mod drag_start_behavior;
#[path = "flutter350_action_subclasses.rs"]
mod flutter350_action_subclasses;
#[path = "flutter350_android_raw_keyboard.rs"]
mod flutter350_android_raw_keyboard;
#[path = "flutter350_apple_raw_keyboard.rs"]
mod flutter350_apple_raw_keyboard;
#[path = "flutter350_arena_winner_decisions.rs"]
mod flutter350_arena_winner_decisions;
#[path = "flutter350_callback_detail_diagnostics.rs"]
mod flutter350_callback_detail_diagnostics;
#[path = "flutter350_direct_long_press.rs"]
mod flutter350_direct_long_press;
#[path = "flutter350_drag_button_changes.rs"]
mod flutter350_drag_button_changes;
#[path = "flutter350_drag_details_diagnostics.rs"]
mod flutter350_drag_details_diagnostics;
#[path = "flutter350_drag_start_timestamps.rs"]
mod flutter350_drag_start_timestamps;
#[path = "flutter350_drag_supported_devices.rs"]
mod flutter350_drag_supported_devices;
#[path = "flutter350_drag_velocity_clamp.rs"]
mod flutter350_drag_velocity_clamp;
#[path = "flutter350_focus_allocation_events.rs"]
mod flutter350_focus_allocation_events;
#[path = "flutter350_focus_diagnostic_properties.rs"]
mod flutter350_focus_diagnostic_properties;
#[path = "flutter350_fuchsia_raw_keyboard.rs"]
mod flutter350_fuchsia_raw_keyboard;
#[path = "flutter350_gesture_arena_team.rs"]
mod flutter350_gesture_arena_team;
#[path = "flutter350_hit_test_transforms.rs"]
mod flutter350_hit_test_transforms;
#[path = "flutter350_least_squares.rs"]
mod flutter350_least_squares;
#[path = "flutter350_linux_raw_keyboard.rs"]
mod flutter350_linux_raw_keyboard;
#[path = "flutter350_logical_key_set_identity.rs"]
mod flutter350_logical_key_set_identity;
#[path = "flutter350_long_press_button_routing.rs"]
mod flutter350_long_press_button_routing;
#[path = "flutter350_managed_arena.rs"]
mod flutter350_managed_arena;
#[path = "flutter350_managed_double_tap.rs"]
mod flutter350_managed_double_tap;
#[path = "flutter350_managed_tap_drag_competition.rs"]
mod flutter350_managed_tap_drag_competition;
#[path = "flutter350_monodrag_arena_threshold.rs"]
mod flutter350_monodrag_arena_threshold;
#[path = "flutter350_monodrag_buttons.rs"]
mod flutter350_monodrag_buttons;
#[path = "flutter350_multidrag.rs"]
mod flutter350_multidrag;
#[path = "flutter350_multitouch_drag.rs"]
mod flutter350_multitouch_drag;
#[path = "flutter350_offset_pair.rs"]
mod flutter350_offset_pair;
#[path = "flutter350_pan_velocity_sample_windows.rs"]
mod flutter350_pan_velocity_sample_windows;
#[path = "flutter350_pointer_diagnostic_text.rs"]
mod flutter350_pointer_diagnostic_text;
#[path = "flutter350_pointer_event_copy.rs"]
mod flutter350_pointer_event_copy;
#[path = "flutter350_pointer_event_primitives.rs"]
mod flutter350_pointer_event_primitives;
#[path = "flutter350_pointer_event_projection.rs"]
mod flutter350_pointer_event_projection;
#[path = "flutter350_pointer_packet_converter.rs"]
mod flutter350_pointer_packet_converter;
#[path = "flutter350_pointer_resampler.rs"]
mod flutter350_pointer_resampler;
#[path = "flutter350_pointer_router.rs"]
mod flutter350_pointer_router;
#[path = "flutter350_pointer_signal_identity.rs"]
mod flutter350_pointer_signal_identity;
#[path = "flutter350_primary_pointer.rs"]
mod flutter350_primary_pointer;
#[path = "flutter350_raw_key_diagnostics.rs"]
mod flutter350_raw_key_diagnostics;
#[path = "flutter350_scale_details.rs"]
mod flutter350_scale_details;
#[path = "flutter350_serial_tap_competition.rs"]
mod flutter350_serial_tap_competition;
#[path = "flutter350_shared_hit_test_result.rs"]
mod flutter350_shared_hit_test_result;
#[path = "flutter350_shortcut_activator_diagnostics.rs"]
mod flutter350_shortcut_activator_diagnostics;
#[path = "flutter350_sliver_hit_test_result.rs"]
mod flutter350_sliver_hit_test_result;
#[path = "flutter350_tap_button_sequence.rs"]
mod flutter350_tap_button_sequence;
#[path = "flutter350_tap_callback_errors.rs"]
mod flutter350_tap_callback_errors;
#[path = "flutter350_tap_slop.rs"]
mod flutter350_tap_slop;
#[path = "flutter350_transformed_drag_thresholds.rs"]
mod flutter350_transformed_drag_thresholds;
#[path = "flutter350_upstream_tap_and_drag.rs"]
mod flutter350_upstream_tap_and_drag;
#[path = "flutter350_upstream_taps.rs"]
mod flutter350_upstream_taps;
#[path = "flutter350_velocity_tracker.rs"]
mod flutter350_velocity_tracker;
#[path = "flutter350_velocity_tracking_errors.rs"]
mod flutter350_velocity_tracking_errors;
#[path = "flutter350_velocity_value.rs"]
mod flutter350_velocity_value;
#[path = "flutter350_web_raw_keyboard.rs"]
mod flutter350_web_raw_keyboard;
#[path = "flutter350_windows_raw_keyboard.rs"]
mod flutter350_windows_raw_keyboard;
#[path = "flutter_recognizers.rs"]
mod flutter_recognizers;
#[path = "flutter_scale_velocity_parity.rs"]
mod flutter_scale_velocity_parity;
#[path = "flutter_timing.rs"]
mod flutter_timing;
#[path = "focus_highlight.rs"]
mod focus_highlight;
#[path = "focus_reading_order.rs"]
mod focus_reading_order;
#[path = "focus_reading_order_equivalence.rs"]
mod focus_reading_order_equivalence;
#[path = "focus_scope_transitions.rs"]
mod focus_scope_transitions;
#[path = "gestures.rs"]
mod gestures;
#[path = "mixed_monodrag.rs"]
mod mixed_monodrag;
#[path = "press_deadlines.rs"]
mod press_deadlines;
#[path = "scale_pan_zoom.rs"]
mod scale_pan_zoom;
#[path = "scale_slop.rs"]
mod scale_slop;
#[path = "tap_cancel.rs"]
mod tap_cancel;
#[path = "velocity_tracker_kind.rs"]
mod velocity_tracker_kind;
