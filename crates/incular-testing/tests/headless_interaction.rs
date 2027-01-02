use incular_config::TargetPlatform;
use incular_core::{
    Offset, PointerDeviceKind, PointerPhase, SECONDARY_POINTER_BUTTON, time::Duration,
};
use incular_runtime::{BuildContext, TaskHandle, sleep};
use incular_semantics::Role;
use incular_testing::{Finder, TestApp};
use incular_text::TextEditingController;
use incular_widgets::{
    Center, Column, EditableText, GestureDetector, HitTestBehavior, IndexedStack, Listener,
    Semantics, SizedBox, Text, Widget,
};
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

fn message(run: impl FnOnce()) -> String {
    let err = catch_unwind(AssertUnwindSafe(run)).expect_err("must fail");
    err.downcast_ref::<String>()
        .cloned()
        .or_else(|| err.downcast_ref::<&str>().map(|text| (*text).to_owned()))
        .unwrap()
}

#[test]
fn duplicate_semantic_labels_need_an_explicit_choice() {
    let result = Rc::new(Cell::new(0));
    let seen = result.clone();
    let mut app = TestApp::new(move |_| {
        let row =
            |index| {
                let seen = seen.clone();
                let child = GestureDetector::new(
                    SizedBox::new()
                        .width(100.)
                        .height(48.)
                        .child(Text::new("Add")),
                )
                .on_tap(move || seen.set(index));
                Widget::from(Semantics::new(child).button(true).label("Add"))
                    .with_key(if index == 1 { "add-1" } else { "add-2" })
            };
        Column::new([row(1), row(2)]).into()
    })
    .size(200., 120.);
    let error = message(|| {
        app.tap("Add");
    });
    assert!(
        error.contains("ambiguous") && error.contains("2 visible matches"),
        "{error}"
    );
    assert_eq!(result.get(), 0);
    app.tap(Finder::text("Add").nth(1));
    assert_eq!(result.get(), 2);
    app.tap(Finder::role(Role::Button).nth(0));
    assert_eq!(result.get(), 1);
    app.tap(Finder::key("add-2"));
    assert_eq!(result.get(), 2);
    assert!(app.shows(Finder::contains_text("Ad").nth(0)));
    assert!(!app.shows(Finder::text("Add").nth(2)));
}

#[test]
fn keyed_parked_widget_cannot_be_found() {
    let mut app = TestApp::new(|_| {
        IndexedStack::new([
            Widget::from(Text::new("visible")).with_key("front"),
            Widget::from(Text::new("parked")).with_key("back"),
        ])
        .index(0usize)
        .into()
    })
    .size(200., 100.);
    assert!(app.shows(Finder::key("front")));
    assert!(!app.shows(Finder::key("back")));
    assert!(!app.shows("parked"));
}

#[test]
fn password_diagnostics_do_not_echo_text_or_private_labels() {
    let controller = TextEditingController::new();
    controller.set_text("secret-test-password");
    let mut app = TestApp::new(move |_| {
        Column::new([
            Widget::from(
                EditableText::new(controller.clone())
                    .obscure_text(true)
                    .placeholder("Password"),
            ),
            Widget::from(Text::new("PRIVATE-LABEL")),
        ])
        .into()
    })
    .size(200., 120.);
    assert!(app.shows("Password"));
    let error = message(|| {
        app.find("secret-test-password");
    });
    assert!(
        !error.contains("secret-test-password") && !error.contains("PRIVATE-LABEL"),
        "{error}"
    );
    assert!(error.contains("redacted"), "{error}");
}

#[test]
fn long_press_and_double_tap_use_normal_gesture_deadlines() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let record = log.clone();
    let mut app = TestApp::new(move |_| {
        let (tap, double, long, up, secondary) = (
            record.clone(),
            record.clone(),
            record.clone(),
            record.clone(),
            record.clone(),
        );
        Widget::from(
            GestureDetector::new(SizedBox::expand())
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || tap.borrow_mut().push("tap"))
                .on_double_tap(move || double.borrow_mut().push("double"))
                .on_long_press(move || long.borrow_mut().push("long"))
                .on_long_press_up(move || up.borrow_mut().push("long-up"))
                .on_secondary_tap(move || secondary.borrow_mut().push("right")),
        )
        .with_key("touch")
    })
    .size(220., 180.)
    .platform(TargetPlatform::Android);
    app.double_tap(Finder::key("touch")).settle();
    assert_eq!(*log.borrow(), ["double"]);
    log.borrow_mut().clear();
    app.long_press(Finder::key("touch")).settle();
    assert_eq!(*log.borrow(), ["long", "long-up"]);
    log.borrow_mut().clear();
    app.right_click(Finder::key("touch")).settle();
    assert_eq!(*log.borrow(), ["right"]);
}

#[test]
fn drag_stops_and_fling_releases_with_real_velocity() {
    let velocities = Rc::new(RefCell::new(Vec::new()));
    let seen = velocities.clone();
    let mut app = TestApp::new(move |_| {
        let seen = seen.clone();
        GestureDetector::new(SizedBox::expand())
            .behavior(HitTestBehavior::Opaque)
            .on_pan_end(move |end| seen.borrow_mut().push(end.velocity.pixels_per_second.x))
            .on_pan_update(|_| {})
            .into()
    })
    .size(400., 300.)
    .platform(TargetPlatform::Android);
    app.drag_at(
        Offset::new(80., 140.),
        Offset::new(120., 0.),
        Duration::from_millis(150),
    )
    .settle();
    app.fling_at(Offset::new(80., 140.), Offset::new(120., 0.), 1200.)
        .settle();
    let velocities = velocities.borrow();
    assert_eq!(velocities.len(), 2, "{velocities:?}");
    assert!(velocities[0].abs() < 1., "{velocities:?}");
    assert!(velocities[1] > 600., "{velocities:?}");
}

#[test]
fn pinch_sends_two_touch_contacts_and_scale_updates() {
    let raw = Rc::new(RefCell::new(Vec::new()));
    let update = Rc::new(RefCell::new(Vec::new()));
    let (seen, scales) = (raw.clone(), update.clone());
    let mut app = TestApp::new(move |_| {
        let (down, up, scale) = (seen.clone(), seen.clone(), scales.clone());
        Listener::new(
            GestureDetector::new(SizedBox::expand())
                .behavior(HitTestBehavior::Opaque)
                .on_scale_update(move |d| {
                    if d.pointer_count == 2 {
                        scale.borrow_mut().push(d.scale);
                    }
                }),
        )
        .on_pointer_down(move |e| down.borrow_mut().push((e.pointer, e.kind, e.phase)))
        .on_pointer_up(move |e| up.borrow_mut().push((e.pointer, e.kind, e.phase)))
        .into()
    })
    .size(320., 240.);
    app.pinch_at(
        Offset::new(160., 120.),
        60.,
        120.,
        Duration::from_millis(240),
    )
    .settle();
    let raw = raw.borrow();
    assert_eq!(raw.len(), 4, "{raw:?}");
    assert_ne!(raw[0].0, raw[1].0);
    assert!(raw.iter().all(|r| r.1 == PointerDeviceKind::Touch));
    assert_eq!(
        [raw[0].2, raw[1].2, raw[2].2, raw[3].2],
        [
            PointerPhase::Down,
            PointerPhase::Down,
            PointerPhase::Up,
            PointerPhase::Up
        ]
    );
    assert!(
        update.borrow().iter().any(|&scale| scale > 1.3),
        "{:?}",
        update.borrow()
    );
}

#[test]
fn right_click_reports_secondary_mask_on_mobile_too() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = seen.clone();
    let mut app = TestApp::new(move |_| {
        let (down, up) = (record.clone(), record.clone());
        Listener::new(SizedBox::expand())
            .on_pointer_down(move |e| down.borrow_mut().push((e.kind, e.button, e.buttons)))
            .on_pointer_up(move |e| up.borrow_mut().push((e.kind, e.button, e.buttons)))
            .into()
    })
    .size(150., 100.)
    .platform(TargetPlatform::Android);
    app.right_click_at(Offset::new(50., 50.));
    assert_eq!(
        *seen.borrow(),
        [
            (
                PointerDeviceKind::Mouse,
                Some(SECONDARY_POINTER_BUTTON),
                SECONDARY_POINTER_BUTTON
            ),
            (PointerDeviceKind::Mouse, Some(SECONDARY_POINTER_BUTTON), 0)
        ]
    );
}

#[test]
fn framework_sleep_follows_each_apps_clock_exactly() {
    fn timer() -> (TestApp, Rc<Cell<u32>>) {
        let count = Rc::new(Cell::new(0));
        let seen = count.clone();
        let app = TestApp::new(move |cx: &mut BuildContext| {
            let seen = seen.clone();
            cx.spawn_into(
                async {
                    sleep(Duration::from_secs(10)).await;
                    1u32
                },
                move |value, _| seen.set(value.unwrap()),
            );
            SizedBox::expand().into()
        })
        .size(100., 100.);
        (app, count)
    }
    let (mut one, a) = timer();
    let (mut two, b) = timer();
    one.advance(Duration::from_millis(9999));
    assert_eq!(a.get(), 0);
    two.advance(Duration::from_secs(1));
    assert_eq!(b.get(), 0);
    one.advance(Duration::from_millis(1));
    assert_eq!(a.get(), 1);
    assert_eq!(b.get(), 0);
    two.advance(Duration::from_secs(9));
    assert_eq!(b.get(), 1);
}

#[test]
fn sequential_subframe_sleeps_and_cancelled_timer() {
    let count = Rc::new(Cell::new(0));
    let other = Rc::new(Cell::new(false));
    let handle: Rc<RefCell<Option<TaskHandle>>> = Rc::default();
    let (seen, cancelled, task) = (count.clone(), other.clone(), handle.clone());
    let mut app = TestApp::new(move |cx: &mut BuildContext| {
        let (seen, cancelled) = (seen.clone(), cancelled.clone());
        cx.spawn_into(
            async {
                sleep(Duration::from_millis(5)).await;
                sleep(Duration::from_millis(5)).await;
            },
            move |r, _| {
                r.unwrap();
                seen.set(1);
            },
        );
        task.replace(Some(cx.spawn_into(
            async {
                sleep(Duration::from_millis(6)).await;
            },
            move |_, _| cancelled.set(true),
        )));
        SizedBox::expand().into()
    })
    .size(50., 50.);
    app.advance(Duration::from_millis(4));
    assert_eq!(count.get(), 0);
    handle.borrow().as_ref().unwrap().cancel();
    app.advance(Duration::from_millis(5));
    assert_eq!(count.get(), 0);
    app.advance(Duration::from_millis(1));
    assert_eq!(count.get(), 1);
    assert!(!other.get());
}

#[test]
fn accessibility_reports_failed_guidelines_and_accepts_valid_target() {
    let make = |width: f32, label: bool| {
        TestApp::new(move |_| {
            let mut semantics = Semantics::new(SizedBox::new().width(width).height(width))
                .button(true)
                .on_tap(|| {});
            if label {
                semantics = semantics.label("Action");
            }
            Center::new(semantics).into()
        })
        .size(100., 100.)
        .platform(TargetPlatform::Android)
    };
    make(48., true).assert_accessible();
    let failure = message(|| {
        make(20., false).assert_accessible();
    });
    assert!(
        failure.contains("tap target size") && failure.contains("semantic label"),
        "{failure}"
    );
}

#[test]
fn repeating_framework_timer_settles_with_a_bounded_virtual_budget() {
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };
    let ticks = Arc::new(AtomicU32::new(0));
    let state = ticks.clone();
    let mut app = TestApp::new(move |cx: &mut BuildContext| {
        let (ui, ticks) = (cx.dispatcher(), state.clone());
        cx.spawn(async move {
            loop {
                sleep(Duration::from_millis(100)).await;
                let ticks = ticks.clone();
                ui.dispatch(move |_| _ = ticks.fetch_add(1, Ordering::Relaxed));
            }
        });
        Text::new("Clock").into()
    });
    app.settle();
    assert_eq!(ticks.load(Ordering::Relaxed), 50);
    assert!(app.shows("Clock"));
    assert_eq!(ticks.load(Ordering::Relaxed), 50);
    app.advance(Duration::from_millis(100));
    assert_eq!(ticks.load(Ordering::Relaxed), 51);
}

#[test]
fn blocking_tasks_still_complete_at_the_runtime_boundary() {
    use incular_runtime::Signal;
    let loaded = Signal::new(false);
    let state = loaded.clone();
    let mut app = TestApp::new(move |cx: &mut BuildContext| {
        if state.get() {
            return Text::new("Loaded").into();
        }
        let state = state.clone();
        cx.spawn_blocking(
            || 7,
            move |value, _| {
                state.set(value.unwrap() == 7);
            },
        );
        Text::new("Loading").into()
    });
    assert!(app.shows("Loaded"));
    assert!(loaded.get_untracked());
}

#[test]
fn held_queries_see_mutation_without_advancing_time() {
    use incular_runtime::Signal;
    let content = Signal::new("Before");
    let state = content.clone();
    let mut app = TestApp::new(move |_| Text::new(state.get()).into());
    assert!(app.shows("Before"));
    app.advance(Duration::ZERO);
    content.set("After");
    assert!(app.shows("After"));
    assert!(!app.shows("Before"));
}

#[test]
fn immediate_completion_is_delivered_even_when_advance_is_zero() {
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let mut app = TestApp::new(move |cx: &mut BuildContext| {
        let result = seen.clone();
        cx.spawn_into(async { 1u32 }, move |value, _| result.set(value.unwrap()));
        SizedBox::expand().into()
    })
    .size(100., 100.);
    app.advance(Duration::ZERO);
    assert_eq!(count.get(), 1);
}
