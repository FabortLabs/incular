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
}

#[test]
fn the_environment_variable_keeps_presentation_inline() {
    // SAFETY: this test binary runs tests on one thread (.cargo/config.toml),
    // and no other test reads the variable.
    unsafe { std::env::set_var(COMPOSITOR_THREAD_ENV, "0") };
    assert!(Compositor::from_env(|| {}).is_none());
    assert!(Compositor::from_env_coalesced(|| {}).is_none());
    // SAFETY: as above.
    unsafe { std::env::set_var(COMPOSITOR_THREAD_ENV, "1") };
    assert!(Compositor::from_env(|| {}).is_some());
    // SAFETY: as above.
    unsafe { std::env::remove_var(COMPOSITOR_THREAD_ENV) };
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
