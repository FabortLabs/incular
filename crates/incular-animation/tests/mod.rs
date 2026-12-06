//! Integration tests of `incular-animation`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "animation_behavior.rs"]
mod animation_behavior;
#[path = "animation_graph.rs"]
mod animation_graph;
#[path = "controller_dispose.rs"]
mod controller_dispose;
#[path = "flutter350_animation_controller_targets.rs"]
mod flutter350_animation_controller_targets;
#[path = "flutter350_animation_from_listenable.rs"]
mod flutter350_animation_from_listenable;
#[path = "flutter350_animation_style_parity.rs"]
mod flutter350_animation_style_parity;
#[path = "flutter350_curve_animation_lifecycle.rs"]
mod flutter350_curve_animation_lifecycle;
#[path = "flutter350_curve_storage.rs"]
mod flutter350_curve_storage;
#[path = "flutter350_frame_callback_rescheduling.rs"]
mod flutter350_frame_callback_rescheduling;
#[path = "flutter350_lazy_animation_listeners.rs"]
mod flutter350_lazy_animation_listeners;
#[path = "flutter350_listener_iteration.rs"]
mod flutter350_listener_iteration;
#[path = "flutter350_matrix4_tween.rs"]
mod flutter350_matrix4_tween;
#[path = "flutter350_performance_mode.rs"]
mod flutter350_performance_mode;
#[path = "flutter350_scheduler_debug_banners.rs"]
mod flutter350_scheduler_debug_banners;
#[path = "flutter350_scheduler_priority.rs"]
mod flutter350_scheduler_priority;
#[path = "flutter350_signed_repeat.rs"]
mod flutter350_signed_repeat;
#[path = "flutter350_ticker_debug.rs"]
mod flutter350_ticker_debug;
#[path = "flutter350_ticker_future_stream.rs"]
mod flutter350_ticker_future_stream;
#[path = "flutter350_ticker_provider.rs"]
mod flutter350_ticker_provider;
#[path = "flutter350_ticker_takeover.rs"]
mod flutter350_ticker_takeover;
#[path = "flutter350_tween_type_policy.rs"]
mod flutter350_tween_type_policy;
#[path = "flutter350_upstream_animation_observers.rs"]
mod flutter350_upstream_animation_observers;
#[path = "flutter350_upstream_curve_geometry.rs"]
mod flutter350_upstream_curve_geometry;
#[path = "flutter350_upstream_curve_samples.rs"]
mod flutter350_upstream_curve_samples;
#[path = "flutter350_upstream_tween_sequences.rs"]
mod flutter350_upstream_tween_sequences;
#[path = "flutter350_upstream_tween_values.rs"]
mod flutter350_upstream_tween_values;
#[path = "flutter_animation_parity.rs"]
mod flutter_animation_parity;
#[path = "flutter_controller_and_physics_regressions.rs"]
mod flutter_controller_and_physics_regressions;
#[path = "flutter_curves.rs"]
mod flutter_curves;
#[path = "flutter_physics.rs"]
mod flutter_physics;
#[path = "flutter_upstream_physics.rs"]
mod flutter_upstream_physics;
#[path = "frame_deadlines.rs"]
mod frame_deadlines;
#[path = "motion.rs"]
mod motion;
#[path = "public_api.rs"]
mod public_api;
#[path = "reactive_observation.rs"]
mod reactive_observation;
#[path = "scheduler_time_dilation.rs"]
mod scheduler_time_dilation;
