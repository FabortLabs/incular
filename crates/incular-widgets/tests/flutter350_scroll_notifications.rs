//! Mounted counterparts to Flutter 3.50.0's scroll_notification_test.dart.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    DragStartBehavior, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_gestures::PointerEvent;
use incular_scroll::{ScrollController, ScrollNotification, ScrollNotificationType};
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
