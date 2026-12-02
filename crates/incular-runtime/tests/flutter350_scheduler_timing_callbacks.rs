use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_runtime::{
    Application, FrameRecord, FrameTimingCallbacks, FrameTimingSubscription, RenderFrameMetrics,
};
use incular_widgets::Widget;

#[test]
fn timing_callback_panics_are_reported_without_interrupting_empty_batches() {
    let callbacks = FrameTimingCallbacks::default();
    let trace = Rc::new(RefCell::new(Vec::new()));
    callbacks.set_error_handler({
        let trace = trace.clone();
        move |error| trace.borrow_mut().push(error.to_string())
    });
    let failing = callbacks.add(|frames| {
        assert!(frames.is_empty());
        panic!("Exception: Test");
    });
    let succeeding = callbacks.add({
        let trace = trace.clone();
        move |frames| {
            assert!(frames.is_empty());
            trace.borrow_mut().push("next observer".into());
        }
    });

    callbacks.report(&[]);
    assert_eq!(*trace.borrow(), ["Exception: Test", "next observer"]);
    drop(failing);
    drop(succeeding);
    callbacks.report(&[]);
    assert_eq!(trace.borrow().len(), 2);
}

#[test]
fn timing_callbacks_snapshot_order_and_recheck_removals_during_dispatch() {
    let callbacks = FrameTimingCallbacks::default();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let old = Rc::new(RefCell::new(None::<FrameTimingSubscription>));
    let new = Rc::new(RefCell::new(None::<FrameTimingSubscription>));
    let first = callbacks.add({
        let callbacks = callbacks.clone();
        let (trace, old, new) = (trace.clone(), old.clone(), new.clone());
        move |_| {
            trace.borrow_mut().push("first");
            drop(old.borrow_mut().take());
            if new.borrow().is_none() {
                new.borrow_mut().replace(callbacks.add({
                    let trace = trace.clone();
                    move |_| trace.borrow_mut().push("new")
                }));
            }
        }
    });
    old.borrow_mut().replace(callbacks.add({
        let trace = trace.clone();
        move |_| trace.borrow_mut().push("removed")
    }));
    let last = callbacks.add({
        let trace = trace.clone();
        move |_| trace.borrow_mut().push("last")
    });

    callbacks.report(&[]);
    assert_eq!(*trace.borrow(), ["first", "last"]);
    trace.borrow_mut().clear();
    callbacks.report(&[]);
    assert_eq!(*trace.borrow(), ["first", "last", "new"]);
    drop((first, last));
}

#[test]
fn frame_timing_callback_receives_the_completed_renderer_merged_record() {
    let size = Size::new(100., 100.);
    let mut app = Application::new(move |_| Widget::box_(size, Color::WHITE)).unwrap();
    let window = app.primary_window();
    let callbacks = app.frame_timing_callbacks();
    let observed = Rc::new(RefCell::new(Vec::<FrameRecord>::new()));
    let _subscription = callbacks.add({
        let observed = observed.clone();
        move |frames| observed.borrow_mut().extend_from_slice(frames)
    });
    let (_, stats) = app
        .run_window_frame_at(window, Constraints::tight(size), Instant::now())
        .unwrap()
        .unwrap();
    assert!(observed.borrow().is_empty());
    app.note_render_metrics(
        window,
        RenderFrameMetrics {
            prepare_us: 3,
            encode_us: 5,
            submit_us: 7,
            ..RenderFrameMetrics::default()
        },
        None,
    );
    let records = observed.borrow();
    assert_eq!(records.len(), 1);
    assert!(records[0].frame > 0);
    assert_eq!(
        records[0].timings.cpu_total,
        stats.timings.cpu_total.saturating_add(15)
    );
    assert_eq!(records[0].timings.build, stats.timings.build);
}

#[test]
fn native_timeline_event_preserves_exact_flutter_sample_and_units() {
    use incular_runtime::{FrameTimelineEvent, NativeFrameTiming};
    let size = Size::new(100., 100.);
    let mut app = Application::new(move |_| Widget::box_(size, Color::WHITE)).unwrap();
    let callbacks = app.frame_timing_callbacks();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _listen = callbacks.add_timeline({
        let seen = seen.clone();
        move |event| seen.borrow_mut().push(event)
    });
    let flutter_posts = Rc::new(RefCell::new(Vec::new()));
    let _bridge = callbacks.add_flutter_timeline({
        let flutter_posts = flutter_posts.clone();
        move |name, event| {
            flutter_posts
                .borrow_mut()
                .push((name, serde_json::to_value(event).unwrap()))
        }
    });
    let window = app.primary_window();
    app.run_window_frame_at(window, Constraints::tight(size), Instant::now())
        .unwrap();
    app.note_render_metrics(window, RenderFrameMetrics::default(), None);
    assert!(
        seen.borrow().is_empty(),
        "ordinary metrics have no raw timestamps"
    );
    assert!(flutter_posts.borrow().is_empty());

    let timing = NativeFrameTiming {
        frame_number: 1991,
        vsync_start_us: 5000,
        build_start_us: 10000,
        build_finish_us: 15000,
        raster_start_us: 16000,
        raster_finish_us: 20000,
    };
    app.report_native_frame_timings(&[timing]);
    assert_eq!(seen.borrow().len(), 1);
    assert_eq!(FrameTimelineEvent::NAME, "Incular.Frame");
    let expected = serde_json::json!({
        "number": 1991,
        "startTime": 10000,
        "elapsed": 15000,
        "build": 5000,
        "raster": 4000,
        "vsyncOverhead": 5000
    });
    assert_eq!(serde_json::to_value(seen.borrow()[0]).unwrap(), expected);
    assert_eq!(*flutter_posts.borrow(), [("Flutter.Frame", expected)]);

    // A missing/reordered timestamp is not a synthetic fast frame.
    app.report_native_frame_timings(&[NativeFrameTiming {
        raster_start_us: 1000,
        ..timing
    }]);
    assert_eq!(seen.borrow().len(), 1);
    assert_eq!(flutter_posts.borrow().len(), 1);
    app.report_native_frame_timings(&[
        NativeFrameTiming {
            frame_number: 1992,
            ..timing
        },
        NativeFrameTiming {
            frame_number: 1993,
            ..timing
        },
    ]);
    assert_eq!(
        seen.borrow()
            .iter()
            .map(|frame| frame.number)
            .collect::<Vec<_>>(),
        [1991, 1992, 1993]
    );
    assert_eq!(
        flutter_posts
            .borrow()
            .iter()
            .map(|(name, payload)| (*name, payload["number"].as_u64().unwrap()))
            .collect::<Vec<_>>(),
        [
            ("Flutter.Frame", 1991),
            ("Flutter.Frame", 1992),
            ("Flutter.Frame", 1993)
        ]
    );
}

#[test]
fn late_frame_reports_from_closed_or_foreign_windows_do_not_count() {
    use incular_platform::WindowOptions;

    let root = || Widget::box_(Size::new(30., 30.), Color::WHITE);
    let mut app = Application::new(|_| Widget::box_(Size::new(30., 30.), Color::WHITE)).unwrap();
    let foreign = Application::new(|_| Widget::box_(Size::new(30., 30.), Color::WHITE)).unwrap();
    let live = app.primary_window();
    assert_eq!(live.index(), foreign.primary_window().index());
    let closed = app
        .open_window(WindowOptions::default(), root())
        .unwrap()
        .id();
    assert!(app.close_window(closed));
    let replacement = app
        .open_window(WindowOptions::default(), root())
        .unwrap()
        .id();
    assert_eq!(closed.index(), replacement.index());
    assert_ne!(closed.generation(), replacement.generation());

    let reports = Rc::new(RefCell::new(Vec::new()));
    let _subscription = app.frame_timing_callbacks().add({
        let reports = reports.clone();
        move |frames| reports.borrow_mut().extend(frames.iter().map(|f| f.frame))
    });
    let start = Instant::now();
    let bounds = Constraints::tight(Size::new(100., 100.));
    app.run_window_frame_at(live, bounds, start)
        .unwrap()
        .unwrap();
    app.note_render_metrics(live, RenderFrameMetrics::default(), None);
    let first_id = reports.borrow()[0];
    let before = app.performance_snapshot();

    for invalid in [closed, foreign.primary_window()] {
        assert!(!app.contains_window(invalid));
        app.note_frame_requested(invalid);
        app.note_presented(invalid, false);
        app.note_presented(invalid, true);
        app.note_render_metrics(
            invalid,
            RenderFrameMetrics {
                prepare_us: 100_000,
                ..RenderFrameMetrics::default()
            },
            None,
        );
    }
    let after = app.performance_snapshot();
    assert_eq!(after.scheduler, before.scheduler);
    assert_eq!(after.budget, before.budget);
    assert_eq!(after.windows, before.windows);
    assert_eq!(*reports.borrow(), [first_id]);

    app.note_frame_requested(live);
    app.run_window_frame_at(live, bounds, start)
        .unwrap()
        .unwrap();
    app.note_presented(live, true);
    app.note_render_metrics(live, RenderFrameMetrics::default(), None);
    assert_eq!(*reports.borrow(), [first_id, first_id + 1]);
    let counters = app.performance_snapshot().scheduler;
    assert_eq!(
        counters.redraw_requests,
        before.scheduler.redraw_requests + 1
    );
    assert_eq!(
        counters.frames_presented,
        before.scheduler.frames_presented + 1
    );
    assert_eq!(counters.frames_skipped, before.scheduler.frames_skipped);
}

#[test]
fn delayed_timing_from_a_submitted_view_survives_deferral_of_a_new_view() {
    use incular_platform::WindowOptions;
    use incular_runtime::{FirstFrameController, NativeFrameTiming};

    let size = Size::new(100., 100.);
    let bounds = Constraints::tight(size);
    let mut app = Application::new(move |_| Widget::box_(size, Color::WHITE)).unwrap();
    let old_view = app.primary_window();
    let now = Instant::now();
    let (_, submitted) = app
        .run_window_frame_at(old_view, bounds, now)
        .unwrap()
        .unwrap();
    app.note_presented(old_view, true);

    let startup = Rc::new(RefCell::new(None::<FirstFrameController>));
    let new_view = app
        .open_window_with(WindowOptions::new("deferred view"), {
            let startup = startup.clone();
            move |context| {
                if startup.borrow().is_none() {
                    let gate = context.first_frame_controller();
                    gate.defer_first_frame();
                    startup.replace(Some(gate));
                }
                Widget::box_(size, Color::BLACK)
            }
        })
        .unwrap()
        .id();
    let gate = startup.borrow().as_ref().unwrap().clone();
    assert!(!gate.send_frames_to_engine());
    assert!(
        app.run_window_frame_at(new_view, bounds, now)
            .unwrap()
            .is_none()
    );

    let callbacks = app.frame_timing_callbacks();
    let reports = Rc::new(RefCell::new(Vec::<FrameRecord>::new()));
    let stamps = Rc::new(RefCell::new(Vec::new()));
    let _report = callbacks.add({
        let reports = reports.clone();
        move |records| reports.borrow_mut().extend_from_slice(records)
    });
    let _timeline = callbacks.add_timeline({
        let stamps = stamps.clone();
        move |entry| stamps.borrow_mut().push(entry)
    });
    let render = RenderFrameMetrics {
        prepare_us: 11,
        ..Default::default()
    };
    app.note_render_metrics(old_view, render, None);
    app.report_native_frame_timings(&[NativeFrameTiming {
        frame_number: 31,
        vsync_start_us: 10,
        build_start_us: 20,
        build_finish_us: 30,
        raster_start_us: 40,
        raster_finish_us: 50,
    }]);
    assert_eq!(reports.borrow().len(), 1);
    assert_eq!(
        reports.borrow()[0].timings.cpu_total,
        submitted.timings.cpu_total + 11
    );
    assert_eq!(
        stamps
            .borrow()
            .iter()
            .map(|entry| entry.number)
            .collect::<Vec<_>>(),
        [31]
    );
    assert!(!gate.send_frames_to_engine());
    assert_eq!(
        app.window_diagnostics(old_view).unwrap().presented_frames,
        1
    );
    assert_eq!(
        app.window_diagnostics(new_view).unwrap().presented_frames,
        0
    );

    gate.allow_first_frame();
    assert!(
        app.run_window_frame_at(new_view, bounds, now)
            .unwrap()
            .is_some()
    );
    assert_eq!(reports.borrow().len(), 1);
    app.note_presented(new_view, true);
    app.note_render_metrics(new_view, RenderFrameMetrics::default(), None);
    assert_eq!(reports.borrow().len(), 2);
}
