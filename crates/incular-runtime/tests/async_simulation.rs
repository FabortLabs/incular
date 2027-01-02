use incular_core::{Code, KeyState, KeyboardEvent, Modifiers, Size};
use incular_runtime::{Application, RuntimeWake, Screenshot, SimulationError};
use incular_widgets::internal::ActionSurface;
use incular_widgets::{Directionality, FocusNode, KeyboardListener, Text, TextDirection};
use std::{
    cell::{Cell, RefCell},
    future::Future,
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Waker},
    time::Duration,
};

fn poll<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}
fn ready<T: std::fmt::Debug>(value: Poll<T>) -> T {
    match value {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("expected completion"),
    }
}
fn button() -> (Application, Rc<Cell<u32>>) {
    let hits = Rc::new(Cell::new(0));
    let app = Application::new({
        let hits = hits.clone();
        move |_| {
            Directionality::new(
                TextDirection::Ltr,
                ActionSurface::new("Press me")
                    .size(Size::new(120., 40.))
                    .on_press({
                        let hits = hits.clone();
                        move || hits.set(hits.get() + 1)
                    }),
            )
            .into()
        }
    })
    .unwrap();
    (app, hits)
}
fn plain() -> Application {
    Application::new(|_| Text::new("frame").text_direction(TextDirection::Ltr).into()).unwrap()
}
fn shot(value: u8) -> Screenshot {
    Screenshot::from_rgba8(1, 1, vec![value, 0, 0, 255]).unwrap()
}

#[test]
fn async_click_dispatches_real_input_and_cancelled_queue_does_not_click() {
    let (mut app, hits) = button();
    let sim = app.async_simulation();
    let mut withdrawn = Box::pin(sim.click("Press me"));
    assert!(poll(withdrawn.as_mut()).is_pending());
    drop(withdrawn);
    app.process_simulation_requests();
    assert_eq!(hits.get(), 0);
    let mut click = Box::pin(sim.click("Press me"));
    assert!(poll(click.as_mut()).is_pending());
    assert_eq!(hits.get(), 0);
    app.process_simulation_requests();
    assert_eq!(ready(poll(click.as_mut())), Ok(()));
    assert_eq!(hits.get(), 1);
    assert_eq!(
        app.window_diagnostics(app.primary_window())
            .unwrap()
            .input_events,
        3
    );
}

#[test]
fn timeout_uses_real_clock_and_late_requests_cannot_deliver_input() {
    let (mut app, hits) = button();
    let invalid = app.async_simulation().with_timeout(Duration::MAX);
    assert!(matches!(
        ready(poll(Box::pin(invalid.click("Press me")).as_mut())),
        Err(SimulationError::InvalidInput(_))
    ));
    let zero = app.async_simulation().with_timeout(Duration::ZERO);
    assert_eq!(
        ready(poll(Box::pin(zero.click("Press me")).as_mut())),
        Err(SimulationError::Timeout)
    );
    let sim = app
        .async_simulation()
        .with_timeout(Duration::from_millis(15));
    let mut click = Box::pin(sim.click("Press me"));
    assert!(poll(click.as_mut()).is_pending());
    let start = std::time::Instant::now();
    let result = loop {
        if let Poll::Ready(value) = poll(click.as_mut()) {
            break value;
        }
        assert!(start.elapsed() < Duration::from_secs(2), "timer never woke");
        std::thread::park_timeout(Duration::from_millis(1));
    };
    assert_eq!(result, Err(SimulationError::Timeout));
    app.process_simulation_requests();
    assert_eq!(hits.get(), 0);
    // An expired but still-live future is rejected at admission even if
    // the caller has not polled its timeout future again.
    let mut late = Box::pin(sim.click("Press me"));
    assert!(poll(late.as_mut()).is_pending());
    std::thread::park_timeout(Duration::from_millis(30));
    app.process_simulation_requests();
    assert_eq!(ready(poll(late.as_mut())), Err(SimulationError::Timeout));
    assert_eq!(hits.get(), 0);
}

struct WakeCounter(AtomicUsize);
impl RuntimeWake for WakeCounter {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}
#[test]
fn bounded_batch_rewakes_remaining_commands_without_polling_idle() {
    let mut app = plain();
    let wake = Arc::new(WakeCounter(AtomicUsize::new(0)));
    app.set_wake_handler(wake.clone());
    let sim = app.async_simulation();
    let mut requests = (0..70)
        .map(|_| Box::pin(sim.scale_factor()))
        .collect::<Vec<_>>();
    for request in &mut requests {
        assert!(poll(request.as_mut()).is_pending());
    }
    let before = wake.0.load(Ordering::Relaxed);
    app.process_simulation_requests();
    assert!(wake.0.load(Ordering::Relaxed) > before);
    for request in &mut requests[..64] {
        assert!(ready(poll(request.as_mut())).is_ok());
    }
    for request in &mut requests[64..] {
        assert!(poll(request.as_mut()).is_pending());
    }
    app.process_simulation_requests();
    for request in &mut requests[64..] {
        assert!(ready(poll(request.as_mut())).is_ok());
    }
    let settled = wake.0.load(Ordering::Relaxed);
    app.process_simulation_requests();
    assert_eq!(wake.0.load(Ordering::Relaxed), settled);
}

#[test]
fn frame_waiters_resolve_only_on_presentation_and_withdraw_on_cancel() {
    let mut app = plain();
    let sim = app.async_simulation();
    let window = sim.window_id();
    let mut wait = Box::pin(sim.wait_for_frame());
    assert!(poll(wait.as_mut()).is_pending());
    app.process_simulation_requests();
    assert!(app.simulation_frame_pending(window));
    app.complete_simulation_frame(window, false, None);
    assert!(poll(wait.as_mut()).is_pending());
    app.complete_simulation_frame(window, true, None);
    assert_eq!(ready(poll(wait.as_mut())), Ok(()));
    let mut wait = Box::pin(sim.wait_for_frame());
    assert!(poll(wait.as_mut()).is_pending());
    app.process_simulation_requests();
    assert!(app.simulation_frame_pending(window));
    drop(wait);
    assert!(!app.simulation_frame_pending(window));
}
#[test]
fn old_capture_cutoff_cannot_settle_new_waiter() {
    let mut app = plain();
    let sim = app.async_simulation();
    let window = sim.window_id();
    let mut first = Box::pin(sim.capture());
    assert!(poll(first.as_mut()).is_pending());
    app.process_simulation_requests();
    let old_cutoff = app.prepare_async_simulation_capture(window);
    assert!(old_cutoff.is_some());
    let mut second = Box::pin(sim.capture());
    assert!(poll(second.as_mut()).is_pending());
    app.process_simulation_requests();
    let new_cutoff = app.prepare_async_simulation_capture(window);
    assert!(new_cutoff > old_cutoff);
    // The ordinary presentation path must not accidentally settle async
    // captures without the explicit submission cutoff.
    app.complete_simulation_frame(window, true, Some(Ok(shot(0))));
    assert!(poll(first.as_mut()).is_pending());
    let mut first_frame = Some(Ok(shot(1)));
    app.complete_async_simulation_capture(window, old_cutoff, &mut first_frame);
    assert!(first_frame.is_none());
    assert_eq!(ready(poll(first.as_mut())), Ok(shot(1)));
    assert!(poll(second.as_mut()).is_pending());
    let mut stale = Some(Ok(shot(1)));
    app.complete_async_simulation_capture(window, old_cutoff, &mut stale);
    assert!(poll(second.as_mut()).is_pending());
    let mut second_frame = Some(Ok(shot(2)));
    app.complete_async_simulation_capture(window, new_cutoff, &mut second_frame);
    assert_eq!(ready(poll(second.as_mut())), Ok(shot(2)));
    assert!(!app.simulation_capture_pending(window));
}

#[test]
fn shutdown_settles_admitted_and_queued_requests() {
    let mut app = plain();
    let sim = app.async_simulation();
    let window = sim.window_id();
    let mut wait = Box::pin(sim.wait_for_frame());
    assert!(poll(wait.as_mut()).is_pending());
    app.process_simulation_requests();
    let mut queued = Box::pin(sim.scale_factor());
    assert!(poll(queued.as_mut()).is_pending());
    app.shutdown();
    assert_eq!(
        ready(poll(wait.as_mut())),
        Err(SimulationError::WindowClosed(window))
    );
    assert_eq!(
        ready(poll(queued.as_mut())),
        Err(SimulationError::Disconnected)
    );
    let mut next = Box::pin(sim.scale_factor());
    assert_eq!(
        ready(poll(next.as_mut())),
        Err(SimulationError::Disconnected)
    );
}

#[test]
fn keyboard_press_is_atomic_and_keeps_modifier_state() {
    let events = Rc::new(RefCell::new(Vec::<KeyboardEvent>::new()));
    let mut app = Application::new({
        let events = events.clone();
        move |_| {
            let down = events.clone();
            let up = events.clone();
            KeyboardListener::new(Text::new("keyboard target").text_direction(TextDirection::Ltr))
                .focus_node(FocusNode::new())
                .autofocus(true)
                .on_key_down(move |event| down.borrow_mut().push(event))
                .on_key_up(move |event| up.borrow_mut().push(event))
                .into()
        }
    })
    .unwrap();
    let sim = app.async_simulation();
    let mut discarded = Box::pin(sim.press(Code::KeyA));
    assert!(poll(discarded.as_mut()).is_pending());
    drop(discarded);
    app.process_simulation_requests();
    assert!(events.borrow().is_empty());
    let mut ctrl = Box::pin(sim.key_down(Code::ControlLeft));
    assert!(poll(ctrl.as_mut()).is_pending());
    app.process_simulation_requests();
    assert_eq!(ready(poll(ctrl.as_mut())), Ok(()));
    let mut press = Box::pin(sim.press(Code::KeyS));
    assert!(poll(press.as_mut()).is_pending());
    app.process_simulation_requests();
    assert_eq!(ready(poll(press.as_mut())), Ok(()));
    let mut release = Box::pin(sim.release_all_keys());
    assert!(poll(release.as_mut()).is_pending());
    app.process_simulation_requests();
    assert_eq!(ready(poll(release.as_mut())), Ok(()));
    let events = events.borrow();
    assert_eq!(events.len(), 4);
    assert_eq!(events[1].state, KeyState::Down);
    assert_eq!(events[2].state, KeyState::Up);
    assert_eq!(events[1].code, Code::KeyS);
    assert_eq!(events[2].code, Code::KeyS);
    assert!(events[1].modifiers.contains(Modifiers::CONTROL));
    assert!(events[2].modifiers.contains(Modifiers::CONTROL));
}

#[test]
fn async_type_into_follows_semantic_focus_and_rejects_control_text_before_focus() {
    use incular_widgets::internal::TextEditingController;
    use incular_widgets::{Column, EditableText, Widget};
    let first = TextEditingController::new();
    let second = TextEditingController::new();
    let mut app = Application::new({
        let (first, second) = (first.clone(), second.clone());
        move |_| {
            Directionality::new(
                TextDirection::Ltr,
                Column::new([
                    Widget::from(
                        EditableText::new(first.clone())
                            .placeholder("Search")
                            .size(Size::new(160., 40.)),
                    ),
                    Widget::from(
                        EditableText::new(second.clone())
                            .placeholder("Other")
                            .size(Size::new(160., 40.)),
                    ),
                ]),
            )
            .into()
        }
    })
    .unwrap();
    let sim = app.async_simulation();
    let mut first_request = Box::pin(sim.type_into("Other", "hello 🌍"));
    assert!(poll(first_request.as_mut()).is_pending());
    app.process_simulation_requests();
    assert_eq!(ready(poll(first_request.as_mut())), Ok(()));
    let mut wrong = Box::pin(sim.type_into("Search", "bad\ninput"));
    assert!(matches!(
        ready(poll(wrong.as_mut())),
        Err(SimulationError::InvalidInput(_))
    ));
    let mut another = Box::pin(sim.type_text("!"));
    assert!(poll(another.as_mut()).is_pending());
    app.process_simulation_requests();
    assert_eq!(ready(poll(another.as_mut())), Ok(()));
    assert_eq!(first.text(), "");
    assert_eq!(second.text(), "hello 🌍!");
}

#[test]
fn async_gpu_resource_query_never_creates_frame_debt() {
    use incular_runtime::GpuResourceSummary;
    let mut app = plain();
    let sim = app.async_simulation();
    let window = sim.window_id();
    let mut query = Box::pin(sim.query_gpu_resources());
    assert!(poll(query.as_mut()).is_pending());
    app.process_simulation_requests();
    assert!(!app.simulation_frame_pending(window));
    assert_eq!(app.take_gpu_resource_queries(), vec![window]);
    let summary = GpuResourceSummary {
        glyph_live_pages: 3,
        ..Default::default()
    };
    app.complete_gpu_resource_query(window, summary.clone());
    assert_eq!(ready(poll(query.as_mut())), Ok(summary));
    let mut query = Box::pin(sim.query_gpu_resources());
    assert!(poll(query.as_mut()).is_pending());
    app.process_simulation_requests();
    drop(query);
    assert!(app.take_gpu_resource_queries().is_empty());
}

#[test]
fn a_waiting_async_command_reports_ui_panic_and_fails_fast_later() {
    let mut app = Application::new(|_| {
        Directionality::new(
            TextDirection::Ltr,
            ActionSurface::new("Crash")
                .size(Size::new(120., 40.))
                .on_press(|| panic!("async UI panic fixture")),
        )
        .into()
    })
    .unwrap();
    let sim = app.async_simulation();
    let mut request = Box::pin(sim.click("Crash"));
    assert!(poll(request.as_mut()).is_pending());
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || app.process_simulation_requests()
        ))
        .is_err()
    );
    assert!(
        matches!(ready(poll(request.as_mut())),Err(SimulationError::AppPanicked(message)) if message.contains("async UI panic fixture"))
    );
    let mut later = Box::pin(sim.scale_factor());
    assert!(matches!(
        ready(poll(later.as_mut())),
        Err(SimulationError::AppPanicked(_))
    ));
}
