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

    // Synthetic future starts remove clock speed from the queue assertion.
    let start = Instant::now() + TIMEOUT;
    for letter in ["B", "C"] {
        assert!(matches!(
            surface.present_at(&mut app, ahead(letter), start),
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
    let counts = surface.renderer().counters();
    assert_eq!(counts.glyph_runs_culled, 3);
    assert_eq!(
        counts.glyphs_prefetched, 1,
        "only the final frame had spare time"
    );
}
