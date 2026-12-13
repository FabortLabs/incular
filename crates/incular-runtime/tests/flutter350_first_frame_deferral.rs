//! Retained startup builds continue while first native frame delivery is held.
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use incular_accessibility::MobileAccessibilityProjection;
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_platform::{WindowId, WindowOptions};
use incular_runtime::{Application, FirstFrameController, RuntimeWake, Signal};
use incular_widgets::{Directionality, Row, Semantics, Text, TextDirection, Widget};

const LOADING: &str = "Loading...";
const READY: &str = "Actual Content";
type Sender = tokio::sync::oneshot::Sender<()>;

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

struct Startup {
    app: Application,
    gate: FirstFrameController,
    ready: Vec<Signal<bool>>,
    finish: Vec<Sender>,
    now: Instant,
}

impl Startup {
    fn new(count: usize) -> Self {
        let mut finish = Vec::new();
        let mut receivers = Vec::new();
        for _ in 0..count {
            let (tx, rx) = tokio::sync::oneshot::channel();
            finish.push(tx);
            receivers.push(rx);
        }
        let ready: Vec<_> = (0..count).map(|_| Signal::new(false)).collect();
        let mut pending = Some(receivers);
        let slot = Rc::new(RefCell::new(None));
        let app = Application::new({
            let slot = slot.clone();
            let ready = ready.clone();
            move |context| {
                if let Some(receivers) = pending.take() {
                    let gate = context.first_frame_controller();
                    assert!(gate.send_frames_to_engine());
                    for (receiver, ready) in receivers.into_iter().zip(&ready) {
                        gate.defer_first_frame();
                        let gate = gate.clone();
                        let ready = ready.clone();
                        context.spawn_into(receiver, move |result, _runtime| {
                            result.unwrap().unwrap();
                            ready.set(true);
                            gate.allow_first_frame();
                        });
                    }
                    *slot.borrow_mut() = Some(gate);
                }
                Directionality::new(
                    TextDirection::Ltr,
                    Row::new(ready.iter().map(|loaded| {
                        let label = if loaded.get() { READY } else { LOADING };
                        Semantics::new(Text::new(label))
                            .container(true)
                            .exclude_semantics(true)
                            .label(label)
                    })),
                )
                .into()
            }
        })
        .unwrap();
        let gate = slot.borrow_mut().take().unwrap();
        Self {
            app,
            gate,
            ready,
            finish,
            now: Instant::now(),
        }
    }

    fn window(&self) -> WindowId {
        self.app.primary_window()
    }

    fn frame(&mut self) -> bool {
        self.now += Duration::from_millis(16);
        self.app
            .run_window_frame_at(self.window(), bounds(), self.now)
            .unwrap()
            .is_some()
    }

    fn await_completions(&mut self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.ready.iter().filter(|loaded| loaded.get()).count() < count {
            assert!(Instant::now() < deadline, "startup completion timed out");
            self.app.process_runtime_work();
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn assert_labels(&self, loading: usize, ready: usize) {
        let dump = self.app.debug_dump_semantics();
        for (label, count) in [(LOADING, loading), (READY, ready)] {
            let field = format!("label=Some({label:?})");
            assert_eq!(dump.matches(&field).count(), count, "{dump}");
        }
    }
}

#[test]
fn one_loader_keeps_layout_alive_but_withholds_native_delivery() {
    let mut start = Startup::new(1);
    let mut projection = MobileAccessibilityProjection::new();
    assert!(!start.gate.send_frames_to_engine());
    assert!(!start.frame());
    start.assert_labels(1, 0);
    assert!(
        start
            .app
            .sync_semantics_projection(start.window(), &mut projection)
            .is_none()
    );
    assert!(!start.frame());
    start.assert_labels(1, 0);
    assert!(!start.ready[0].get());

    start.finish.pop().unwrap().send(()).unwrap();
    start.await_completions(1);
    assert!(start.gate.send_frames_to_engine());
    assert!(start.app.frame_requested(start.window()));
    assert!(
        start
            .app
            .sync_semantics_projection(start.window(), &mut projection)
            .is_none()
    );
    assert!(start.frame());
    start.assert_labels(0, 1);
    let update = start
        .app
        .sync_semantics_projection(start.window(), &mut projection)
        .expect("first scene and native semantics can now publish");
    assert!(
        update
            .nodes
            .iter()
            .any(|node| node.semantic.label.as_deref() == Some(READY))
    );
    assert!(
        !update
            .nodes
            .iter()
            .any(|node| node.semantic.label.as_deref() == Some(LOADING))
    );
}

#[test]
fn two_widgets_can_independently_hold_one_windows_first_frame() {
    let mut start = Startup::new(2);
    assert!(!start.frame());
    start.assert_labels(2, 0);
    for finish in std::mem::take(&mut start.finish) {
        finish.send(()).unwrap();
    }
    start.await_completions(2);
    assert!(start.frame());
    assert!(start.gate.send_frames_to_engine());
    start.assert_labels(0, 2);
}

#[derive(Default)]
struct Wakes(AtomicUsize);
impl RuntimeWake for Wakes {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn releasing_one_deferral_wakes_the_pipeline_without_publishing_or_blocking_other_windows() {
    let mut start = Startup::new(2);
    assert!(!start.frame());
    let other = start
        .app
        .open_window(
            WindowOptions::default(),
            Widget::box_(Size::new(30., 30.), Color::WHITE),
        )
        .unwrap()
        .id();
    assert!(
        start
            .app
            .run_window_frame_at(other, bounds(), start.now)
            .unwrap()
            .is_some()
    );
    let wake = Arc::new(Wakes::default());
    start.app.set_wake_handler(wake.clone());
    start.gate.defer_first_frame();
    start.gate.allow_first_frame();
    assert!(wake.0.load(Ordering::Relaxed) > 0);
    assert!(start.app.frame_requested(start.window()));

    start.finish.pop().unwrap().send(()).unwrap();
    start.await_completions(1);
    assert!(!start.gate.send_frames_to_engine());
    assert!(!start.frame());
    start.assert_labels(1, 1);

    start.finish.pop().unwrap().send(()).unwrap();
    start.await_completions(2);
    assert!(start.frame());
    start.gate.defer_first_frame();
    assert!(start.gate.send_frames_to_engine());
    assert!(start.frame());
    start.gate.allow_first_frame();
    assert!(!start.app.frame_requested(start.window()));
}

#[test]
fn a_deferred_scene_is_not_counted_as_presented_until_the_host_reports_success() {
    let mut start = Startup::new(1);
    let window = start.window();
    let presented = |app: &Application| app.window_diagnostics(window).unwrap().presented_frames;
    assert_eq!(presented(&start.app), 0);

    assert!(!start.frame());
    start.app.note_presented(window, false);
    assert_eq!(presented(&start.app), 0);

    start.finish.pop().unwrap().send(()).unwrap();
    start.await_completions(1);
    assert!(start.frame(), "the released scene reaches the host");
    assert_eq!(
        presented(&start.app),
        0,
        "producing a scene is not a host acknowledgment"
    );

    start.app.note_presented(window, false);
    assert_eq!(
        presented(&start.app),
        0,
        "an unsuccessful host attempt is not a presentation"
    );
    start.app.note_presented(window, true);
    assert_eq!(presented(&start.app), 1);
    start.assert_labels(0, 1);
}
