#![cfg(feature = "devtools")]

use std::time::Instant;

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_devtools_protocol::TracePhase;
use incular_platform::WindowId;
use incular_runtime::{Application, ProfilerMode, RenderFrameMetrics, Signal};
use incular_widgets::{Padding, Widget};

fn frame(app: &mut Application, window: WindowId) {
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(200., 100.)),
        Instant::now(),
    )
    .unwrap()
    .expect("layout and paint produced a scene");
    app.note_render_metrics(window, RenderFrameMetrics::default(), None);
}

#[test]
fn build_layout_and_paint_traces_are_opt_in_and_do_not_wake_the_view() {
    let changed = Signal::new(false);
    let mut app = Application::new({
        let changed = changed.clone();
        move |_| {
            let (inset, color) = if changed.get() {
                (10., Color::BLACK)
            } else {
                (4., Color::WHITE)
            };
            Padding::all(inset, Widget::box_(Size::new(40., 20.), color)).into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    assert!(!app.frame_requested(window));
    assert_eq!(app.profiler_history().recorded(), 0);
    assert!(app.devtools_take_deep_trace(window, 1).is_none());

    app.set_profiler_mode(ProfilerMode::Profiling);
    app.set_profiler_mode(ProfilerMode::Profiling);
    assert!(app.devtools_begin_deep_trace(window, 128));
    assert!(!app.frame_requested(window));
    changed.set(true);
    frame(&mut app, window);
    let trace = app
        .devtools_take_deep_trace(window, 2)
        .expect("real frame trace");
    assert!(!trace.truncated);
    assert_eq!(trace.dropped_events, 0);
    for phase in [TracePhase::Build, TracePhase::Layout, TracePhase::Paint] {
        assert!(
            trace.events.iter().any(|event| event.phase == phase),
            "missing {phase:?}: {trace:?}"
        );
    }
    for (index, event) in trace.events.iter().enumerate() {
        assert!(event.parent.is_none_or(|parent| (parent as usize) < index));
    }
    assert!(app.devtools_take_deep_trace(window, 2).is_none());
    let record = app.profiler_history().latest().expect("profiled frame");
    assert!(record.work.laid_out_render_objects > 0);
    assert!(record.work.repainted_render_objects > 0);
    assert_eq!(app.profiler_history().recorded(), 1);

    app.set_profiler_mode(ProfilerMode::Normal);
    assert!(!app.frame_requested(window));
    changed.set(false);
    frame(&mut app, window);
    assert!(app.devtools_take_deep_trace(window, 3).is_none());
    assert_eq!(app.profiler_history().recorded(), 1);
}
