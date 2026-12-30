//! Presentation through the compositor thread: frames settle in submission
//! order, the pipeline holds at most two of them, idle maintenance never
//! waits on a busy renderer, and a closed surface's queued frames are
//! discarded with its renderer dropped on the owning thread.
//!
//! Unconfigured headless renderers skip presentation. The queue-budget
//! test configures one so it actually renders and prepares glyph masks.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use incular_core::{Color, Size};
use incular_host::{COMPOSITOR_THREAD_ENV, Compositor, HostSurface, PresentOutcome};
use incular_platform::{PhysicalSize, WindowMetrics};
use incular_rendering::DisplayList;
use incular_runtime::Application;
use incular_wgpu::WgpuRenderer;
use incular_widgets::Widget;

const TIMEOUT: Duration = Duration::from_secs(20);

fn renderer(name: &str) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for {name}: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn application() -> Application {
    Application::new(|_| Widget::box_(Size::new(4., 4.), Color::WHITE)).unwrap()
}

fn metrics() -> WindowMetrics {
    WindowMetrics::new(PhysicalSize::new(4, 4), 1.)
}

/// A compositor whose wake callback reports each finished frame.
fn compositor() -> (Compositor, Receiver<()>) {
    let (woke, wakes) = mpsc::channel();
    let compositor = Compositor::new(move || {
        let _ = woke.send(());
    })
    .unwrap();
    (compositor, wakes)
}

fn next_completion(compositor: &mut Compositor, wakes: &Receiver<()>) -> incular_host::Completion {
    loop {
        if let Some(completion) = compositor.take_completion() {
            return completion;
        }
        wakes
            .recv_timeout(TIMEOUT)
            .expect("compositor finished a frame");
    }
}

#[test]
fn a_resize_wait_settles_the_frame_at_the_latest_requested_size() {
    let Some(mut gpu) = renderer("synchronous resize") else {
        return;
    };
    let mut application = application();
    let id = application.primary_window();
    let (mut compositor, wakes) = compositor();
    gpu.resize(metrics().physical_size);
    let mut surface = HostSurface::threaded(id, gpu, metrics(), &compositor);
    let target = PhysicalSize::new(12, 8);
    assert!(
        !surface
            .resize_on_present(PhysicalSize::new(0, 5), 1.)
            .redraw
    );
    assert!(
        surface
            .resize_on_present(PhysicalSize::new(6, 5), 1.)
            .redraw
    );
    assert!(surface.resize_on_present(target, 2.).redraw);
    assert!(!surface.resize_on_present(target, 2.).redraw);
    assert_eq!(surface.metrics(), WindowMetrics::new(target, 2.));
    // The GPU configures only the final size, with its first frame.
    assert_eq!(surface.renderer().physical_size(), metrics().physical_size);
    let list = DisplayList::default();
    assert!(matches!(
        surface.present(&mut application, list),
        PresentOutcome::Queued
    ));
    let completion = compositor
        .wait_for_completion(std::time::Instant::now() + TIMEOUT)
        .expect("the new frame was presented");
    assert!(surface.awaits(&completion));
    assert!(matches!(
        surface.settle(&mut application, completion),
        PresentOutcome::Presented { .. }
    ));
    assert_eq!(surface.frames_in_flight(), 0);
    assert_eq!(surface.renderer().physical_size(), target);
    assert_eq!(
        surface
            .renderer()
            .window_gpu_state()
            .presentation()
            .presented_frames,
        1
    );
    drop(surface);
    finish(compositor, wakes);
}

#[test]
fn an_armed_gate_holds_a_drawn_frame_until_its_size_applies() {
    let Some(gpu) = renderer("held resize") else {
        return;
    };
    let mut application = application();
    let (mut compositor, wakes) = compositor();
    let mut surface =
        HostSurface::threaded(application.primary_window(), gpu, metrics(), &compositor);
    let gate = surface.present_gate().expect("a threaded surface").clone();
    let _ = surface.resize_on_present(PhysicalSize::new(12, 8), 1.);
    gate.arm();
    let _ = surface.present(&mut application, DisplayList::default());
    assert!(gate.wait_until_holding(std::time::Instant::now() + TIMEOUT));
    assert!(compositor.take_completion().is_none());
    gate.open();
    let completion = compositor
        .wait_for_completion(std::time::Instant::now() + TIMEOUT)
        .expect("the held frame was presented");
    assert!(matches!(
        surface.settle(&mut application, completion),
        PresentOutcome::Presented { .. }
    ));
    drop(surface);
    finish(compositor, wakes);
}

#[test]
fn an_expired_resize_wait_leaves_completions_for_the_normal_drain() {
    use std::time::Instant;

    let (mut compositor, wakes) = compositor();
    let deadline = Instant::now() + Duration::from_millis(10);
    assert!(compositor.wait_for_completion(deadline).is_none());
    assert!(Instant::now() >= deadline);
    assert!(deadline.elapsed() < Duration::from_secs(2));
    let Some(gpu) = renderer("resize timeout") else {
        return;
    };
    let mut app = application();
    let mut surface = HostSurface::threaded(app.primary_window(), gpu, metrics(), &compositor);
    let _ = surface.present(&mut app, DisplayList::default());
    wakes.recv_timeout(TIMEOUT).unwrap();
    assert!(compositor.wait_for_completion(deadline).is_none());
    let completion = compositor.take_completion().unwrap();
    let _ = surface.settle(&mut app, completion);
    assert_eq!(surface.frames_in_flight(), 0);
    drop(surface);
    finish(compositor, wakes);
}

#[test]
fn queued_frames_settle_in_order_and_fill_a_two_frame_pipeline() {
    let Some(renderer) = renderer("pipeline") else {
        return;
    };
    let mut application = application();
    let id = application.primary_window();
    let (mut compositor, wakes) = compositor();
    let mut surface = HostSurface::threaded(id, renderer, metrics(), &compositor);

    assert!(surface.ready_for_frame());
    for queued in 1..=2 {
        let outcome = surface.present(&mut application, DisplayList::default());
        assert!(matches!(outcome, PresentOutcome::Queued));
        assert_eq!(surface.frames_in_flight(), queued);
    }
    assert!(
        !surface.ready_for_frame(),
        "a full pipeline holds the next frame back"
    );
    assert!(
        surface.idle_renderer().is_none(),
        "a window with frames in flight is not idle"
    );

    for remaining in [1, 0] {
        let completion = next_completion(&mut compositor, &wakes);
        assert_eq!(completion.window(), id);
        let outcome = surface.settle(&mut application, completion);
        assert!(
            !matches!(outcome, PresentOutcome::Queued),
            "settling yields the frame's outcome"
        );
        assert_eq!(surface.frames_in_flight(), remaining);
        assert!(surface.ready_for_frame());
    }
    assert!(surface.idle_renderer().is_some());
    assert!(compositor.take_completion().is_none());
    drop(surface);
    finish(compositor, wakes);
}

#[test]
fn an_inline_surface_settles_every_frame_immediately() {
    let Some(renderer) = renderer("inline") else {
        return;
    };
    let mut application = application();
    let id = application.primary_window();
    let mut surface = HostSurface::new(id, renderer, metrics());
    for _ in 0..3 {
        let outcome = surface.present(&mut application, DisplayList::default());
        assert!(!matches!(outcome, PresentOutcome::Queued));
        assert_eq!(surface.frames_in_flight(), 0);
        assert!(surface.ready_for_frame());
    }
}

#[test]
fn a_closed_surface_discards_its_queued_frames() {
    let (Some(first), Some(second)) = (renderer("open"), renderer("closed")) else {
        return;
    };
    let mut application = application();
    let id = application.primary_window();
    // The worker reports each frame and then waits for the test, so frames
    // can be queued behind it deterministically.
    let (entered, wake_entered) = mpsc::channel::<()>();
    let (release, released) = mpsc::channel::<()>();
    let released = std::sync::Mutex::new(released);
    let mut compositor = Compositor::new(move || {
        let _ = entered.send(());
        let _ = released.lock().unwrap().recv_timeout(TIMEOUT);
    })
    .unwrap();
    let mut open = HostSurface::threaded(id, first, metrics(), &compositor);
    let mut closed = HostSurface::threaded(id, second, metrics(), &compositor);

    let _ = open.present(&mut application, DisplayList::default());
    wake_entered
        .recv_timeout(TIMEOUT)
        .expect("the first frame finished");
    let _ = closed.present(&mut application, DisplayList::default());
    let _ = closed.present(&mut application, DisplayList::default());
    drop(closed);
    let _ = open.present(&mut application, DisplayList::default());
    let release_all = |release: &Sender<()>| {
        for _ in 0..4 {
            let _ = release.send(());
        }
    };
    release_all(&release);

    let mut settled = 0;
    while settled < 2 {
        match compositor.take_completion() {
            Some(completion) => {
                let _ = open.settle(&mut application, completion);
                settled += 1;
            }
            None => {
                let _ = wake_entered.recv_timeout(TIMEOUT);
            }
        }
    }
    assert_eq!(open.frames_in_flight(), 0);
    assert!(
        compositor.take_completion().is_none(),
        "the closed surface's frames were discarded, not rendered"
    );
    drop(open);
    finish(compositor, wake_entered);
}

#[test]
fn the_environment_variable_keeps_presentation_inline() {
    // Never mutate process-wide environ while driver or compositor
    // threads may still be reading it, even in a serial test harness.
    const PROBE: &str = "INCULAR_TEST_COMPOSITOR_PROBE";
    if let Ok(value) = std::env::var(PROBE) {
        let enabled = value == "1";
        for coalesced in [false, true] {
            let (send, events) = mpsc::channel();
            let wake = move || {
                let _ = send.send(());
            };
            let worker = if coalesced {
                Compositor::from_env_coalesced(wake)
            } else {
                Compositor::from_env(wake)
            };
            assert_eq!(worker.is_some(), enabled);
            if let Some(worker) = worker {
                finish(worker, events);
            }
        }
        println!("compositor probe finished");
        return;
    }
    for value in ["0", "1"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env(PROBE, value)
            .env(COMPOSITOR_THREAD_ENV, value)
            .output()
            .unwrap();
        assert!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("compositor probe finished"),
            "{output:?}"
        );
    }
}

/// Wait for callback destruction, not just the exit notification. This is a
/// test fence, never a UI-thread join in a production destructor.
fn finish(worker: Compositor, events: Receiver<()>) {
    drop(worker);
    loop {
        match events.recv_timeout(Duration::from_secs(2)) {
            Ok(()) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("worker failed to exit"),
        }
    }
}

/// One glyph just below the target, produced by real text layout.
fn ahead(letter: &'static str) -> DisplayList {
    use incular_config::{Constraints, TextDirection};
    use incular_core::{Offset, Transform};
    use incular_rendering::{PaintCommand, expand_pictures};
    use incular_runtime::Runtime;
    use incular_widgets::{Directionality, Text};

    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, Text::new(letter)).into()).unwrap();
    let (scene, _) = runtime
        .run_frame(Constraints::tight(Size::new(100., 40.)))
        .unwrap();
    let glyph = expand_pictures(scene.commands())
        .find(|command| matches!(command, PaintCommand::GlyphRun { .. }))
        .expect("text draws a glyph");
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(0., 100.)),
    });
    list.push(glyph.clone());
    list.push(PaintCommand::PopTransform);
    list
}

#[test]
fn compositor_yields_to_queued_frames_and_resumes_when_the_queue_drains() {
    use incular_core::time::Instant;
    let Some(mut gpu) = renderer("frame budget") else {
        return;
    };
    let size = PhysicalSize::new(100, 40);
    gpu.resize(size);
    let mut app = application();
    let id = app.primary_window();
    let (entered, wakes) = mpsc::channel::<()>();
    let (release, released) = mpsc::channel::<()>();
    let paused = std::cell::Cell::new(true);
    // Block only the first wake so both test frames are queued together.
    let mut compositor = Compositor::new(move || {
        let _ = entered.send(());
        if paused.replace(false) {
            let _ = released.recv_timeout(TIMEOUT);
        }
    })
    .unwrap();
    let mut surface = HostSurface::threaded(id, gpu, WindowMetrics::new(size, 1.), &compositor);
    let late = Instant::now() - Duration::from_secs(1);
    assert!(matches!(
        surface.present_at(&mut app, ahead("A"), late),
        PresentOutcome::Queued
    ));
    wakes.recv_timeout(TIMEOUT).unwrap();
    let first = compositor.take_completion().unwrap();
    assert!(matches!(
        surface.settle(&mut app, first),
        PresentOutcome::Presented { .. }
    ));
    assert_eq!(surface.renderer().counters().glyphs_prefetched, 0);

    let last = ahead("C");
    for list in [ahead("B"), last.clone()] {
        assert!(matches!(
            surface.present(&mut app, list),
            PresentOutcome::Queued
        ));
    }
    release.send(()).unwrap();
    for _ in 0..2 {
        let result = next_completion(&mut compositor, &wakes);
        assert!(matches!(
            surface.settle(&mut app, result),
            PresentOutcome::Presented { .. }
        ));
    }
    let mut renderer = surface.renderer();
    assert_eq!(renderer.counters().glyph_runs_culled, 3);
    // Both frames may be late on a slow host. Give only C another,
    // unpaced turn. If B speculated we would see two masks, not one.
    renderer.render(&last, 1.).unwrap();
    assert_eq!(renderer.counters().glyphs_prefetched, 1);
    drop(renderer);
    drop(surface);
    finish(compositor, wakes);
}

/// Hold the UI out of the drain until the worker has finished every job.
/// A weak marker on the unconfigured last surface's display list acts as
/// a fence: its job drops only after publishing the completion and wake.
fn wake_bursts(coalesced: bool) -> Option<usize> {
    use std::sync::Arc;
    use std::time::Instant;

    use incular_platform::WindowOptions;
    use incular_rendering::{ClipCoverage, FillRule, PaintCommand, Path};

    let mut app = application();
    let (send, events) = mpsc::channel();
    let notify = move || {
        let _ = send.send(());
    };
    let mut compositor = if coalesced {
        Compositor::from_env_coalesced(notify)?
    } else {
        Compositor::new(notify).unwrap()
    };
    let gpu = renderer("completion bursts")?;
    let shared = gpu.shared_context();
    let mut surfaces = Vec::new();
    for i in 0..4 {
        let id = app
            .open_window(
                WindowOptions::default(),
                Widget::box_(Size::new(4., 4.), Color::WHITE),
            )
            .unwrap()
            .id();
        let mut gpu =
            pollster::block_on(WgpuRenderer::new_headless_with_shared(shared.clone())).unwrap();
        if i != 3 {
            gpu.resize(PhysicalSize::new(4, 4));
        }
        surfaces.push(HostSurface::threaded(id, gpu, metrics(), &compositor));
    }

    let mut posts = 0;
    for _ in 0..8 {
        let marker = Arc::new(Path::builder().build());
        let retired = Arc::downgrade(&marker);
        for round in 0..2 {
            for (i, surface) in surfaces.iter_mut().enumerate() {
                let mut list = DisplayList::default();
                if i == 3 && round == 1 {
                    list.push(PaintCommand::PushClipPath {
                        path: marker.clone(),
                        fill_rule: FillRule::NonZero,
                        coverage: ClipCoverage::HardEdge,
                        isolation: None,
                    });
                    list.push(PaintCommand::PopClip);
                }
                assert!(matches!(
                    surface.present(&mut app, list),
                    PresentOutcome::Queued
                ));
            }
        }
        drop(marker);
        events.recv_timeout(TIMEOUT).unwrap();
        let start = Instant::now();
        while retired.upgrade().is_some() {
            assert!(start.elapsed() < TIMEOUT, "worker did not finish the burst");
            std::thread::yield_now();
        }
        posts += 1 + events.try_iter().count();
        // Same drain-to-empty contract as the desktop event loop.
        let mut settled = 0;
        while let Some(completion) = compositor.take_completion() {
            let surface = &mut surfaces[settled % 4];
            assert_eq!(completion.window(), surface.id());
            let outcome = surface.settle(&mut app, completion);
            if settled % 4 != 3 {
                assert!(matches!(
                    outcome,
                    PresentOutcome::Presented { .. } | PresentOutcome::Unchanged
                ));
            }
            settled += 1;
        }
        assert_eq!(settled, 8);
        assert!(surfaces.iter().all(|s| s.frames_in_flight() == 0));
    }
    drop(surfaces);
    finish(compositor, events);
    Some(posts)
}

#[test]
fn desktop_wakes_once_per_burst_and_rearms_after_each_ordered_drain() {
    let Some(legacy) = wake_bursts(false) else {
        return;
    };
    let Some(batched) = wake_bursts(true) else {
        return;
    };
    eprintln!(
        "64 ordered completions across four windows: {legacy} ordinary wakes, {batched} desktop wakes"
    );
    assert_eq!(legacy, 64);
    assert_eq!(batched, 8);
}

#[test]
fn draining_during_a_wake_and_refilling_the_pipeline_never_strands_a_frame() {
    let Some(gpu) = renderer("wake handshake") else {
        return;
    };
    let mut app = application();
    let (post, events) = mpsc::channel();
    let (release, paused) = mpsc::channel();
    let first = std::cell::Cell::new(true);
    let Some(mut compositor) = Compositor::from_env_coalesced(move || {
        let _ = post.send(());
        if first.replace(false) {
            let _ = paused.recv_timeout(TIMEOUT);
        }
    }) else {
        return;
    };
    let mut surface = HostSurface::threaded(app.primary_window(), gpu, metrics(), &compositor);
    let submit = |surface: &mut HostSurface, app: &mut Application| {
        assert!(matches!(
            surface.present(app, DisplayList::default()),
            PresentOutcome::Queued
        ));
    };
    submit(&mut surface, &mut app);
    events.recv_timeout(TIMEOUT).unwrap();
    // The notification callback is still running. No lock held across it
    // may prevent us from settling or scheduling the very next frame.
    let first = compositor.take_completion().unwrap();
    surface.settle(&mut app, first);
    assert!(compositor.take_completion().is_none());
    submit(&mut surface, &mut app);
    submit(&mut surface, &mut app);
    release.send(()).unwrap();

    // Refill while draining so the producer repeatedly races the empty
    // read and rearm. The only way off a sleep is the actual wake channel.
    let mut submitted = 2;
    let mut settled = 0;
    while settled < 1024 {
        events
            .recv_timeout(TIMEOUT)
            .expect("completion left asleep");
        while let Some(completion) = compositor.take_completion() {
            surface.settle(&mut app, completion);
            settled += 1;
            if submitted < 1024 {
                submit(&mut surface, &mut app);
                submitted += 1;
            }
        }
    }
    assert_eq!(settled, submitted);
    assert!(surface.idle_renderer().is_some());
    drop(surface);
    finish(compositor, events);
}

#[test]
fn a_dropped_completion_receiver_still_gets_the_workers_exit_wake() {
    let Some(gpu) = renderer("shutdown") else {
        return;
    };
    let mut app = application();
    let (post, events) = mpsc::channel();
    let Some(compositor) = Compositor::from_env_coalesced(move || {
        let _ = post.send(());
    }) else {
        return;
    };
    let mut surface = HostSurface::threaded(app.primary_window(), gpu, metrics(), &compositor);
    assert!(matches!(
        surface.present(&mut app, DisplayList::default()),
        PresentOutcome::Queued
    ));
    events.recv_timeout(TIMEOUT).unwrap();
    // Deliberately leave the first completion pending. The second job
    // finds its receiver gone. Exit must wake independently of the gate,
    // even though this surface still holds a live submission handle.
    drop(compositor);
    assert!(matches!(
        surface.present(&mut app, DisplayList::default()),
        PresentOutcome::Queued
    ));
    events
        .recv_timeout(TIMEOUT)
        .expect("missing worker exit wake");
    assert_eq!(
        events.recv_timeout(TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

mod autonomous {
    use super::*;
    use incular_core::{Offset, Rect, Transform, time::Instant};
    use incular_rendering::{LayerTree, PaintCommand, SlotCurve, SlotTiming};
    use incular_wgpu::FrameOutcome;

    fn timed(fade: bool, timing: SlotTiming) -> DisplayList {
        timed_scene(fade, timing, false)
    }

    fn timed_scene(fade: bool, timing: SlotTiming, layer_image: bool) -> DisplayList {
        let mut tree = LayerTree::new();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(2., 4.));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::rgba(235, 20, 10, 255),
        });
        if layer_image {
            let mut source = LayerTree::new();
            let root = source.create_transform(Transform::IDENTITY);
            let picture = source.create_picture(list, bounds);
            source.set_children(root, vec![picture]);
            source.set_root(root);
            let image = source
                .record_offset_layer_for_image(root, bounds, 1.)
                .unwrap();
            list = DisplayList::new();
            list.push(PaintCommand::LayerImage {
                image: std::sync::Arc::new(image),
                destination: bounds,
            });
        }
        let picture = tree.create_picture(list, bounds);
        let layer = if fade {
            tree.create_opacity(0.2)
        } else {
            tree.create_transform(Transform::IDENTITY)
        };
        tree.set_children(layer, vec![picture]);
        tree.set_root(layer);
        let _ = tree.flatten();
        if fade {
            assert!(tree.animate_opacity(layer, 0.8, timing));
        } else {
            assert!(tree.animate_transform(
                layer,
                Transform::translation(Offset::new(2., 0.)),
                timing
            ));
        }
        let scene = tree.flatten();
        assert!(scene.revision().is_some());
        assert_eq!(
            scene.slot_table().unwrap().animations_end(),
            Some(timing.end())
        );
        scene
    }

    fn frames(surface: &HostSurface) -> u64 {
        surface
            .renderer()
            .window_gpu_state()
            .presentation()
            .presented_frames
    }

    fn wait_until(target: Instant) {
        std::thread::sleep(target.saturating_duration_since(Instant::now()));
    }

    fn capture(gpu: &mut WgpuRenderer, scene: &DisplayList) -> Vec<u8> {
        gpu.request_capture();
        assert!(matches!(
            gpu.render(scene, 1.),
            Ok(FrameOutcome::Presented(_))
        ));
        gpu.take_capture().unwrap().unwrap().rgba8
    }

    #[test]
    fn two_windows_keep_presenting_while_the_ui_does_not_drain() {
        let Some(mut first) = renderer("independent animation clocks") else {
            return;
        };
        let mut second = pollster::block_on(WgpuRenderer::new_headless_with_shared(
            first.shared_context(),
        ))
        .unwrap();
        let mut app = application();
        let second_id = app
            .open_window(
                incular_platform::WindowOptions::default(),
                Widget::box_(Size::new(4., 4.), Color::WHITE),
            )
            .unwrap()
            .id();
        let (send, events) = mpsc::channel();
        let Some(mut worker) = Compositor::from_env_coalesced(move || {
            let _ = send.send(());
        }) else {
            return;
        };
        // Warm pipelines before measuring the UI gap.
        for (gpu, fade) in [(&mut first, false), (&mut second, true)] {
            gpu.resize(metrics().physical_size);
            let _ = capture(
                gpu,
                &timed(fade, SlotTiming::linear(Instant::now(), TIMEOUT)),
            );
        }
        let mut surfaces = [
            HostSurface::threaded(app.primary_window(), first, metrics(), &worker),
            HostSurface::threaded(second_id, second, metrics(), &worker),
        ];
        let start = Instant::now() + Duration::from_millis(80);
        let timing = SlotTiming {
            start,
            duration: Duration::from_millis(1250),
            curve: SlotCurve::Cubic {
                x1: 0.25,
                y1: 0.1,
                x2: 0.25,
                y2: 1.,
            },
        };
        let scenes = [timed(false, timing), timed(true, timing)];
        for (surface, scene) in surfaces.iter_mut().zip(&scenes) {
            surface.request_capture();
            assert!(matches!(
                surface.present(&mut app, scene.clone()),
                PresentOutcome::Queued
            ));
        }
        // No UI polling, redraw, submission or settlement through the end.
        wait_until(timing.end() + Duration::from_millis(250));
        let counts = surfaces.each_ref().map(|surface| frames(surface) - 1);
        eprintln!(
            "One submission/window, 1250 ms motion, UI drain blocked: {counts:?} presentations"
        );
        for (surface, scene) in surfaces.iter().zip(&scenes) {
            assert_eq!(surface.frames_in_flight(), 1);
            assert!(
                surface.renderer().take_capture().is_none(),
                "the submitted capture belongs to its completion"
            );
            assert!(
                matches!(
                    surface.renderer().render(scene, 1.),
                    Ok(FrameOutcome::Unchanged)
                ),
                "endpoint already presented"
            );
        }
        assert!(counts.iter().all(|count| (3..=76).contains(count)));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(
            counts,
            surfaces.each_ref().map(|surface| frames(surface) - 1)
        );
        assert_eq!(events.try_iter().count(), 1);
        for surface in &mut surfaces {
            let completion = worker.take_completion().unwrap();
            assert_eq!(completion.window(), surface.id());
            assert!(matches!(
                surface.settle(&mut app, completion),
                PresentOutcome::Presented { .. }
            ));
            assert_eq!(surface.frames_in_flight(), 0);
        }
        assert!(worker.take_completion().is_none());
        drop(surfaces);
        finish(worker, events);
    }

    #[test]
    fn delayed_endpoint_matches_inline_pixels_even_after_pressure() {
        let Some(mut gpu) = renderer("delayed endpoint") else {
            return;
        };
        gpu.resize(metrics().physical_size);
        let mut app = application();
        let (mut worker, wakes) = compositor();
        let mut surface = HostSurface::threaded(app.primary_window(), gpu, metrics(), &worker);
        for fade in [false, true] {
            // Compile the paths before starting the delayed jump.
            let _ = capture(
                &mut surface.renderer(),
                &timed(fade, SlotTiming::linear(Instant::now(), TIMEOUT)),
            );
            let mut delay = Duration::from_millis(650);
            let (scene, before, first) = loop {
                let before = frames(&surface);
                let start = Instant::now() + delay;
                let scene = timed(fade, SlotTiming::linear(start, Duration::ZERO));
                let slots = scene.slot_table().unwrap();
                assert_eq!(
                    slots.next_animation_tick(Instant::now(), Duration::from_millis(10)),
                    Some(start)
                );
                assert_eq!(
                    slots.next_animation_tick(start, Duration::from_millis(10)),
                    None
                );
                let _ = surface.present(&mut app, scene.clone());
                // Wait for the completion itself. Its wake can stay behind
                // when polling already found the completion, and would end
                // the next wait before that frame was drawn.
                let first = next_completion(&mut worker, &wakes);
                let mut gpu = surface.renderer();
                // The worker needs this lock to draw, so the count tells
                // whether the endpoint is still to come.
                if gpu.window_gpu_state().presentation().presented_frames == before + 1 {
                    let shared = gpu.shared_context();
                    assert!(shared.trim_memory_pressure([&mut *gpu]));
                    // Tap the next actual worker draw, not a newly submitted
                    // UI capture. It must be the sole delayed endpoint.
                    gpu.request_capture();
                    break (scene, before, first);
                }
                drop(gpu);
                // The host took longer than the delay to get here.
                let _ = surface.settle(&mut app, first);
                delay *= 4;
                assert!(delay < TIMEOUT, "the first frame never beats its endpoint");
            };
            // An application screenshot requested now must survive the
            // intervening autonomous tick and force the next UI frame.
            surface.request_capture();
            let armed = Instant::now();
            while frames(&surface) - before < 2 {
                assert!(armed.elapsed() < TIMEOUT, "the endpoint was never drawn");
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(80));
            assert_eq!(frames(&surface) - before, 2);
            let pixels = surface.renderer().take_capture().unwrap().unwrap().rgba8;
            let expected = capture(&mut surface.renderer(), &scene);
            assert_eq!(pixels, expected);
            assert_ne!(&pixels[..4], &pixels[12..16], "a visible half-window");
            assert!(matches!(
                surface.settle(&mut app, first),
                PresentOutcome::Presented { .. }
            ));
            assert!(worker.take_completion().is_none());
            for capture_due in [true, false] {
                let _ = surface.present(&mut app, scene.clone());
                let outcome = surface.settle(&mut app, next_completion(&mut worker, &wakes));
                if capture_due {
                    assert!(matches!(outcome, PresentOutcome::Presented { .. }));
                } else {
                    assert!(matches!(outcome, PresentOutcome::Unchanged));
                }
            }
        }
        drop(surface);
        finish(worker, wakes);
    }

    #[test]
    fn replacement_suspension_resize_and_shutdown_revoke_old_deadlines() {
        let Some(mut gpu) = renderer("cancel animation") else {
            return;
        };
        gpu.resize(metrics().physical_size);
        let mut app = application();
        let (mut worker, wakes) = compositor();
        let mut surface = HostSurface::threaded(app.primary_window(), gpu, metrics(), &worker);
        for case in 0..4 {
            let timing = SlotTiming::linear(Instant::now(), TIMEOUT);
            let _ = surface.present(&mut app, timed(false, timing));
            let completion = next_completion(&mut worker, &wakes);
            let _ = surface.settle(&mut app, completion);
            match case {
                0 => {
                    let _ = surface.present(&mut app, DisplayList::new());
                    let _ = surface.settle(&mut app, next_completion(&mut worker, &wakes));
                }
                1 => surface.suspend_animations(true),
                2 => surface.suspend_animations(false), // submitted while hidden
                _ => assert!(surface.resize(metrics().physical_size, 2.).metrics_changed),
            }
            let count = frames(&surface);
            std::thread::sleep(Duration::from_millis(70));
            assert_eq!(frames(&surface), count, "case {case}");
            assert!(worker.take_completion().is_none());
        }
        let _ = surface.present(
            &mut app,
            timed(true, SlotTiming::linear(Instant::now() + TIMEOUT, TIMEOUT)),
        );
        let _ = surface.settle(&mut app, next_completion(&mut worker, &wakes));
        let _ = wakes.try_iter().count();
        drop(surface);
        finish(worker, wakes);
    }

    #[test]
    fn external_layer_images_and_inline_hosts_need_explicit_submissions() {
        let Some(mut gpu) = renderer("UI-owned scene") else {
            return;
        };
        gpu.resize(metrics().physical_size);
        let mut app = application();
        let (mut worker, events) = compositor();
        let mut other =
            pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context()))
                .unwrap();
        other.resize(metrics().physical_size);
        let mut inline = HostSurface::new(app.primary_window(), other, metrics());
        let mut threaded = HostSurface::threaded(app.primary_window(), gpu, metrics(), &worker);
        let timing = SlotTiming::linear(Instant::now(), TIMEOUT);
        let scene = timed_scene(false, timing, true);
        assert!(scene.has_layer_images());
        let _ = threaded.present(&mut app, scene);
        let _ = threaded.settle(&mut app, next_completion(&mut worker, &events));
        let _ = inline.present(&mut app, timed(false, timing));
        std::thread::sleep(Duration::from_millis(70));
        assert_eq!((frames(&threaded), frames(&inline)), (1, 1));
        drop(threaded);
        finish(worker, events);
    }

    #[test]
    fn closing_during_a_blocked_wake_does_not_join_the_callback() {
        let Some(mut gpu) = renderer("blocked callback") else {
            return;
        };
        gpu.resize(metrics().physical_size);
        let mut app = application();
        let (post, events) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let first = std::cell::Cell::new(true);
        let worker = Compositor::new(move || {
            let _ = post.send(());
            if first.replace(false) {
                let _ = blocked.recv_timeout(TIMEOUT);
            }
        })
        .unwrap();
        let mut surface = HostSurface::threaded(app.primary_window(), gpu, metrics(), &worker);
        let _ = surface.present(
            &mut app,
            timed(false, SlotTiming::linear(Instant::now(), TIMEOUT)),
        );
        events.recv_timeout(TIMEOUT).unwrap();
        // No draining, and no further UI activity until shutdown.
        drop(surface);
        drop(worker);
        release
            .send(())
            .expect("drop did not wait for the callback");
        events.recv_timeout(TIMEOUT).expect("worker exit wake");
        assert_eq!(
            events.recv_timeout(TIMEOUT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn unavailable_replay_parks_without_stealing_ui_bookkeeping() {
        let Some(mut gpu) = renderer("unconfigured replay") else {
            return;
        };
        gpu.resize(metrics().physical_size);
        let mut app = application();
        let (mut worker, wakes) = compositor();
        let mut surface = HostSurface::threaded(app.primary_window(), gpu, metrics(), &worker);
        let _ = surface.present(
            &mut app,
            timed(true, SlotTiming::linear(Instant::now(), TIMEOUT)),
        );
        let _ = surface.settle(&mut app, next_completion(&mut worker, &wakes));
        // Simulate a surface becoming unavailable beneath the host.
        surface.renderer().resize(PhysicalSize::new(0, 0));
        let failure = next_completion(&mut worker, &wakes);
        assert!(failure.is_replay_failure());
        assert!(matches!(
            surface.settle(&mut app, failure),
            PresentOutcome::Skipped
        ));
        assert!(!surface.retry().attempt_due(Instant::now() + TIMEOUT));
        assert_eq!(surface.frames_in_flight(), 0);
        std::thread::sleep(Duration::from_millis(70));
        assert!(worker.take_completion().is_none());
        assert!(surface.resize(metrics().physical_size, 1.).redraw);
        assert!(surface.retry().attempt_due(Instant::now()));
        drop(surface);
        finish(worker, wakes);
    }
}

#[test]
fn input_in_another_window_yields_before_a_scene_is_submitted() {
    use incular_core::time::Instant;
    use incular_platform::WindowOptions;
    let Some(mut gpu) = renderer("interrupted frame") else {
        return;
    };
    let size = PhysicalSize::new(100, 40);
    gpu.resize(size);
    let shared = gpu.shared_context();
    let other = pollster::block_on(WgpuRenderer::new_headless_with_shared(shared)).unwrap();
    let mut app = application();
    let id = app.primary_window();
    let second = app
        .open_window(
            WindowOptions::default(),
            Widget::box_(Size::new(4., 4.), Color::WHITE),
        )
        .unwrap()
        .id();
    let (entered, wakes) = mpsc::channel::<()>();
    let (release, released) = mpsc::channel::<()>();
    let paused = std::cell::Cell::new(true);
    let mut compositor = Compositor::new(move || {
        let _ = entered.send(());
        if paused.replace(false) {
            let _ = released.recv_timeout(TIMEOUT);
        }
    })
    .unwrap();
    let mut surface = HostSurface::threaded(id, gpu, WindowMetrics::new(size, 1.), &compositor);
    let mut sibling = HostSurface::threaded(second, other, metrics(), &compositor);
    let late = Instant::now() - Duration::from_secs(1);
    let a = ahead("A");
    let b = ahead("B");
    let c = ahead("C");
    assert!(matches!(
        surface.present_at(&mut app, a, late),
        PresentOutcome::Queued
    ));
    wakes.recv_timeout(TIMEOUT).unwrap();
    let first = compositor.take_completion().unwrap();
    assert!(matches!(
        surface.settle(&mut app, first),
        PresentOutcome::Presented { .. }
    ));
    assert!(matches!(
        surface.present(&mut app, b),
        PresentOutcome::Queued
    ));
    // No visible job follows B. Input alone invalidates its optional tail.
    sibling.note_input_at(Instant::now());
    release.send(()).unwrap();
    wakes.recv_timeout(TIMEOUT).unwrap();
    let second = compositor.take_completion().unwrap();
    assert!(matches!(
        surface.settle(&mut app, second),
        PresentOutcome::Presented { .. }
    ));
    assert_eq!(surface.renderer().counters().glyphs_prefetched, 0);
    assert_eq!(sibling.frames_in_flight(), 0);
    assert!(compositor.take_completion().is_none());
    assert!(wakes.try_recv().is_err());

    // No end-input notification and no synthetic extra wake needed.
    // Retry only on actual submissions if a slow test host missed a deadline.
    for _ in 0..8 {
        assert!(matches!(
            surface.present(&mut app, c.clone()),
            PresentOutcome::Queued
        ));
        let completion = next_completion(&mut compositor, &wakes);
        let outcome = surface.settle(&mut app, completion);
        assert!(matches!(
            outcome,
            PresentOutcome::Presented { .. } | PresentOutcome::Unchanged
        ));
        if surface.renderer().counters().glyphs_prefetched != 0 {
            break;
        }
    }
    let masks = surface.renderer().counters().glyphs_prefetched;
    assert_eq!(masks, 1);
    eprintln!("cross-window input: 0 speculative masks, next spare frame: {masks}");
}

#[test]
fn inline_input_burst_and_capture_do_not_delay_visible_work() {
    use incular_core::time::Instant;
    let Some(mut gpu) = renderer("inline budget") else {
        return;
    };
    let size = PhysicalSize::new(100, 40);
    gpu.resize(size);
    let mut app = application();
    let mut surface = HostSurface::new(app.primary_window(), gpu, WindowMetrics::new(size, 1.));
    surface.set_refresh_rate_millihertz(Some(120_000));
    surface.note_input_at(Instant::now() - Duration::from_secs(1));
    surface.note_input_at(Instant::now());
    assert!(matches!(
        surface.present(&mut app, ahead("A")),
        PresentOutcome::Presented { .. }
    ));
    surface.request_capture();
    assert!(matches!(
        surface.present(&mut app, ahead("B")),
        PresentOutcome::Presented { .. }
    ));
    let counts = surface.renderer().counters();
    assert_eq!(counts.glyph_runs_culled, 2);
    assert_eq!(counts.glyphs_prefetched, 0);
    assert!(surface.ready_for_frame());
}
