//! Mounted counterparts to Flutter 3.50.0's scroll_notification_test.dart.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    DragStartBehavior, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_gestures::PointerEvent;
use incular_scroll::{
    ScrollController, ScrollDragDetails, ScrollNotification, ScrollNotificationType,
};
use incular_widgets::{
    NotificationListener, Padding, SingleChildScrollView, SizedBox, Widget, WidgetsApp,
    internal::WidgetTree,
};

type Events = Rc<RefCell<Vec<ScrollNotification>>>;

const LIFECYCLE: [ScrollNotificationType; 5] = [
    ScrollNotificationType::Start,
    ScrollNotificationType::UserScroll,
    ScrollNotificationType::Update,
    ScrollNotificationType::End,
    ScrollNotificationType::UserScroll,
];

fn observe(child: impl Into<Widget>, events: &Events) -> NotificationListener {
    let events = events.clone();
    NotificationListener::new(child).on_notification(move |notification| {
        events.borrow_mut().push(notification);
        false
    })
}

fn frame(tree: &mut WidgetTree, now: Instant) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(now).unwrap();
}

fn touch(tree: &mut WidgetTree, now: Instant, start: Offset, movement: Offset) {
    let end = start + movement;
    for (phase, position, secs) in [
        (PointerPhase::Down, start, 0),
        (PointerPhase::Move, end, 1),
        (PointerPhase::Up, end, 2),
    ] {
        let time = now + Duration::from_secs(secs);
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                position,
                phase,
                time,
            },
        );
        frame(tree, time);
    }
}

fn kinds(events: &Events) -> Vec<ScrollNotificationType> {
    events.borrow().iter().map(|event| event.kind).collect()
}

#[test]
fn metrics_are_geometry_changes_not_user_activity() {
    let seen = Events::default();
    let controller = ScrollController::new();
    let scene = |height| {
        observe(
            SingleChildScrollView::new(SizedBox::new().height(height))
                .controller(controller.clone()),
            &seen,
        )
        .into()
    };
    let now = Instant::now();
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1200.)).unwrap();

    let check_geometry = |before, inside, after, total| {
        let events: Vec<_> = seen.borrow_mut().drain(..).collect();
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0].kind, ScrollNotificationType::Metrics);
        let m = events[0].metrics;
        assert_eq!(
            (
                m.extent_before(),
                m.extent_inside(),
                m.extent_after(),
                m.extent_total()
            ),
            (before, inside, after, total)
        );
    };
    frame(&mut tree, now);
    check_geometry(0., 600., 600., 1200.);
    tree.update(root, scene(1000.)).unwrap();
    frame(&mut tree, now + Duration::from_secs(1));
    check_geometry(0., 600., 400., 1000.);

    touch(
        &mut tree,
        now + Duration::from_secs(2),
        Offset::new(100., 100.),
        Offset::new(-10., -10.),
    );
    assert_eq!(kinds(&seen), LIFECYCLE);
    assert_eq!(controller.offset(), 10.);
    seen.borrow_mut().clear();

    tree.update(root, scene(500.)).unwrap();
    frame(&mut tree, now + Duration::from_secs(6));
    check_geometry(0., 600., 0., 600.);
    tree.update(root, scene(500.)).unwrap();
    frame(&mut tree, now + Duration::from_secs(7));
    assert!(seen.borrow().is_empty());
}

fn nested(inner_events: Option<&Events>) -> SingleChildScrollView {
    let inner = Padding::all(
        50.,
        SingleChildScrollView::new(SizedBox::new().height(1200.))
            .drag_start_behavior(DragStartBehavior::Down),
    );
    let child: Widget = match inner_events {
        Some(events) => observe(inner, events).into(),
        None => inner.into(),
    };
    SingleChildScrollView::new(SizedBox::new().height(1200.).child(child))
        .drag_start_behavior(DragStartBehavior::Down)
}

#[test]
fn scroll_notifications_record_depth_for_each_ancestor() {
    let inner = Events::default();
    let outer = Events::default();
    let mut tree = WidgetTree::new();
    tree.mount(observe(nested(Some(&inner)), &outer).into())
        .unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    inner.borrow_mut().clear();
    outer.borrow_mut().clear();
    touch(
        &mut tree,
        now + Duration::from_secs(1),
        Offset::new(100., 100.),
        Offset::new(-10., -40.),
    );
    assert_eq!(kinds(&inner), LIFECYCLE);
    assert_eq!(kinds(&outer), LIFECYCLE);
    for (events, depth) in [(&inner, 0), (&outer, 1)] {
        assert!(
            events.borrow().iter().all(|event| event.depth == depth),
            "{events:?}, expected depth {depth}"
        );
        assert_eq!(events.borrow()[2].metrics.pixels, 40.);
    }
}

#[test]
fn scroll_notifications_reach_the_home_listener_in_a_widgets_app() {
    let events = Events::default();
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(observe(SizedBox::expand().child(nested(None)), &events)).into())
        .unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    events.borrow_mut().clear();
    touch(
        &mut tree,
        now + Duration::from_secs(1),
        Offset::new(100., 100.),
        Offset::new(-10., -40.),
    );
    assert_eq!(kinds(&events), LIFECYCLE);
}

fn assert_physical_drag_details(events: &[ScrollNotification], now: Instant) {
    assert_eq!(events.len(), 5);
    assert_eq!(events[0].depth, 0);
    assert_eq!(
        events[0].drag_details,
        Some(ScrollDragDetails::Start {
            source_time: Some(now),
            global_position: Offset::new(100., 100.),
            local_position: Offset::new(100., 100.),
            kind: Some(PointerDeviceKind::Touch),
        })
    );
    assert_eq!(events[1].drag_details, None);
    assert_eq!(events[2].depth, 0);
    assert_eq!(events[2].delta, 10.);
    assert_eq!(
        events[2].drag_details,
        Some(ScrollDragDetails::Update {
            source_time: Some(now + Duration::from_secs(1)),
            global_position: Offset::new(90., 90.),
            local_position: Offset::new(90., 90.),
            delta: Offset::new(0., -10.),
            primary_delta: Some(-10.),
            kind: PointerDeviceKind::Touch,
        })
    );
    assert_eq!(events[3].depth, 0);
    let Some(ScrollDragDetails::End { velocity, .. }) = events[3].drag_details else {
        panic!("a slow release keeps its physical details: {:?}", events[3]);
    };
    assert_eq!(velocity, Offset::ZERO);
    assert_eq!(events[4].drag_details, None);
}

#[test]
fn slow_drag_notifications_carry_the_physical_samples_but_jumps_do_not() {
    let events = Events::default();
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(
        observe(
            SingleChildScrollView::new(SizedBox::new().height(1200.))
                .controller(controller.clone()),
            &events,
        )
        .into(),
    )
    .unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    events.borrow_mut().clear();
    let start = now + Duration::from_secs(1);
    touch(
        &mut tree,
        start,
        Offset::new(100., 100.),
        Offset::new(-10., -10.),
    );
    assert_eq!(kinds(&events), LIFECYCLE);
    assert_physical_drag_details(&events.borrow(), start);

    events.borrow_mut().clear();
    assert!(controller.jump_to(30.));
    assert_eq!(
        kinds(&events),
        [
            ScrollNotificationType::Start,
            ScrollNotificationType::Update,
            ScrollNotificationType::End,
        ]
    );
    assert!(
        events
            .borrow()
            .iter()
            .all(|event| event.drag_details.is_none())
    );
}

#[test]
fn observer_forwards_metrics_and_scrolls_without_stopping_bubbling() {
    use incular_widgets::{Builder, ScrollNotificationObserver, ScrollNotificationObserverState};

    let captured = Rc::new(RefCell::new(None::<Rc<ScrollNotificationObserverState>>));
    let subscription = Rc::new(RefCell::new(None));
    let observer_events = Events::default();
    let outer_events = Events::default();
    let controller = ScrollController::new();
    let scene = |height| {
        let controller = controller.clone();
        let captured = captured.clone();
        let subscription = subscription.clone();
        let events = observer_events.clone();
        let body = Builder::new(move |context| {
            let visible = ScrollNotificationObserver::of(context);
            if let Some(previous) = captured.borrow().as_ref() {
                assert!(Rc::ptr_eq(previous, &visible));
            }
            if subscription.borrow().is_none() && captured.borrow().is_none() {
                let events = events.clone();
                *subscription.borrow_mut() = Some(visible.add_listener(move |notice| {
                    events.borrow_mut().push(notice);
                }));
            }
            *captured.borrow_mut() = Some(visible);
            SingleChildScrollView::new(SizedBox::new().height(height))
                .controller(controller.clone())
                .into()
        });
        observe(ScrollNotificationObserver::new(body), &outer_events).into()
    };
    let now = Instant::now();
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1200.)).unwrap();
    frame(&mut tree, now);
    assert_eq!(kinds(&observer_events), [ScrollNotificationType::Update]);
    assert_eq!(kinds(&outer_events), [ScrollNotificationType::Metrics]);
    assert_eq!(observer_events.borrow()[0].metrics.extent_total(), 1200.);
    assert_eq!(observer_events.borrow()[0].delta, 0.);
    observer_events.borrow_mut().clear();
    outer_events.borrow_mut().clear();

    tree.update(root, scene(1400.)).unwrap();
    frame(&mut tree, now + Duration::from_secs(1));
    assert_eq!(observer_events.borrow().len(), 1);
    assert_eq!(observer_events.borrow()[0].metrics.extent_total(), 1400.);
    observer_events.borrow_mut().clear();
    outer_events.borrow_mut().clear();

    touch(
        &mut tree,
        now + Duration::from_secs(2),
        Offset::new(100., 100.),
        Offset::new(-10., -10.),
    );
    assert_eq!(kinds(&observer_events), LIFECYCLE);
    assert_eq!(*observer_events.borrow(), *outer_events.borrow());
    assert_physical_drag_details(&observer_events.borrow(), now + Duration::from_secs(2));

    drop(subscription.borrow_mut().take());
    observer_events.borrow_mut().clear();
    outer_events.borrow_mut().clear();
    touch(
        &mut tree,
        now + Duration::from_secs(5),
        Offset::new(100., 100.),
        Offset::new(-10., -10.),
    );
    assert!(observer_events.borrow().is_empty());
    assert_eq!(kinds(&outer_events), LIFECYCLE);
}

#[test]
fn removing_a_later_observer_registration_takes_effect_during_delivery() {
    use incular_widgets::{Builder, ScrollNotificationObserver, ScrollNotificationObserverState};

    let captured = Rc::new(RefCell::new(None::<Rc<ScrollNotificationObserverState>>));
    let scope = captured.clone();
    let controller = ScrollController::new();
    let child_controller = controller.clone();
    let child = Builder::new(move |context| {
        *scope.borrow_mut() = Some(ScrollNotificationObserver::of(context));
        SingleChildScrollView::new(SizedBox::new().height(1200.))
            .controller(child_controller.clone())
            .into()
    });
    let now = Instant::now();
    let mut tree = WidgetTree::new();
    tree.mount(ScrollNotificationObserver::new(child).into())
        .unwrap();
    frame(&mut tree, now);

    let observer = captured.borrow().clone().unwrap();
    let log = Rc::new(RefCell::new(Vec::new()));
    let second = Rc::new(RefCell::new(None));
    let _first = observer.add_listener({
        let log = log.clone();
        let second = second.clone();
        move |notice| {
            log.borrow_mut().push((1, notice.kind));
            if notice.kind == ScrollNotificationType::Start {
                drop(second.borrow_mut().take());
            }
        }
    });
    *second.borrow_mut() = Some(observer.add_listener({
        let log = log.clone();
        move |notice| log.borrow_mut().push((2, notice.kind))
    }));
    assert!(controller.jump_to(10.));
    assert_eq!(
        *log.borrow(),
        [
            (1, ScrollNotificationType::Start),
            (1, ScrollNotificationType::Update),
            (1, ScrollNotificationType::End),
        ]
    );
}

#[test]
fn a_ballistic_end_does_not_replay_the_original_release_details() {
    for phase in [PointerPhase::Up, PointerPhase::Cancel] {
        check_ballistic_terminal_phase(phase);
    }
}

fn check_ballistic_terminal_phase(phase: PointerPhase) {
    use incular_scroll::ScrollPhysics;

    let events = Events::default();
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(
        observe(
            SingleChildScrollView::new(SizedBox::new().height(2400.))
                .controller(controller.clone())
                .physics(ScrollPhysics::clamping()),
            &events,
        )
        .into(),
    )
    .unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    events.borrow_mut().clear();

    let send = |tree: &mut WidgetTree, phase, y, millis| {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                position: Offset::new(100., y),
                phase,
                time: start + Duration::from_millis(millis),
            },
        );
    };
    send(&mut tree, PointerPhase::Down, 350., 0);
    for i in 1..=8 {
        send(&mut tree, PointerPhase::Move, 350. - 20. * i as f32, 10 * i);
        frame(&mut tree, start + Duration::from_millis(10 * i));
    }
    send(&mut tree, phase, 190., 90);
    assert_eq!(controller.offset(), 160.);
    assert!(
        !kinds(&events).contains(&ScrollNotificationType::End),
        "{phase:?} must transfer to ballistic"
    );
    assert!(matches!(
        events.borrow()[0].drag_details,
        Some(ScrollDragDetails::Start { .. })
    ));
    assert!(matches!(
        events.borrow().last().unwrap().drag_details,
        Some(ScrollDragDetails::Update { .. })
    ));

    for tick in 0..300 {
        if !tree.pump_scroll_flings(start + Duration::from_millis(90 + tick * 16), false) {
            break;
        }
        assert_ne!(tick, 299, "fling did not settle");
    }
    assert!(controller.offset() > 160.);
    let records = events.borrow();
    let ends: Vec<_> = records
        .iter()
        .filter(|n| n.kind == ScrollNotificationType::End)
        .collect();
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0].drag_details, None);
    let directions: Vec<_> = records
        .iter()
        .filter(|n| n.kind == ScrollNotificationType::UserScroll)
        .map(|n| n.delta)
        .collect();
    assert_eq!(directions, [20., 0.]);
    assert_eq!(records[records.len() - 2].kind, ScrollNotificationType::End);
    assert_eq!(
        records.last().unwrap().kind,
        ScrollNotificationType::UserScroll
    );
}

#[test]
fn a_reentrant_jump_does_not_inherit_the_active_drag_sample() {
    use std::cell::Cell;

    let events = Events::default();
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(
        observe(
            SingleChildScrollView::new(SizedBox::new().height(1200.))
                .controller(controller.clone()),
            &events,
        )
        .into(),
    )
    .unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    events.borrow_mut().clear();

    let viewport = controller.clone();
    let jumped = Rc::new(Cell::new(false));
    let seen = jumped.clone();
    let _listener = controller.add_listener(move |notice| {
        if notice.kind == ScrollNotificationType::UserScroll
            && notice.delta != 0.
            && !seen.replace(true)
        {
            assert!(viewport.jump_to(30.));
        }
        false
    });
    touch(
        &mut tree,
        now + Duration::from_secs(1),
        Offset::new(100., 100.),
        Offset::new(-10., -10.),
    );
    assert!(jumped.get());
    assert_eq!(controller.offset(), 30.);
    let ledger = events.borrow();
    let update = ledger
        .iter()
        .find(|event| event.kind == ScrollNotificationType::Update && event.metrics.pixels == 30.)
        .expect("reentrant jump update");
    assert_eq!(update.drag_details, None);
}

#[test]
fn raw_scrollbar_thumb_drags_send_start_two_updates_and_end() {
    use incular_widgets::{RawScrollbar, RawScrollbarStyle};

    let events = Events::default();
    let controller = ScrollController::new();
    let mut bar = RawScrollbar::new(controller.clone());
    bar.set_style(RawScrollbarStyle {
        thumb_visibility: Some(true),
        ..RawScrollbarStyle::default()
    });
    let child = observe(
        SingleChildScrollView::new(SizedBox::new().height(1200.)).controller(controller.clone()),
        &events,
    );
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(SizedBox::expand().child(bar.with_child(child))).into())
        .unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    tree.pump_scrollbar_fades(now);
    tree.pump_scrollbar_fades(now + Duration::from_millis(300));
    let _ = tree.paint();
    assert_eq!(controller.offset(), 0.);
    assert!(
        events
            .borrow()
            .iter()
            .all(|n| n.kind == ScrollNotificationType::Metrics)
    );
    events.borrow_mut().clear();

    for (index, (phase, y, offset, kind)) in [
        (PointerPhase::Down, 45., 0., ScrollNotificationType::Start),
        (PointerPhase::Move, 55., 20., ScrollNotificationType::Update),
        (PointerPhase::Move, 65., 40., ScrollNotificationType::Update),
        (PointerPhase::Up, 65., 40., ScrollNotificationType::End),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(tree.scrollbar_pointer_with_kind(
            phase,
            Offset::new(797., y),
            PointerDeviceKind::Touch
        ));
        frame(
            &mut tree,
            now + Duration::from_millis(400 + index as u64 * 100),
        );
        assert_eq!(controller.offset(), offset, "phase {phase:?}");
        let seen = events.borrow();
        assert_eq!(seen.len(), index + 1, "{seen:?}");
        assert_eq!(seen.last().unwrap().kind, kind);
    }
}

#[test]
fn typed_metrics_and_motion_listeners_receive_disjoint_bubbling_streams() {
    use incular_scroll::ScrollMetricsNotification;

    let geometry = Rc::new(RefCell::new(Vec::new()));
    let motion = Events::default();
    let outer = Events::default();
    let controller = ScrollController::new();
    let scene = |height| {
        let geometry = geometry.clone();
        let motion = motion.clone();
        let inner = NotificationListener::new(
            SingleChildScrollView::new(SizedBox::new().height(height))
                .controller(controller.clone()),
        )
        .on(move |notice: &ScrollMetricsNotification| {
            geometry.borrow_mut().push(*notice);
            true
        })
        .on(move |notice: &ScrollNotification| {
            motion.borrow_mut().push(*notice);
            false
        });
        observe(inner, &outer).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1200.)).unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    assert!(motion.borrow().is_empty());
    assert!(
        outer.borrow().is_empty(),
        "typed metrics listener stopped bubbling"
    );
    let first = geometry.borrow()[0];
    assert_eq!(first.depth, 0);
    assert_eq!(first.metrics.extent_total(), 1200.);
    let update = first.as_scroll_update();
    assert_eq!(update.kind, ScrollNotificationType::Update);
    assert_eq!(update.depth, first.depth);
    assert_eq!(update.metrics, first.metrics);
    assert_eq!(update.delta, 0.);
    assert_eq!(update.drag_details, None);

    touch(
        &mut tree,
        now + Duration::from_secs(1),
        Offset::new(100., 100.),
        Offset::new(-10., -10.),
    );
    assert_eq!(geometry.borrow().len(), 1);
    assert_eq!(kinds(&motion), LIFECYCLE);
    assert_eq!(*motion.borrow(), *outer.borrow());
    motion.borrow_mut().clear();
    outer.borrow_mut().clear();

    tree.update(root, scene(500.)).unwrap();
    frame(&mut tree, now + Duration::from_secs(4));
    assert_eq!(geometry.borrow().len(), 2);
    assert_eq!(geometry.borrow()[1].metrics.extent_total(), 600.);
    assert!(motion.borrow().is_empty());
    assert!(outer.borrow().is_empty());
}

#[test]
fn jump_during_a_drag_closes_its_bracket_and_stale_moves_do_not_scroll() {
    use incular_widgets::ListView;

    let controller = ScrollController::new();
    let seen = Events::default();
    let log = seen.clone();
    let list =
        ListView::builder(50, |_| SizedBox::new().height(200.)).controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(
        NotificationListener::new(list)
            .on(move |notice: &ScrollNotification| {
                log.borrow_mut().push(*notice);
                false
            })
            .into(),
    )
    .unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    assert!(seen.borrow().is_empty());

    let send = |tree: &mut WidgetTree, phase, y, ms| {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                position: Offset::new(100., y),
                phase,
                time: now + Duration::from_millis(ms),
            },
        );
    };
    send(&mut tree, PointerPhase::Down, 100., 10);
    send(&mut tree, PointerPhase::Move, 0., 100);
    assert_eq!(kinds(&seen), &LIFECYCLE[..3]);
    seen.borrow_mut().clear();
    frame(&mut tree, now + Duration::from_millis(100));

    assert!(controller.jump_to(550.));
    assert_eq!(controller.offset(), 550.);
    assert_eq!(
        kinds(&seen),
        [
            ScrollNotificationType::End,
            ScrollNotificationType::UserScroll,
            ScrollNotificationType::Start,
            ScrollNotificationType::Update,
            ScrollNotificationType::End,
        ],
    );
    assert_eq!(seen.borrow()[1].delta, 0.);
    seen.borrow_mut().clear();
    frame(&mut tree, now + Duration::from_millis(200));
    send(&mut tree, PointerPhase::Move, -100., 300);
    send(&mut tree, PointerPhase::Up, -100., 400);
    assert_eq!(controller.offset(), 550.);
    assert!(seen.borrow().is_empty());
}
