//! Paired viewport geometry through the real input and retained layout path.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size,
};
use incular_runtime::Runtime;
use incular_scroll::ScrollPhysics;
use incular_widgets::{
    Directionality, DraggableScrollableController, DraggableScrollableNotification,
    DraggableScrollableSheet, ListView, NotificationListener, ScrollBehavior, ScrollConfiguration,
    Stack, Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const LIST: Key = Key::Value(1200);
const FIRST_ROW: u64 = 1201;

fn sheet(
    minimum: f32,
    maximum: f32,
    initial: f32,
    snapping: bool,
    physics: Option<ScrollPhysics>,
) -> DraggableScrollableSheet<Widget> {
    let mut sheet = DraggableScrollableSheet::new(move |scroll| {
        let mut list = ListView::builder(500, |index| {
            Widget::box_(Size::new(800., 25.), Color::WHITE)
                .with_key(Key::Value(FIRST_ROW + index as u64))
        })
        .controller(scroll.clone())
        .item_extent(25.);
        if let Some(physics) = physics {
            list = list.physics(physics);
        }
        Widget::from(list).with_key(LIST)
    })
    .extents(minimum, maximum, initial);
    if snapping {
        sheet = sheet.snap([], Duration::from_millis(125));
    }
    sheet
}

fn with_direction(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child.into()).into()
}

fn bounds(runtime: &Runtime, key: Key) -> Rect {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(&key).unwrap())
        .unwrap()
}

fn pointer(runtime: &mut Runtime, time: Instant, phase: PointerPhase, position: Offset) {
    let held = matches!(phase, PointerPhase::Down | PointerPhase::Move);
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 2,
            kind: PointerDeviceKind::Touch,
            position,
            phase,
            buttons: if held { PRIMARY_POINTER_BUTTON } else { 0 },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
        },
        time,
    );
}

fn frame(runtime: &mut Runtime, time: Instant) {
    runtime
        .run_frame_at(Constraints::tight(VIEW), time)
        .unwrap();
}

fn drag(runtime: &mut Runtime, start: Instant, start_at: Offset, dy: f32) {
    pointer(runtime, start, PointerPhase::Down, start_at);
    let end = Offset::new(start_at.x, start_at.y + dy);
    pointer(
        runtime,
        start + Duration::from_millis(16),
        PointerPhase::Move,
        end,
    );
    frame(runtime, start + Duration::from_millis(16));
    pointer(
        runtime,
        start + Duration::from_millis(516),
        PointerPhase::Up,
        end,
    );
    frame(runtime, start + Duration::from_millis(516));
    frame(runtime, start + Duration::from_millis(1_016));
}

fn expected(y: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(0., y), Size::new(800., height))
}

#[test]
fn short_and_full_maxima_both_grow_the_sheet_by_the_drag_in_pixels() {
    for maximum in [0.6, 1.] {
        let sheet = sheet(0.25, maximum, 0.25, false, None);
        let controller = sheet.controller();
        let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
        let start = Instant::now();
        frame(&mut runtime, start);
        assert_eq!(bounds(&runtime, LIST), expected(450., 150.));
        let row = bounds(&runtime, Key::Value(FIRST_ROW + 5));
        let drag_from = Offset::new(20., row.origin.y + row.size.height * 0.5);
        drag(
            &mut runtime,
            start + Duration::from_millis(10),
            drag_from,
            -125.,
        );
        let actual = bounds(&runtime, LIST);
        assert!(
            (actual.origin.y - 325.).abs() < 0.001,
            "{maximum}: {actual:?}"
        );
        assert!(
            (actual.size.height - 275.).abs() < 0.001,
            "{maximum}: {actual:?}"
        );
        assert!((controller.pixels().unwrap() - 275.).abs() < 0.001);
    }
}

#[test]
fn a_snapping_sheet_does_not_move_away_from_its_initial_extent() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        let sheet = sheet(0.25, 1., 0.7, true, None);
        let controller = sheet.controller();
        let widget = ScrollConfiguration::new(with_direction(sheet))
            .behavior(ScrollBehavior::new().platform(platform));
        let mut runtime = Runtime::new(widget.into()).unwrap();
        let start = Instant::now();
        for ms in [0, 16, 150, 500, 1_000] {
            frame(&mut runtime, start + Duration::from_millis(ms));
            assert!((controller.size().unwrap() - 0.7).abs() < 1e-6);
            let actual = bounds(&runtime, LIST);
            assert!(
                (actual.size.height - 420.).abs() < 0.001,
                "{platform:?} {ms}: {actual:?}"
            );
            assert!(
                (actual.origin.y - 180.).abs() < 0.001,
                "{platform:?} {ms}: {actual:?}"
            );
        }
    }
}

#[test]
fn disabled_list_physics_prevents_the_drag_from_resizing_the_sheet_until_rebuilt() {
    let controller = DraggableScrollableController::new();
    let scene = |physics| {
        with_direction(sheet(0.25, 1., 0.25, false, physics).with_controller(controller.clone()))
    };
    let mut runtime =
        Runtime::new(scene(Some(ScrollPhysics::clamping().never_scrollable()))).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    let position = Offset::new(20., bounds(&runtime, Key::Value(FIRST_ROW)).origin.y + 12.5);
    drag(
        &mut runtime,
        start + Duration::from_millis(10),
        position,
        -300.,
    );
    assert_eq!(controller.pixels(), Some(150.));
    assert_eq!(bounds(&runtime, LIST), expected(450., 150.));

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(None)).unwrap();
    frame(&mut runtime, start + Duration::from_secs(2));
    drag(
        &mut runtime,
        start + Duration::from_millis(2_010),
        position,
        -300.,
    );
    assert_eq!(controller.pixels(), Some(450.));
    assert_eq!(bounds(&runtime, LIST), expected(150., 450.));
}

#[test]
fn a_controller_cannot_be_stolen_by_a_second_live_sheet() {
    let controller = DraggableScrollableController::new();
    let child = |initial| -> Widget {
        DraggableScrollableSheet::new(|_| Widget::box_(Size::new(50., 50.), Color::WHITE))
            .extents(0.25, 1., initial)
            .with_controller(controller.clone())
            .into()
    };
    let mut runtime = Runtime::new(with_direction(Stack::new([child(0.5), child(0.7)]))).unwrap();
    let error = runtime
        .run_frame_at(Constraints::tight(VIEW), Instant::now())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("cannot attach to multiple sheets"),
        "{error}"
    );
    assert_eq!(
        controller.size(),
        Some(0.5),
        "the first live sheet still owns it"
    );
}

#[test]
fn a_replacement_can_reuse_the_controller_after_the_prior_sheet_is_unmounted() {
    let controller = DraggableScrollableController::new();
    let scene = |key| {
        with_direction(
            Widget::from(sheet(0.25, 1., 0.5, false, None).with_controller(controller.clone()))
                .with_key(Key::Value(key)),
        )
    };
    let mut runtime = Runtime::new(scene(1031)).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    assert_eq!(controller.size(), Some(0.5));

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(1032)).unwrap();
    frame(&mut runtime, start + Duration::from_millis(16));
    assert!(runtime.tree().element_with_key(&Key::Value(1031)).is_none());
    assert!(runtime.tree().element_with_key(&Key::Value(1032)).is_some());
    assert!(controller.jump_to(0.6));
    frame(&mut runtime, start + Duration::from_millis(32));
    assert!((bounds(&runtime, LIST).size.height - 360.).abs() < 0.001);
}

#[test]
fn controller_reports_fractions_and_pixels_through_animation_and_drag() {
    use incular_animation::Curves;

    let sheet = sheet(0.25, 1., 0.5, false, None);
    let controller = sheet.controller();
    assert_eq!(controller.size_to_pixels(0.25), None);
    assert_eq!(controller.pixels_to_size(150.), None);
    let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);

    assert_eq!(controller.size_to_pixels(0.25), Some(150.));
    assert_eq!(controller.pixels_to_size(150.), Some(0.25));
    let mut animation = controller
        .animate_to_with_curve(0.6, Duration::from_millis(200), Curves::LINEAR)
        .unwrap();
    animation.tick(Duration::from_millis(200));
    frame(&mut runtime, t + Duration::from_millis(200));
    assert!((bounds(&runtime, LIST).size.height - 360.).abs() < 0.001);
    assert_eq!(controller.size(), Some(0.6));
    assert!((controller.pixels().unwrap() - 360.).abs() < 0.001);

    let row = bounds(&runtime, Key::Value(FIRST_ROW + 5));
    drag(
        &mut runtime,
        t + Duration::from_millis(210),
        Offset::new(20., row.origin.y + 12.5),
        120.,
    );
    assert!((controller.size().unwrap() - 0.4).abs() < 0.00001);
    assert!((controller.pixels().unwrap() - 240.).abs() < 0.001);
    assert!((bounds(&runtime, LIST).size.height - 240.).abs() < 0.001);
}

#[test]
fn programmatic_motion_stays_current_across_a_retained_rebuild_until_reset() {
    use incular_animation::Curves;

    let controller = DraggableScrollableController::new();
    let scene = |initial| {
        with_direction(sheet(0.25, 1., initial, false, None).with_controller(controller.clone()))
    };
    let mut runtime = Runtime::new(scene(0.5)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);
    let root = runtime.tree().root().unwrap();
    let assert_height = |runtime: &Runtime, height: f32| {
        let actual = bounds(runtime, LIST).size.height;
        assert!((actual - height).abs() < 0.001, "{actual} != {height}");
    };

    assert!(controller.jump_to(0.6));
    frame(&mut runtime, t + Duration::from_millis(16));
    assert_height(&runtime, 360.);
    runtime.schedule_update(root, scene(0.5)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(32));
    assert_height(&runtime, 360.);

    assert!(controller.reset());
    frame(&mut runtime, t + Duration::from_millis(48));
    assert_height(&runtime, 300.);
    let duration = Duration::from_millis(200);
    let mut animation = controller
        .animate_to_with_curve(0.6, duration, Curves::LINEAR)
        .unwrap();
    animation.tick(duration);
    frame(&mut runtime, t + Duration::from_millis(248));
    assert_height(&runtime, 360.);
    runtime.schedule_update(root, scene(0.5)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(264));
    assert_height(&runtime, 360.);

    // A change to the initial property matters on a pristine sheet, but
    // not after even a same-size explicit programmatic takeover.
    assert!(controller.reset());
    runtime.schedule_update(root, scene(0.7)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(280));
    assert_height(&runtime, 420.);
    assert!(!controller.jump_to(0.7));
    runtime.schedule_update(root, scene(0.8)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(296));
    assert_height(&runtime, 420.);
}

#[test]
fn a_sheet_animation_samples_the_explicit_curve_not_the_native_default() {
    use incular_animation::{Curve, Curves};

    let sheet = sheet(0.25, 1., 0.5, false, None);
    let controller = sheet.controller();
    let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);
    let millis = Duration::from_millis;

    let mut linear = controller
        .animate_to_with_curve(0.6, millis(100), Curves::LINEAR)
        .unwrap();
    linear.tick(millis(50));
    frame(&mut runtime, t + millis(50));
    assert!((bounds(&runtime, LIST).size.height - 330.).abs() < 0.001);
    linear.tick(millis(50));
    frame(&mut runtime, t + millis(100));
    assert!((bounds(&runtime, LIST).size.height - 360.).abs() < 0.001);

    let mut interval = controller
        .animate_to_with_curve(0.7, millis(100), Curve::interval(0.5, 1., &Curves::LINEAR))
        .unwrap();
    for (delta, absolute, height) in [(50, 150, 360.), (25, 175, 390.), (25, 200, 420.)] {
        interval.tick(millis(delta));
        frame(&mut runtime, t + millis(absolute));
        assert!((bounds(&runtime, LIST).size.height - height).abs() < 0.001);
    }
}

#[test]
fn releasing_between_snap_points_reaches_both_implied_extent_limits() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        let sheet = sheet(0.25, 1., 0.5, false, None).snap([0.5], Duration::ZERO);
        let controller = sheet.controller();
        let widget = ScrollConfiguration::new(with_direction(sheet))
            .behavior(ScrollBehavior::new().platform(platform));
        let mut runtime = Runtime::new(widget.into()).unwrap();
        let t = Instant::now();
        frame(&mut runtime, t);
        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + Duration::from_millis(10),
            Offset::new(20., row.origin.y + 12.5),
            -240.,
        );
        assert_eq!(controller.size(), Some(1.), "{platform:?}");
        assert_eq!(bounds(&runtime, LIST), expected(0., 600.));

        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + Duration::from_millis(1_100),
            Offset::new(20., row.origin.y + 12.5),
            420.,
        );
        assert_eq!(controller.size(), Some(0.25), "{platform:?}");
        assert_eq!(bounds(&runtime, LIST), expected(450., 150.));
    }
}

#[test]
fn changing_sheet_parameters_updates_geometry_and_resnaps_after_user_motion() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        let controller = DraggableScrollableController::new();
        let scene = |initial, maximum, snap| {
            let mut configured =
                sheet(0.25, maximum, initial, false, None).with_controller(controller.clone());
            if let Some(point) = snap {
                configured = configured.snap([point], Duration::ZERO);
            }
            ScrollConfiguration::new(with_direction(configured))
                .behavior(ScrollBehavior::new().platform(platform))
                .into()
        };
        let mut runtime = Runtime::new(scene(0.5, 1., None)).unwrap();
        let t = Instant::now();
        let ms = Duration::from_millis;
        frame(&mut runtime, t);
        let root = runtime.tree().root().unwrap();
        let check = |runtime: &Runtime, fraction: f32| {
            let height = fraction * VIEW.height;
            let actual = bounds(runtime, LIST);
            assert!(
                (actual.size.height - height).abs() < 0.001,
                "{platform:?}: {actual:?}, expected {fraction}"
            );
            assert!((actual.origin.y - (VIEW.height - height)).abs() < 0.001);
            assert!((controller.size().unwrap() - fraction).abs() < 0.00001);
        };
        check(&runtime, 0.5);
        runtime.schedule_update(root, scene(0.6, 1., None)).unwrap();
        frame(&mut runtime, t + ms(16));
        check(&runtime, 0.6);
        runtime
            .schedule_update(root, scene(0.6, 0.9, None))
            .unwrap();
        frame(&mut runtime, t + ms(32));
        check(&runtime, 0.6);

        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + ms(42),
            Offset::new(20., row.origin.y + 12.5),
            -360.,
        );
        check(&runtime, 0.9);
        runtime
            .schedule_update(root, scene(0.7, 0.8, None))
            .unwrap();
        frame(&mut runtime, t + ms(1_064));
        check(&runtime, 0.8);

        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + ms(1_074),
            Offset::new(20., row.origin.y + 12.5),
            120.,
        );
        check(&runtime, 0.6);
        runtime
            .schedule_update(root, scene(0.5, 0.8, Some(0.5)))
            .unwrap();
        for tick in [2_096, 2_112, 2_176, 2_400] {
            frame(&mut runtime, t + ms(tick));
        }
        check(&runtime, 0.5);

        runtime
            .schedule_update(root, scene(0.5, 0.8, Some(0.6)))
            .unwrap();
        for tick in [2_416, 2_432, 2_496, 2_720] {
            frame(&mut runtime, t + ms(tick));
        }
        check(&runtime, 0.6);
    }
}

#[test]
fn a_fling_reports_the_exact_minimum_through_the_mounted_notification_listener() {
    let inner = Rc::new(RefCell::new(Vec::new()));
    let inner_listeners = inner.clone();
    let outer = Rc::new(RefCell::new(Vec::new()));
    let outer_listeners = outer.clone();
    let sheet = DraggableScrollableSheet::new(move |scroll| {
        let listener = inner_listeners.clone();
        let list = ListView::builder(100, |index| {
            Widget::box_(Size::new(800., 25.), Color::WHITE)
                .with_key(Key::Value(FIRST_ROW + index as u64))
        })
        .controller(scroll.clone())
        .item_extent(25.);
        let list = Widget::from(list).with_key(LIST);
        Widget::from(NotificationListener::new(list).on(
            move |event: &DraggableScrollableNotification| {
                listener.borrow_mut().push(*event);
                false
            },
        ))
    })
    .snap([], Duration::ZERO);
    let controller = sheet.controller();
    let widget = NotificationListener::new(with_direction(sheet)).on(
        move |event: &DraggableScrollableNotification| {
            outer_listeners.borrow_mut().push(*event);
            false
        },
    );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    let start = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, start);

    assert!(inner.borrow().is_empty());
    let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
    let y = row.origin.y + 12.5;
    pointer(
        &mut runtime,
        start + ms(10),
        PointerPhase::Down,
        Offset::new(20., y),
    );
    for (time, displacement) in [(20, 20.), (30, 40.), (40, 60.), (50, 80.), (60, 100.)] {
        pointer(
            &mut runtime,
            start + ms(time),
            PointerPhase::Move,
            Offset::new(20., y + displacement),
        );
    }
    pointer(
        &mut runtime,
        start + ms(61),
        PointerPhase::Up,
        Offset::new(20., y + 100.),
    );
    for time in [62, 78, 110, 140, 500] {
        frame(&mut runtime, start + ms(time));
    }

    assert_eq!(controller.size(), Some(0.25));
    assert_eq!(bounds(&runtime, LIST), expected(450., 150.));
    let inner = inner.borrow();
    let last = inner
        .last()
        .expect("the inner list's actual notification listener");
    assert_eq!(last.extent, 0.25);
    assert_eq!(last.min_extent, 0.25);
    assert_eq!(last.depth, 0);
    assert!(last.should_close_on_min_extent);
    assert_eq!(
        *outer.borrow(),
        *inner,
        "extent changes bubble in FIFO order"
    );
}

#[test]
fn a_sheet_notification_counts_enclosing_viewports_and_stops_when_consumed() {
    use incular_widgets::{SingleChildScrollView, SizedBox};
    use std::cell::Cell;

    let inside = Rc::new(RefCell::new(Vec::new()));
    let outside = Rc::new(RefCell::new(Vec::new()));
    let consume = Rc::new(Cell::new(false));
    let configured = sheet(0.25, 1., 0.5, false, None);
    let controller = configured.controller();
    let inner_capture = inside.clone();
    let inner_consume = consume.clone();
    let inner =
        NotificationListener::new(configured).on(move |event: &DraggableScrollableNotification| {
            inner_capture.borrow_mut().push(*event);
            inner_consume.get()
        });
    let body = SizedBox::new().width(800.).height(600.).child(inner);
    let outer_capture = outside.clone();
    let widget = NotificationListener::new(SingleChildScrollView::new(body)).on(
        move |event: &DraggableScrollableNotification| {
            outer_capture.borrow_mut().push(*event);
            false
        },
    );
    let mut runtime = Runtime::new(with_direction(widget)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);

    assert!(controller.jump_to(0.6));
    assert_eq!(inside.borrow().len(), 1);
    assert_eq!(outside.borrow().len(), 1);
    assert_eq!(inside.borrow()[0].depth, 0);
    assert_eq!(outside.borrow()[0].depth, 1);
    assert_eq!(inside.borrow()[0].extent, outside.borrow()[0].extent);

    consume.set(true);
    assert!(controller.jump_to(0.7));
    assert_eq!(inside.borrow().len(), 2);
    assert_eq!(
        outside.borrow().len(),
        1,
        "consumption stops the same event"
    );
}

#[test]
fn a_sheet_preserves_the_disabled_close_flag_in_notifications_after_rebuild() {
    let controller = DraggableScrollableController::new();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let scene = |marker: Key| {
        let trace = trace.clone();
        let sheet = DraggableScrollableSheet::new(move |scroll| {
            let list = ListView::builder(100, move |index| {
                Widget::box_(Size::new(800., 25.), Color::WHITE)
                    .with_key(Key::Value(FIRST_ROW + index as u64))
            })
            .item_extent(25.)
            .controller(scroll.clone());
            let trace = trace.clone();
            Widget::from(
                NotificationListener::new(Widget::from(list).with_key(marker.clone())).on(
                    move |event: &DraggableScrollableNotification| {
                        trace.borrow_mut().push(*event);
                        false
                    },
                ),
            )
        })
        .with_controller(controller.clone())
        .should_close_on_min_extent(false);
        with_direction(sheet)
    };
    let mut runtime = Runtime::new(scene(LIST)).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);

    let swipe = |runtime: &mut Runtime, base| {
        pointer(runtime, base, PointerPhase::Down, Offset::new(20., 325.));
        for step in 1..=5 {
            pointer(
                runtime,
                base + ms(step * 325),
                PointerPhase::Move,
                Offset::new(20., 325. - step as f32 * 65.),
            );
        }
        pointer(
            runtime,
            base + ms(1_630),
            PointerPhase::Up,
            Offset::new(20., 0.),
        );
        for time in [1_631, 1_647, 1_680, 2_150] {
            frame(runtime, base + ms(time));
        }
    };
    swipe(&mut runtime, t + ms(10));
    assert!(!trace.borrow().last().unwrap().should_close_on_min_extent);
    assert!(controller.jump_to(0.5));
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(Key::Value(4000)))
        .unwrap();
    frame(&mut runtime, t + ms(2_180));
    trace.borrow_mut().clear();
    swipe(&mut runtime, t + ms(2_190));
    assert!(!trace.borrow().last().unwrap().should_close_on_min_extent);
}

#[test]
fn controller_and_actuator_resets_do_not_snap_away_from_the_initial_fraction() {
    use incular_widgets::DraggableScrollableActuator;

    for reset_through_actuator in [false, true] {
        let actuator = DraggableScrollableActuator::new();
        let sheet = sheet(0.25, 1., 0.5, false, None)
            .try_snap([], Duration::ZERO)
            .unwrap();
        let controller = sheet.controller();
        let mut runtime = Runtime::new(with_direction(actuator.clone().with_child(sheet))).unwrap();
        let t = Instant::now();
        let ms = Duration::from_millis;
        frame(&mut runtime, t);
        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + ms(10),
            Offset::new(20., row.origin.y + 12.5),
            -240.,
        );
        assert_eq!(bounds(&runtime, LIST), expected(0., 600.));

        let changed = if reset_through_actuator {
            actuator.reset()
        } else {
            controller.reset()
        };
        assert!(changed);
        for time in [1_030, 1_046, 1_400, 2_000, 3_000] {
            frame(&mut runtime, t + ms(time));
            assert_eq!(controller.size(), Some(0.5));
            assert_eq!(bounds(&runtime, LIST), expected(300., 300.));
        }
    }
}

fn listen_to_sizes(
    controller: &DraggableScrollableController,
) -> (
    Rc<RefCell<Vec<f32>>>,
    incular_core::ChangeNotifierSubscription,
) {
    let sizes = Rc::new(RefCell::new(Vec::new()));
    let sink = sizes.clone();
    let handle = controller.clone();
    let subscription =
        controller.add_listener(move || sink.borrow_mut().push(handle.size().unwrap()));
    (sizes, subscription)
}

fn check_sizes(sizes: &RefCell<Vec<f32>>, expected: &[f32]) {
    let received = std::mem::take(&mut *sizes.borrow_mut());
    assert_eq!(received.len(), expected.len(), "received {received:?}");
    for (observed, expected) in received.into_iter().zip(expected) {
        assert!(
            (observed - expected).abs() < 0.00001,
            "received {observed}, expected {expected}"
        );
    }
}

#[test]
fn size_listeners_only_log_committed_drag_samples_and_controller_commands() {
    use incular_animation::Curves;
    use incular_widgets::DraggableScrollableActuator;

    let actuator = DraggableScrollableActuator::new();
    let sheet = sheet(0.25, 1., 0.5, false, None);
    let controller = sheet.controller();
    let (sizes, _keep_alive) = listen_to_sizes(&controller);
    let mut runtime = Runtime::new(with_direction(actuator.clone().with_child(sheet))).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);
    check_sizes(&sizes, &[]);
    let y = bounds(&runtime, Key::Value(FIRST_ROW + 1)).origin.y + 12.5;
    drag(&mut runtime, t + ms(10), Offset::new(20., y), 60.);
    check_sizes(&sizes, &[0.4]);

    let y = bounds(&runtime, Key::Value(FIRST_ROW + 1)).origin.y + 12.5;
    pointer(
        &mut runtime,
        t + ms(1_050),
        PointerPhase::Down,
        Offset::new(20., y),
    );
    for (time, delta) in [(1_550, -30.), (2_050, -60.)] {
        pointer(
            &mut runtime,
            t + ms(time),
            PointerPhase::Move,
            Offset::new(20., y + delta),
        );
        frame(&mut runtime, t + ms(time));
    }
    pointer(
        &mut runtime,
        t + ms(2_550),
        PointerPhase::Up,
        Offset::new(20., y - 60.),
    );
    frame(&mut runtime, t + ms(2_550));
    check_sizes(&sizes, &[0.45, 0.5]);

    assert!(controller.jump_to(0.6));
    frame(&mut runtime, t + ms(2_566));
    check_sizes(&sizes, &[0.6]);

    let mut animated = controller
        .animate_to_with_curve(1., ms(400), Curves::LINEAR)
        .unwrap();
    for step in 1..=4 {
        animated.tick(ms(100));
        frame(&mut runtime, t + ms(2_566 + step * 100));
    }
    check_sizes(&sizes, &[0.7, 0.8, 0.9, 1.]);

    assert!(actuator.reset());
    frame(&mut runtime, t + ms(2_982));
    check_sizes(&sizes, &[0.5]);
}

#[test]
fn the_same_size_listener_survives_reconfiguration_but_ignores_unchanged_extent() {
    let controller = DraggableScrollableController::new();
    let (sizes, _keep_alive) = listen_to_sizes(&controller);
    let scene = |min, initial| {
        with_direction(sheet(min, 1., initial, false, None).with_controller(controller.clone()))
    };
    let mut runtime = Runtime::new(scene(0.25, 0.5)).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);
    let root = runtime.tree().root().unwrap();
    check_sizes(&sizes, &[]);

    let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
    drag(
        &mut runtime,
        t + ms(10),
        Offset::new(20., row.origin.y + 12.5),
        60.,
    );
    check_sizes(&sizes, &[0.4]);
    runtime.schedule_update(root, scene(0.1, 0.5)).unwrap();
    frame(&mut runtime, t + ms(1_042));
    check_sizes(&sizes, &[]);

    let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
    drag(
        &mut runtime,
        t + ms(1_052),
        Offset::new(20., row.origin.y + 12.5),
        60.,
    );
    check_sizes(&sizes, &[0.3]);
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 640.)), t + ms(2_100))
        .unwrap();
    assert!((controller.pixels().unwrap() - 192.).abs() < 0.001);
    check_sizes(&sizes, &[]);
}

#[test]
fn changing_the_initial_or_minimum_extent_notifies_when_it_changes_the_live_fraction() {
    let controller = DraggableScrollableController::new();
    let (sizes, _keep_alive) = listen_to_sizes(&controller);
    let scene = |min, initial| {
        with_direction(sheet(min, 1., initial, false, None).with_controller(controller.clone()))
    };
    let mut runtime = Runtime::new(scene(0.25, 0.5)).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);
    let root = runtime.tree().root().unwrap();
    check_sizes(&sizes, &[]);
    runtime.schedule_update(root, scene(0.25, 0.6)).unwrap();
    frame(&mut runtime, t + ms(16));
    check_sizes(&sizes, &[0.6]);

    let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
    drag(
        &mut runtime,
        t + ms(26),
        Offset::new(20., row.origin.y + 12.5),
        180.,
    );
    check_sizes(&sizes, &[0.3]);
    runtime.schedule_update(root, scene(0.4, 0.6)).unwrap();
    frame(&mut runtime, t + ms(1_062));
    check_sizes(&sizes, &[0.4]);
}

#[test]
fn a_curve_that_overshoots_below_the_minimum_still_finishes_at_its_target() {
    use incular_animation::Curves;

    let sheet = sheet(0.25, 1., 0.25, false, None);
    let controller = sheet.controller();
    let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);
    assert_eq!(bounds(&runtime, LIST), expected(450., 150.));
    let mut animated = controller
        .animate_to_with_curve(0.6, ms(500), Curves::EASE_IN_OUT_BACK)
        .unwrap();
    animated.tick(ms(100));
    frame(&mut runtime, t + ms(100));
    assert_eq!(bounds(&runtime, LIST), expected(450., 150.));
    animated.tick(ms(400));
    frame(&mut runtime, t + ms(500));
    assert_eq!(controller.size(), Some(0.6));
    assert!((bounds(&runtime, LIST).size.height - 360.).abs() < 0.001);
}

const SHEET_CONTROL: Key = Key::Value(4700);

fn interactive_sheet(
    first: DraggableScrollableController,
    second: Option<DraggableScrollableController>,
    builds: Rc<std::cell::Cell<usize>>,
) -> Widget {
    use incular_widgets::{GestureDetector, StatefulBuilder};
    let selected = Rc::new(std::cell::Cell::new(false));
    let builder = StatefulBuilder::new(move |_, setter| {
        let controller = if selected.get() {
            second.as_ref().unwrap_or(&first)
        } else {
            &first
        };
        let selected = selected.clone();
        let builds = builds.clone();
        let sheet = DraggableScrollableSheet::new(move |scroll| {
            builds.set(builds.get() + 1);
            let selected = selected.clone();
            let setter = setter.clone();
            let list = ListView::builder(500, move |index| {
                let row = Widget::box_(Size::new(800., 25.), Color::WHITE);
                if index == 1 {
                    let selected = selected.clone();
                    let setter = setter.clone();
                    let gesture = GestureDetector::new(row).on_tap(move || {
                        setter.set_state(|| selected.set(true));
                    });
                    Widget::from(gesture).with_key(SHEET_CONTROL)
                } else {
                    row.with_key(Key::Value(FIRST_ROW + index as u64))
                }
            })
            .controller(scroll.clone())
            .item_extent(25.);
            Widget::from(list).with_key(LIST)
        })
        .with_controller(controller.clone())
        .extents(0.25, 1., 0.25)
        .try_snap([0.25, 0.5, 1.], Duration::ZERO)
        .unwrap();
        sheet.into()
    });
    with_direction(builder)
}

fn tap_sheet_control(runtime: &mut Runtime, when: Instant) {
    let rect = bounds(runtime, SHEET_CONTROL);
    let point = Offset::new(20., rect.origin.y + rect.size.height * 0.5);
    pointer(runtime, when, PointerPhase::Down, point);
    pointer(
        runtime,
        when + Duration::from_millis(16),
        PointerPhase::Up,
        point,
    );
    frame(runtime, when + Duration::from_millis(16));
}

#[test]
fn user_gesture_and_release_animation_do_not_rebuild_the_sheet_child() {
    let builds = Rc::new(std::cell::Cell::new(0));
    let controller = DraggableScrollableController::new();
    let mut runtime =
        Runtime::new(interactive_sheet(controller.clone(), None, builds.clone())).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);
    assert_eq!(builds.get(), 1);

    let rect = bounds(&runtime, Key::Value(FIRST_ROW));
    let y = rect.origin.y + 12.5;
    pointer(
        &mut runtime,
        t + ms(10),
        PointerPhase::Down,
        Offset::new(20., y),
    );
    for step in 1..=5 {
        let time = t + ms(10 + step * 200);
        pointer(
            &mut runtime,
            time,
            PointerPhase::Move,
            Offset::new(20., y - step as f32 * 60.),
        );
        frame(&mut runtime, time);
        assert_eq!(builds.get(), 1);
    }
    pointer(
        &mut runtime,
        t + ms(1_015),
        PointerPhase::Up,
        Offset::new(20., y - 300.),
    );
    for time in [1_016, 1_032, 1_100, 1_500] {
        frame(&mut runtime, t + ms(time));
        assert_eq!(builds.get(), 1);
    }
    assert!(controller.size().unwrap() > 0.25);
    tap_sheet_control(&mut runtime, t + ms(1_520));
    assert_eq!(builds.get(), 2);
}

#[test]
fn tapping_a_controller_swap_rebinds_updates_and_invalidates_old_animations() {
    use incular_animation::Curves;
    use incular_widgets::{ClipRect, DraggableAnimationStep};

    for during_animation in [false, true] {
        let first = DraggableScrollableController::new();
        let second = DraggableScrollableController::new();
        let (first_sizes, _keep_first) = listen_to_sizes(&first);
        let (second_sizes, _keep_second) = listen_to_sizes(&second);
        let view = interactive_sheet(first.clone(), Some(second.clone()), Rc::default());
        let mut runtime = Runtime::new(ClipRect::new(view).into()).unwrap();
        let t = Instant::now();
        let ms = Duration::from_millis;
        frame(&mut runtime, t);
        assert!(first.is_attached());
        assert!(!second.is_attached());

        let mut old = if during_animation {
            let mut animation = first
                .animate_to_with_curve(0.5, ms(200), Curves::LINEAR)
                .unwrap();
            animation.tick(Duration::ZERO);
            frame(&mut runtime, t + ms(16));
            Some(animation)
        } else {
            assert!(first.jump_to(0.5));
            frame(&mut runtime, t + ms(16));
            check_sizes(&first_sizes, &[0.5]);
            None
        };
        tap_sheet_control(&mut runtime, t + ms(32));
        assert!(!first.is_attached());
        assert!(second.is_attached());
        if let Some(old) = &mut old {
            assert_eq!(old.tick(ms(200)), DraggableAnimationStep::Interrupted);
            let mut pending = second
                .animate_to_with_curve(1., ms(200), Curves::LINEAR)
                .unwrap();
            pending.tick(Duration::ZERO);
            frame(&mut runtime, t + ms(64));
            let root = runtime.tree().root().unwrap();
            runtime
                .schedule_update(
                    root,
                    ClipRect::new(Widget::box_(Size::ZERO, Color::TRANSPARENT)).into(),
                )
                .unwrap();
            frame(&mut runtime, t + ms(80));
            assert!(!first.is_attached() && !second.is_attached());
            assert_eq!(pending.tick(ms(200)), DraggableAnimationStep::Interrupted);
        } else {
            assert!(second.jump_to(1.));
            frame(&mut runtime, t + ms(64));
            check_sizes(&first_sizes, &[]);
            check_sizes(&second_sizes, &[1.]);
            assert_eq!(bounds(&runtime, LIST).size.height, 600.);
        }
    }
}

#[test]
fn a_retained_sheet_stops_obeying_the_actuator_it_moved_out_of() {
    use incular_widgets::internal::GlobalKey;
    use incular_widgets::{ClipRect, DraggableScrollableActuator};

    let controller = DraggableScrollableController::new();
    let a = DraggableScrollableActuator::new();
    let b = DraggableScrollableActuator::new();
    let key = Key::Global(GlobalKey::new());
    let inner = Rc::new(RefCell::new(None::<incular_scroll::ScrollController>));
    let scene = |location| {
        let sheet = || {
            let seen = inner.clone();
            let sheet = DraggableScrollableSheet::new(move |scroll| {
                *seen.borrow_mut() = Some(scroll.clone());
                ListView::builder(100, |_| Widget::box_(Size::new(800., 50.), Color::WHITE))
                    .controller(scroll.clone())
                    .item_extent(50.)
                    .into()
            })
            .with_controller(controller.clone());
            Widget::from(sheet).with_key(key.clone())
        };
        let panel = |place| {
            ClipRect::new(if location == place {
                sheet()
            } else {
                Widget::box_(Size::ZERO, Color::TRANSPARENT)
            })
        };
        with_direction(Stack::new([
            a.clone().with_child(panel(0)),
            Widget::from(panel(1)),
            b.clone().with_child(panel(2)),
        ]))
    };
    let mut runtime = Runtime::new(scene(0)).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);
    let root = runtime.tree().root().unwrap();
    let element = runtime.tree().element_with_key(&key).unwrap();
    let inner = || inner.borrow().as_ref().unwrap().clone();
    assert!(controller.jump_to(0.7));
    frame(&mut runtime, t + ms(16));
    assert!(inner().jump_to(100.));
    frame(&mut runtime, t + ms(32));

    runtime.schedule_update(root, scene(1)).unwrap();
    frame(&mut runtime, t + ms(48));
    assert_eq!(runtime.tree().element_with_key(&key), Some(element));
    assert_eq!(controller.size(), Some(0.7));
    assert_eq!(inner().offset(), 100.);
    assert!(controller.jump_to(0.8));
    frame(&mut runtime, t + ms(64));
    let changed_by_previous_scope = a.reset();
    frame(&mut runtime, t + ms(80));
    assert_eq!(controller.size(), Some(0.8));
    assert_eq!(inner().offset(), 100.);
    assert!(!changed_by_previous_scope);

    runtime.schedule_update(root, scene(2)).unwrap();
    frame(&mut runtime, t + ms(96));
    assert_eq!(runtime.tree().element_with_key(&key), Some(element));
    assert_eq!(controller.size(), Some(0.8));
    assert_eq!(inner().offset(), 100.);
    assert!(!a.reset());
    frame(&mut runtime, t + ms(112));
    assert_eq!(controller.size(), Some(0.8));
    assert_eq!(inner().offset(), 100.);
    assert!(b.reset());
    frame(&mut runtime, t + ms(128));
    assert_eq!(controller.size(), Some(0.5));
    assert_eq!(inner().offset(), 0.);
    // The Rust API reports whether something changed, independently of
    // Flutter's scope-notifier acknowledgement.
    assert!(!b.reset());
}

const BACK_BUTTON: Key = Key::Value(121_100);
const LABEL_BASE: u64 = 121_200;

struct SheetRouting {
    runtime: Runtime,
    extent: DraggableScrollableController,
    scroll: Rc<RefCell<Option<incular_widgets::ScrollController>>>,
    clicks: Rc<std::cell::Cell<usize>>,
    time: Instant,
}

impl SheetRouting {
    fn new(platform: TargetPlatform, item_count: usize, initial: f32) -> Self {
        Self::configure(platform, item_count, initial, |sheet| sheet)
    }

    fn configure(
        platform: TargetPlatform,
        item_count: usize,
        initial: f32,
        configure: impl FnOnce(
            DraggableScrollableSheet<Widget>,
        ) -> DraggableScrollableSheet<Widget>,
    ) -> Self {
        use incular_widgets::{GestureDetector, SizedBox, Text};

        let clicks = Rc::new(std::cell::Cell::new(0));
        let behind = GestureDetector::new(
            Widget::box_(Size::new(80., 14.), Color::WHITE).with_key(BACK_BUTTON),
        )
        .on_tap({
            let clicks = clicks.clone();
            move || clicks.set(clicks.get() + 1)
        });
        let scroll = Rc::new(RefCell::new(None));
        let fitted = DraggableScrollableSheet::new({
            let scroll = scroll.clone();
            move |controller| {
                *scroll.borrow_mut() = Some(controller.clone());
                // Match the pinned test's default 14 px Ahem row height.
                let list = ListView::builder(item_count, |index| {
                    Widget::from(
                        SizedBox::new()
                            .height(14.)
                            .child(Text::new(format!("Item {index}"))),
                    )
                    .with_key(Key::Value(LABEL_BASE + index as u64))
                })
                .controller(controller.clone());
                Widget::from(list).with_key(LIST)
            }
        })
        .extents(0.25, 1., initial);
        let fitted = configure(fitted);
        let extent = fitted.controller();
        let scene = with_direction(
            ScrollConfiguration::new(Stack::new([Widget::from(behind), Widget::from(fitted)]))
                .behavior(ScrollBehavior::new().platform(platform).scrollbars(false)),
        );
        let mut runtime = Runtime::new(scene).unwrap();
        runtime.set_environment(incular_config::RuntimeEnvironment {
            viewport: VIEW,
            scale_factor: 3.,
            ..Default::default()
        });
        let time = Instant::now();
        frame(&mut runtime, time);
        Self {
            runtime,
            extent,
            scroll,
            clicks,
            time,
        }
    }

    fn rect(&self, index: usize) -> Option<Rect> {
        let tree = self.runtime.tree();
        let row = tree.element_with_key(&Key::Value(LABEL_BASE + index as u64))?;
        tree.element_bounds(row)
    }

    fn check_visible(&self, yes: &[usize], no: &[usize]) {
        let list = bounds(&self.runtime, LIST);
        for (expected, rows) in [(true, yes), (false, no)] {
            for &i in rows {
                assert_eq!(
                    self.rect(i).is_some_and(|row| row.intersects(list)),
                    expected,
                    "row {i} visibility at extent {:?}, inner offset {}",
                    self.extent.pixels(),
                    self.offset()
                );
            }
        }
    }

    fn offset(&self) -> f32 {
        self.scroll.borrow().as_ref().unwrap().offset()
    }

    fn tap_background(&mut self) {
        let p = Offset::new(40., 7.);
        pointer(&mut self.runtime, self.time, PointerPhase::Down, p);
        self.time += Duration::from_millis(10);
        pointer(&mut self.runtime, self.time, PointerPhase::Up, p);
        self.time += Duration::from_millis(10);
        frame(&mut self.runtime, self.time);
    }

    fn drag_from_row(&mut self, index: usize, dy: f32) {
        let origin = self.rect(index).unwrap();
        self.drag_from(
            Offset::new(400., origin.origin.y + origin.size.height * 0.5),
            dy,
        );
    }

    fn drag_from(&mut self, point: Offset, dy: f32) {
        self.time += Duration::from_millis(20);
        pointer(&mut self.runtime, self.time, PointerPhase::Down, point);
        pointer(
            &mut self.runtime,
            self.time,
            PointerPhase::Move,
            point + Offset::new(0., dy.signum() * 20.),
        );
        pointer(
            &mut self.runtime,
            self.time,
            PointerPhase::Move,
            point + Offset::new(0., dy),
        );
        self.time += Duration::from_millis(500);
        pointer(
            &mut self.runtime,
            self.time,
            PointerPhase::Up,
            point + Offset::new(0., dy),
        );
        frame(&mut self.runtime, self.time);
        for _ in 0..180 {
            self.time += Duration::from_millis(16);
            frame(&mut self.runtime, self.time);
            if !self.scroll.borrow().as_ref().unwrap().is_scrolling() {
                return;
            }
        }
        panic!("draggable sheet did not settle");
    }
}

const ALL_PLATFORMS: [TargetPlatform; 6] = [
    TargetPlatform::Android,
    TargetPlatform::Fuchsia,
    TargetPlatform::Ios,
    TargetPlatform::Linux,
    TargetPlatform::MacOs,
    TargetPlatform::Windows,
];

#[test]
fn partial_sheet_growth_keeps_the_background_button_interactive() {
    for platform in ALL_PLATFORMS {
        let mut trial = SheetRouting::new(platform, 100, 0.5);
        trial.tap_background();
        assert_eq!(trial.clicks.get(), 1);
        trial.check_visible(&[1, 21], &[31]);
        trial.drag_from_row(1, -200.);
        trial.tap_background();
        assert_eq!(trial.clicks.get(), 2, "{platform:?}");
        trial.check_visible(&[1, 21, 31], &[]);
        assert!(trial.extent.size().unwrap() < 1.);
        assert_eq!(trial.offset(), 0.);
    }
}

#[test]
fn a_downward_drag_on_a_partial_sheet_collapses_it_to_its_minimum() {
    for platform in ALL_PLATFORMS {
        let mut trial = SheetRouting::new(platform, 100, 0.5);
        trial.check_visible(&[1, 21], &[36]);
        trial.drag_from_row(1, 325.);
        trial.check_visible(&[1], &[21, 36]);
        assert_eq!(trial.extent.size(), Some(0.25), "{platform:?}");
        assert_eq!(trial.offset(), 0.);
    }
}

#[test]
fn fitted_content_still_lets_the_sheet_grow_and_shrink() {
    for platform in ALL_PLATFORMS {
        let mut trial = SheetRouting::new(platform, 30, 0.25);
        trial.check_visible(&[1], &[29]);
        trial.drag_from_row(1, -325.);
        trial.check_visible(&[1, 29], &[]);
        assert_eq!(trial.offset(), 0., "{platform:?}");
        trial.drag_from_row(1, 325.);
        trial.check_visible(&[1], &[29]);
        assert_eq!(trial.extent.size(), Some(0.25));
    }
}

#[test]
fn a_single_drag_expands_then_scrolls_and_the_reverse_reopens_background_input() {
    for platform in ALL_PLATFORMS {
        let mut trial = SheetRouting::new(platform, 100, 0.5);
        trial.tap_background();
        assert_eq!(trial.clicks.get(), 1);
        trial.check_visible(&[1, 21], &[36]);
        trial.drag_from_row(1, -325.);
        assert_eq!(trial.extent.size(), Some(1.), "{platform:?}");
        // Flutter's two-move drag uses the final sample to grow the
        // sheet to its limit. Only a later sample scrolls the list.
        assert_eq!(trial.offset(), 0.);
        trial.tap_background();
        assert_eq!(trial.clicks.get(), 1);
        trial.check_visible(&[1, 21, 36], &[]);
        trial.drag_from(Offset::new(20., 20.), 325.);
        trial.tap_background();
        assert_eq!(trial.clicks.get(), 2);
        trial.check_visible(&[1, 18], &[36]);
        assert_eq!(trial.offset(), 0.);
    }
}

#[test]
fn replacing_scrollbar_behavior_mid_drag_keeps_a_draggable_sheet_attached() {
    use incular_config::Alignment;
    use incular_widgets::{Align, SizedBox, Text};

    let extent = DraggableScrollableController::new();
    let snapshots = Rc::new(RefCell::new(Vec::new()));
    let scene = |scrollbars| {
        let snapshots = snapshots.clone();
        let sheet = DraggableScrollableSheet::new(move |scroll| {
            snapshots.borrow_mut().push((scrollbars, scroll.clone()));
            let list = ListView::builder(100, |i| {
                Widget::from(
                    SizedBox::new()
                        .height(100.)
                        .child(Text::new(format!("Item {i}"))),
                )
                .with_key(Key::Value(LABEL_BASE + i as u64))
            })
            .controller(scroll.clone())
            .physics(ScrollPhysics::BOUNCING);
            ScrollConfiguration::new(Widget::from(list).with_key(LIST))
                .behavior(ScrollBehavior::new().scrollbars(scrollbars))
                .into()
        })
        .expand(false)
        .extents(0.2, 0.9, 0.7)
        .with_controller(extent.clone());
        with_direction(Align::new(Alignment::BOTTOM_CENTER, sheet))
    };

    let at = Instant::now();
    let mut runtime = Runtime::new(scene(true)).unwrap();
    frame(&mut runtime, at);
    assert_eq!(extent.pixels(), Some(420.));
    let item = bounds(&runtime, Key::Value(LABEL_BASE + 1));
    let start = Offset::new(20., item.origin.y + item.size.height / 2.);
    pointer(&mut runtime, at, PointerPhase::Down, start);
    pointer(
        &mut runtime,
        at + Duration::from_millis(16),
        PointerPhase::Move,
        start + Offset::new(0., 100.),
    );
    frame(&mut runtime, at + Duration::from_millis(16));
    let partial = extent.pixels().unwrap();
    assert!(partial < 420. && partial > 120.);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(false)).unwrap();
    frame(&mut runtime, at + Duration::from_millis(32));
    assert_eq!(extent.pixels(), Some(partial));
    let after = snapshots.borrow().last().cloned().unwrap();
    assert!(!after.0 && after.1.has_clients() && extent.is_attached());
    let origin = snapshots.borrow().first().cloned().unwrap();
    assert!(origin.0);
    assert_eq!(
        origin.1, after.1,
        "native position is retained across the behavior update"
    );

    let end = start + Offset::new(0., 200.);
    pointer(
        &mut runtime,
        at + Duration::from_millis(48),
        PointerPhase::Move,
        end,
    );
    pointer(
        &mut runtime,
        at + Duration::from_millis(620),
        PointerPhase::Up,
        end,
    );
    frame(&mut runtime, at + Duration::from_millis(636));
    frame(&mut runtime, at + Duration::from_millis(1136));
    assert!(extent.pixels().unwrap() < partial);
    assert!(!after.1.is_scrolling());
}

impl SheetRouting {
    fn fling_from_row(&mut self, index: usize, dy: f32, speed: f32, settle: bool) {
        let row = self.rect(index).unwrap();
        self.fling_from(
            Offset::new(400., row.origin.y + row.size.height / 2.),
            dy,
            speed,
            settle,
        );
    }

    fn fling_from(&mut self, at: Offset, dy: f32, speed: f32, settle: bool) {
        self.time += Duration::from_millis(20);
        let start = self.time;
        let step = f64::from(dy.abs()) * 1e6 / (50. * f64::from(speed));
        pointer(&mut self.runtime, start, PointerPhase::Down, at);
        let mut last_frame = 0;
        for i in 0..=50 {
            let stamp = (f64::from(i) * step).round() as u64;
            pointer(
                &mut self.runtime,
                start + Duration::from_micros(stamp),
                PointerPhase::Move,
                at + Offset::new(0., dy * i as f32 / 50.),
            );
            let next = (f64::from(i + 1) * step) as u64;
            if next - last_frame > 16_000 {
                frame(&mut self.runtime, start + Duration::from_micros(next));
                last_frame = next;
            }
        }
        self.time = start + Duration::from_micros((51. * step).round() as u64);
        pointer(
            &mut self.runtime,
            self.time,
            PointerPhase::Up,
            at + Offset::new(0., dy),
        );
        if settle {
            self.settle_fling();
        }
    }

    fn settle_fling(&mut self) {
        for tick in 1..=500 {
            self.time += Duration::from_millis(16);
            frame(&mut self.runtime, self.time);
            // Even a Flutter settle with no existing frame pumps once.
            if !self.runtime.frame_requested() {
                return;
            }
            assert_ne!(tick, 500, "sheet fling still requests frames");
        }
    }
}

#[test]
fn a_gentle_fling_leaves_the_background_interactive() {
    for platform in ALL_PLATFORMS {
        let mut sheet = SheetRouting::new(platform, 100, 0.5);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 1);
        sheet.check_visible(&[1, 21], &[36, 70]);
        sheet.fling_from_row(1, -200., 350., true);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 2, "{platform:?}");
        sheet.check_visible(&[1, 21, 36], &[70]);
    }
}

#[test]
fn a_strong_fling_hands_motion_to_the_list_at_full_height() {
    for platform in ALL_PLATFORMS {
        let mut sheet = SheetRouting::new(platform, 100, 0.5);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 1);
        sheet.check_visible(&[1, 21], &[70]);
        sheet.fling_from_row(1, -200., 2_000., true);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 1, "{platform:?}");
        let row = if platform == TargetPlatform::MacOs {
            40
        } else {
            70
        };
        sheet.check_visible(&[row], &[1, 21]);
        assert_eq!(sheet.extent.size(), Some(1.), "{platform:?}");
        assert!(sheet.offset() > 0.);
    }
}

#[test]
fn a_downward_fling_on_the_partial_sheet_reaches_minimum() {
    for platform in ALL_PLATFORMS {
        let mut sheet = SheetRouting::new(platform, 100, 0.5);
        sheet.check_visible(&[1, 21], &[36]);
        sheet.fling_from_row(1, 325., 2_000., true);
        sheet.check_visible(&[1], &[21, 36]);
        assert_eq!(sheet.extent.size(), Some(0.25), "{platform:?}");
    }
}

#[test]
fn reverse_flings_scroll_the_list_before_moving_the_sheet() {
    for platform in ALL_PLATFORMS {
        let mut sheet = SheetRouting::new(platform, 100, 0.5);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 1);
        sheet.check_visible(&[1, 21], &[70]);
        sheet.fling_from_row(1, -200., 2_000., true);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 1, "{platform:?}");
        let row = if platform == TargetPlatform::MacOs {
            40
        } else {
            70
        };
        sheet.check_visible(&[row], &[1, 21]);
        sheet.fling_from_row(row, 200., 2_000., true);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 1, "{platform:?}");
        sheet.check_visible(&[1, 21], &[70]);

        sheet.fling_from_row(1, 200., 2_000., true);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 2, "{platform:?}");
        sheet.check_visible(&[1], &[21, 70]);
    }
}

#[test]
fn disposing_a_rebounding_sheet_stops_requesting_frames_and_detaches_both_controllers() {
    use incular_config::Alignment;
    use incular_widgets::{Align, SizedBox, Text};

    let scroll = Rc::new(RefCell::new(None));
    let sheet = DraggableScrollableSheet::new({
        let scroll = scroll.clone();
        move |controller| {
            *scroll.borrow_mut() = Some(controller.clone());
            let rows = ListView::builder(100, |i| {
                Widget::from(
                    SizedBox::new()
                        .height(100.)
                        .child(Text::new(format!("Item {i}"))),
                )
                .with_key(Key::Value(LABEL_BASE + i as u64))
            })
            .controller(controller.clone())
            .physics(ScrollPhysics::BOUNCING);
            Widget::from(rows).with_key(LIST)
        }
    })
    .extents(0.2, 0.9, 0.8)
    .expand(false);
    let extent = sheet.controller();
    let runtime =
        Runtime::new(with_direction(Align::new(Alignment::BOTTOM_CENTER, sheet))).unwrap();
    let mut trial = SheetRouting {
        runtime,
        extent,
        scroll,
        clicks: Rc::new(std::cell::Cell::new(0)),
        time: Instant::now(),
    };
    frame(&mut trial.runtime, trial.time);
    trial.fling_from_row(1, 50., 10_000., false);
    for _ in 0..22 {
        trial.time += Duration::from_millis(10);
        frame(&mut trial.runtime, trial.time);
    }

    let scroll = trial.scroll.borrow().as_ref().unwrap().clone();
    assert!(scroll.has_clients() && trial.extent.is_attached());
    let root = trial.runtime.tree().root().unwrap();
    trial
        .runtime
        .schedule_update(root, with_direction(SizedBox::shrink()))
        .unwrap();
    for _ in 0..2 {
        trial.time += Duration::from_millis(16);
        frame(&mut trial.runtime, trial.time);
    }
    assert!(!scroll.has_clients());
    assert!(!trial.extent.is_attached());
    assert!(!trial.runtime.frame_requested());
}
#[test]
fn a_reversed_drag_interrupts_the_sheet_fling_before_list_handoff() {
    for platform in ALL_PLATFORMS {
        let mut sheet = SheetRouting::new(platform, 100, 0.5);
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 1);
        sheet.check_visible(&[1], &[31, 70]);

        sheet.fling_from_row(1, -200., 2_000., false);
        // WidgetTester.tap does not pump the already scheduled fling.
        let background = Offset::new(40., 7.);
        pointer(
            &mut sheet.runtime,
            sheet.time,
            PointerPhase::Down,
            background,
        );
        sheet.time += Duration::from_millis(10);
        pointer(&mut sheet.runtime, sheet.time, PointerPhase::Up, background);
        assert_eq!(sheet.clicks.get(), 2, "{platform:?}");
        sheet.check_visible(&[1, 31], &[70]);

        sheet.drag_from(Offset::new(0., 200.), 200.);
        sheet.settle_fling();
        sheet.tap_background();
        assert_eq!(sheet.clicks.get(), 3, "{platform:?}");
        sheet.check_visible(&[1], &[31, 70]);
        assert_eq!(sheet.offset(), 0.);
    }
}

#[test]
fn removing_the_tree_before_the_release_frame_does_not_leave_a_running_sheet() {
    let mut sheet = SheetRouting::new(TargetPlatform::Android, 100, 0.5);
    sheet.fling_from(Offset::new(0., 325.), 325., 200., false);
    let position = sheet.scroll.borrow().as_ref().unwrap().clone();
    assert!(position.has_clients());
    let root = sheet.runtime.tree().root().unwrap();
    sheet
        .runtime
        .schedule_update(root, with_direction(incular_widgets::SizedBox::shrink()))
        .unwrap();
    sheet.time += Duration::from_millis(16);
    frame(&mut sheet.runtime, sheet.time);
    sheet.time += Duration::from_millis(16);
    frame(&mut sheet.runtime, sheet.time);
    assert!(!position.has_clients());
    assert!(!sheet.extent.is_attached());
    assert!(!sheet.runtime.frame_requested());
}

#[test]
fn stationary_drags_choose_the_nearer_snap_point_at_both_durations() {
    for platform in ALL_PLATFORMS {
        for duration in [Duration::ZERO, Duration::from_secs(2)] {
            let mut trial = SheetRouting::configure(platform, 100, 0.5, |sheet| {
                sheet.try_snap([0.25, 0.5, 0.75, 1.], duration).unwrap()
            });
            for (dy, expected) in [(-210., 0.75), (-120., 1.), (60., 1.), (270., 0.5)] {
                trial.drag_from_row(1, dy);
                trial.settle_fling();
                assert_eq!(
                    trial.extent.size(),
                    Some(expected),
                    "{platform:?} {duration:?} dy={dy}"
                );
            }
            trial.fling_from_row(1, 60., 1., true);
            assert_eq!(trial.extent.size(), Some(0.5), "{platform:?} {duration:?}");
        }
    }
}

#[test]
fn omitted_and_empty_snap_sizes_both_provide_the_extent_limits() {
    for platform in ALL_PLATFORMS {
        for use_explicit in [false, true] {
            let mut trial = SheetRouting::configure(platform, 100, 0.5, |sheet| {
                if use_explicit {
                    sheet.try_snap([], Duration::ZERO).unwrap()
                } else {
                    sheet.snap([], Duration::ZERO)
                }
            });
            trial.drag_from_row(1, -240.);
            trial.settle_fling();
            assert_eq!(trial.extent.size(), Some(1.), "{platform:?}");
            trial.drag_from_row(1, 420.);
            trial.settle_fling();
            assert_eq!(trial.extent.size(), Some(0.25), "{platform:?}");
        }
    }
}

#[test]
fn a_fling_selects_the_snap_target_in_the_direction_of_momentum() {
    for platform in ALL_PLATFORMS {
        let mut trial = SheetRouting::configure(platform, 100, 0.5, |sheet| {
            sheet.try_snap([0.5, 0.75], Duration::ZERO).unwrap()
        });
        trial.fling_from_row(1, -60., 1_000., true);
        assert_eq!(trial.extent.size(), Some(0.75), "{platform:?}");
        trial.fling_from_row(1, 180., 1_000., true);
        assert_eq!(trial.extent.size(), Some(0.25), "{platform:?}");
    }
}

impl SheetRouting {
    fn step(&mut self, millis: u64) {
        self.time += Duration::from_millis(millis);
        frame(&mut self.runtime, self.time);
    }

    fn move_linearly(&self, size: f32) -> incular_widgets::DraggableSizeAnimation {
        self.extent
            .animate_to_with_curve(
                size,
                Duration::from_millis(200),
                incular_animation::Curve::Linear,
            )
            .expect("live programmatic sheet")
    }

    fn check_size(&self, expected: f32) {
        assert!(
            (self.extent.size().unwrap() - expected).abs() < 1e-6,
            "sheet extent {:?}, wanted {expected}",
            self.extent.size()
        );
        assert!((bounds(&self.runtime, LIST).size.height / 600. - expected).abs() < 1e-6);
    }
}

#[test]
fn mounted_jumps_and_driven_extents_clamp_and_preserve_the_inner_offset() {
    for animate in [false, true] {
        let mut trial = SheetRouting::new(TargetPlatform::Android, 100, 0.5);
        let command = |trial: &mut SheetRouting, target| {
            if animate {
                let _ = trial.move_linearly(target); // Runtime advances the command after the handle is dropped.
            } else {
                assert!(trial.extent.jump_to(target));
            }
            let mut frames = 0;
            loop {
                frames += 1;
                trial.time += Duration::from_millis(100);
                frame(&mut trial.runtime, trial.time);
                if !trial.runtime.frame_requested() {
                    break;
                }
                assert!(frames < 8);
            }
            frames
        };

        let expected_pumps = if animate { 3 } else { 1 };
        assert_eq!(command(&mut trial, 0.6), expected_pumps);
        trial.check_size(0.6);
        trial.check_visible(&[1, 20], &[70]);
        assert_eq!(command(&mut trial, 0.4), expected_pumps);
        trial.check_size(0.4);
        trial.check_visible(&[1], &[20, 70]);

        trial.fling_from_row(1, -600., 100., true);
        trial.check_size(1.);
        trial.check_visible(&[20], &[1, 70]);
        let child_offset = trial.offset();
        assert!(child_offset > 0.);
        assert_eq!(command(&mut trial, 0.8), expected_pumps);
        trial.check_size(0.8);
        trial.check_visible(&[20], &[1, 70]);
        assert_eq!(trial.offset(), child_offset);

        command(&mut trial, 0.5);
        assert_eq!(command(&mut trial, 0.), expected_pumps);
        trial.check_size(0.25);
    }
}

#[test]
fn sheet_animate_to_cancels_a_previous_inner_ballistic_without_moving_its_pixels() {
    let mut trial = SheetRouting::new(TargetPlatform::Android, 100, 0.5);
    trial.fling_from(Offset::new(0., 300.), -300., 2_000., false);
    trial.step(1_000);
    trial.check_size(1.);
    trial.check_visible(&[1], &[]);
    let child_offset = trial.offset();

    let _ = trial.move_linearly(0.9);
    trial.settle_fling();
    trial.check_size(0.9);
    trial.check_visible(&[1], &[]);
    assert_eq!(trial.offset(), child_offset);
}

#[test]
fn real_drag_cancels_a_programmatic_sheet_animation_at_its_current_fraction() {
    use incular_widgets::DraggableAnimationStep;
    let mut trial = SheetRouting::new(TargetPlatform::Android, 100, 0.5);
    let mut animation = trial.move_linearly(1.);
    trial.step(0);
    trial.step(100);
    trial.check_size(0.75);
    trial.drag_from_row(1, 60.);
    trial.settle_fling();
    trial.check_size(0.65);
    assert_eq!(
        animation.tick(Duration::from_secs(1)),
        DraggableAnimationStep::Interrupted
    );
}

#[test]
fn a_new_animation_then_jump_each_interrupts_the_previous_ticker() {
    use incular_widgets::DraggableAnimationStep;
    let mut trial = SheetRouting::new(TargetPlatform::Android, 100, 0.5);
    let mut first = trial.move_linearly(1.);
    trial.step(0);
    trial.step(100);
    trial.check_size(0.75);

    let mut next = trial.move_linearly(0.25);
    trial.step(0);
    trial.step(100);
    trial.check_size(0.5);
    assert_eq!(
        first.tick(Duration::ZERO),
        DraggableAnimationStep::Interrupted
    );

    assert!(trial.extent.jump_to(0.6));
    trial.settle_fling();
    trial.check_size(0.6);
    assert_eq!(
        next.tick(Duration::ZERO),
        DraggableAnimationStep::Interrupted
    );
    assert!(!trial.runtime.frame_requested());
}

#[test]
fn detaching_a_sheet_during_animate_to_cancels_its_frame_clock() {
    use incular_widgets::{DraggableAnimationStep, SizedBox};
    let mut trial = SheetRouting::new(TargetPlatform::Android, 100, 0.5);
    let mut motion = trial.move_linearly(0.);
    trial.step(0);
    assert!(trial.runtime.frame_requested());
    let root = trial.runtime.tree().root().unwrap();
    trial
        .runtime
        .schedule_update(root, with_direction(SizedBox::shrink()))
        .unwrap();
    trial.step(16);
    trial.step(16);
    assert!(!trial.extent.is_attached());
    assert!(!trial.runtime.frame_requested());
    assert_eq!(
        motion.tick(Duration::ZERO),
        DraggableAnimationStep::Interrupted
    );
}

#[test]
fn manually_ticking_can_take_over_after_the_mounted_clock_has_advanced() {
    use incular_widgets::DraggableAnimationStep;
    let mut trial = SheetRouting::new(TargetPlatform::Android, 100, 0.5);
    let mut animation = trial.move_linearly(1.);
    trial.step(0);
    trial.step(100);
    trial.check_size(0.75);
    assert_eq!(
        animation.tick(Duration::from_millis(50)),
        DraggableAnimationStep::Active
    );
    trial.step(300);
    trial.check_size(0.875);
    assert_eq!(
        animation.tick(Duration::from_millis(50)),
        DraggableAnimationStep::Completed
    );
    trial.step(16);
    trial.check_size(1.);
}

#[test]
fn attachment_gate_returns_no_values_until_a_sheet_is_mounted() {
    let controller = DraggableScrollableController::new();
    assert!(!controller.is_attached());
    assert_eq!(controller.size(), None);
    assert_eq!(controller.pixels(), None);
    assert_eq!(controller.size_to_pixels(0.), None);
    assert_eq!(controller.pixels_to_size(0.), None);
    assert!(!controller.jump_to(0.1));
    assert!(
        controller
            .animate_to(0.5, Duration::from_millis(1))
            .is_none()
    );

    let scene =
        with_direction(sheet(0.4, 1., 0.5, false, None).with_controller(controller.clone()));
    let mut runtime = Runtime::new(scene).unwrap();
    let at = Instant::now();
    frame(&mut runtime, at);
    assert!(controller.is_attached());
    assert_eq!(controller.size(), Some(0.5));
    assert_eq!(controller.pixels(), Some(300.));
    assert_eq!(controller.size_to_pixels(0.4), Some(240.));
    assert_eq!(controller.pixels_to_size(240.), Some(0.4));

    // Pinned Dart asserts for these invalid arguments. Incular's typed
    // position clamps and defines a zero-duration command as immediate.
    assert!(controller.jump_to(-1.));
    assert_eq!(controller.size(), Some(0.4));
    assert!(controller.jump_to(1.1));
    assert_eq!(controller.size(), Some(1.));
    let low = controller
        .animate_to(-1., Duration::from_millis(1))
        .unwrap();
    assert_eq!(low.target(), 0.4);
    let high = controller
        .animate_to(1.1, Duration::from_millis(1))
        .unwrap();
    assert_eq!(high.target(), 1.);
    let zero = controller.animate_to(0.5, Duration::ZERO).unwrap();
    assert_eq!(zero.target(), 0.5);
    frame(&mut runtime, at + Duration::from_millis(16));
    assert_eq!(controller.size(), Some(0.5));
}

#[cfg(debug_assertions)]
#[test]
fn draggable_controller_reports_one_creation_and_disposal_for_its_shared_owner() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};

    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "DraggableScrollableController" {
                events.borrow_mut().push(event);
            }
        }
    });
    let controller = DraggableScrollableController::new();
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(events.borrow()[0].kind, ObjectEventKind::Created);
    let clone = controller.clone();
    drop(controller);
    assert_eq!(events.borrow().len(), 1);
    drop(clone);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
}

#[test]
fn sheet_and_inner_scroll_use_the_correct_notification_streams() {
    use incular_scroll::{ScrollNotification, ScrollNotificationType};
    use incular_widgets::{SizedBox, Text};

    for (start_at, dy, scroll_expected) in [
        (
            None,
            -200.,
            vec![ScrollNotificationType::Start, ScrollNotificationType::End],
        ),
        (Some(Offset::new(0., 325.)), -325., {
            use ScrollNotificationType::{End, Start, Update, UserScroll};
            let mut expected = vec![Start, UserScroll];
            expected.extend([Update; 5]);
            expected.extend([End, UserScroll]);
            expected
        }),
    ] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let extents = Rc::new(RefCell::new(Vec::new()));
        let scroll = Rc::new(RefCell::new(None));
        let sheet = DraggableScrollableSheet::new({
            let events = events.clone();
            let extents = extents.clone();
            let scroll = scroll.clone();
            move |position| {
                *scroll.borrow_mut() = Some(position.clone());
                let list = Widget::from(
                    ListView::builder(100, |index| {
                        Widget::from(
                            SizedBox::new()
                                .height(14.)
                                .child(Text::new(format!("Item {index}"))),
                        )
                        .with_key(Key::Value(LABEL_BASE + index as u64))
                    })
                    .controller(position.clone()),
                )
                .with_key(LIST);
                NotificationListener::new(NotificationListener::new(list).on({
                    let extents = extents.clone();
                    move |event: &DraggableScrollableNotification| {
                        extents.borrow_mut().push((event.extent, event.should_close_on_min_extent));
                        false
                    }
                }))
                .on({
                    let events = events.clone();
                    move |event: &ScrollNotification| {
                        if event.kind != ScrollNotificationType::Metrics {
                            events.borrow_mut().push(event.kind);
                        }
                        false
                    }
                })
                .into()
            }
        })
        .extents(0.25, 1., 0.5)
        .should_close_on_min_extent(false);
        let extent = sheet.controller();
        let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
        runtime.set_environment(incular_config::RuntimeEnvironment {
            viewport: VIEW,
            scale_factor: 3.,
            ..Default::default()
        });
        let mut trial = SheetRouting {
            runtime,
            extent,
            scroll,
            clicks: Rc::new(std::cell::Cell::new(0)),
            time: Instant::now(),
        };
        frame(&mut trial.runtime, trial.time);
        if let Some(start_at) = start_at {
            trial.fling_from(start_at, dy, 200., false);
        } else {
            trial.fling_from_row(1, dy, 200., false);
        }
        // Flutter pumpAndSettle samples the released ballistic every 100 ms.
        // Counting updates against a 16 ms display cadence changes the trace.
        for tick in 1..=40 {
            trial.step(100);
            if !trial.runtime.frame_requested() {
                break;
            }
            assert_ne!(tick, 40, "sheet did not settle");
        }
        let observed_extents = extents.borrow();
        assert!(!observed_extents.is_empty());
        assert!(observed_extents.iter().all(|(_, close)| !close));
        assert_eq!(
            events.borrow().as_slice(),
            scroll_expected.as_slice(),
            "route at {start_at:?}"
        );
    }
}

#[test]
fn attaching_a_builder_that_initially_ignored_the_sheet_controller_is_safe() {
    for platform in ALL_PLATFORMS {
        attaching_a_sheet_controller_case(platform);
    }
}

fn attaching_a_sheet_controller_case(platform: TargetPlatform) {
    use incular_widgets::SizedBox;

    let sheet = DraggableScrollableController::new();
    let actual = Rc::new(RefCell::new(None));
    let scene = |connect| {
        let actual = actual.clone();
        let content = DraggableScrollableSheet::new(move |scroll| {
            *actual.borrow_mut() = Some(scroll.clone());
            let mut list = ListView::builder(100, |_| SizedBox::new().height(14.));
            if connect {
                list = list.controller(scroll.clone());
            }
            Widget::from(list).with_key(LIST)
        })
        .extents(0.25, 1., 0.5)
        .with_controller(sheet.clone())
        .try_snap([], Duration::ZERO)
        .unwrap();
        Widget::from(ScrollConfiguration::new(with_direction(content))
            .behavior(ScrollBehavior::new().platform(platform)))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let at = Instant::now();
    frame(&mut runtime, at);
    assert!(!actual.borrow().as_ref().unwrap().has_clients());
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    frame(&mut runtime, at + Duration::from_millis(16));
    frame(&mut runtime, at + Duration::from_millis(32));
    assert!(actual.borrow().as_ref().unwrap().has_clients());
    assert!(sheet.is_attached());
    assert_eq!(sheet.size(), Some(0.5));
    assert_eq!(bounds(&runtime, LIST).size.height, 300.);
}

#[test]
fn an_animated_scrollable_switch_can_keep_both_children_while_the_sheet_stays_attached() {
    for incoming_first in [false, true] {
        animated_scrollable_switch_case(incoming_first);
    }
}

fn animated_scrollable_switch_case(incoming_first: bool) {
    use incular_widgets::{
        AnimatedSwitcher, Column, PrimaryScrollController, SingleChildScrollView, SizedBox, Text,
    };

    let control = DraggableScrollableController::new();
    let source = Rc::new(RefCell::new(None));
    const PREVIOUS_CONTENT: Key = Key::Value(199_011);
    let scene = |second| {
        let source = source.clone();
        let sheet = DraggableScrollableSheet::new(move |scroll| {
            *source.borrow_mut() = Some(scroll.clone());
            let button = Text::new(if second { "Switch to 1" } else { "Switch to 2" });
            let content = Widget::from(SizedBox::new().height(400.))
                .with_key(if second { Key::Value(199_012) } else { PREVIOUS_CONTENT });
            let child = if second {
                Widget::from(
                    SingleChildScrollView::new(Column::new([
                        Widget::from(button),
                        content,
                    ]))
                    .primary(true),
                )
                .with_key(Key::Value(199_002))
            } else {
                Widget::from(
                    ListView::new([Widget::from(button), content]).primary(true),
                )
                .with_key(Key::Value(199_001))
            };
            let route = scroll.clone();
            let child = Widget::from(incular_widgets::Builder::new(move |context| {
                assert_eq!(PrimaryScrollController::of(context), route);
                child.clone()
            }))
            .with_key(Key::Value(if second { 199_102 } else { 199_101 }));
            let mut switcher = AnimatedSwitcher::new(Duration::from_millis(500), Some(child));
            if incoming_first {
                switcher = switcher.layout_builder(|current, outgoing| {
                    Stack::new(current.into_iter().chain(outgoing)).into()
                });
            }
            Widget::from(PrimaryScrollController::new(scroll.clone(), switcher))
        })
        .extents(0.25, 1., 0.25)
        .with_controller(control.clone())
        .try_snap([0.25, 0.5, 1.], Duration::ZERO)
        .unwrap();
        Widget::from(
            ScrollConfiguration::new(with_direction(sheet))
                .behavior(ScrollBehavior::new().platform(TargetPlatform::Android)),
        )
    };

    let mut runtime = Runtime::new(scene(false)).unwrap();
    let at = Instant::now();
    frame(&mut runtime, at);
    assert!(control.is_attached());
    let current = source.borrow().as_ref().unwrap().clone();
    assert!(current.jump_to(70.));
    frame(&mut runtime, at + Duration::from_millis(8));
    let frozen = bounds(&runtime, PREVIOUS_CONTENT);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    frame(&mut runtime, at + Duration::from_millis(16));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Value(199_001))
            .is_some()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Value(199_002))
            .is_some()
    );
    assert_eq!(bounds(&runtime, PREVIOUS_CONTENT), frozen);
    frame(&mut runtime, at + Duration::from_millis(616));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Value(199_001))
            .is_none()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Value(199_002))
            .is_some()
    );
    assert!(control.is_attached());
}

#[test]
fn bouncing_inner_list_at_maximum_does_not_move_the_sheet_off_its_snap() {
    use incular_widgets::{CustomScrollView, SizedBox, Sliver, SliverList, Text};

    let observations = Rc::new(RefCell::new(Vec::new()));
    let scroll = Rc::new(RefCell::new(None));
    let sheet = DraggableScrollableSheet::new({
        let observations = observations.clone();
        let scroll = scroll.clone();
        move |position| {
            *scroll.borrow_mut() = Some(position.clone());
            let sliver = SliverList::builder(13, |index| {
                if index == 0 {
                    return Widget::from(SizedBox::new().height(100.));
                }
                let row = index - 1;
                let content = Widget::from(
                    SizedBox::new()
                        .height(100.)
                        .child(Text::new(format!("Item {row}"))),
                )
                .with_key(Key::Value(LABEL_BASE + row as u64));
                incular_widgets::Padding::new(
                    incular_config::EdgeInsets::only(0., 0., 0., 10.),
                    content,
                )
                .into()
            });
            let list = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>])
                .controller(position.clone())
                .physics(ScrollPhysics::BOUNCING);
            let observations = observations.clone();
            NotificationListener::new(Widget::from(list).with_key(LIST))
                .on(move |event: &DraggableScrollableNotification| {
                    observations.borrow_mut().push(event.extent);
                    false
                })
                .into()
        }
    })
    .extents(0.25, 1., 0.25)
    .try_snap([0.25, 0.5, 1.], Duration::ZERO)
    .unwrap();

    let extent = sheet.controller();
    let runtime = Runtime::new(with_direction(sheet)).unwrap();
    let mut trial = SheetRouting {
        runtime,
        extent,
        scroll,
        clicks: Rc::new(std::cell::Cell::new(0)),
        time: Instant::now(),
    };
    frame(&mut trial.runtime, trial.time);
    assert!(trial.extent.jump_to(1.));
    trial.settle_fling();
    let height = trial.rect(0).unwrap().size.height;
    assert_eq!(height, 100.);

    trial.fling_from_row(0, -height, 100., false);
    for _ in 0..31 {
        trial.step(16);
    }
    trial.fling_from_row(2, height, 500., false);
    for _ in 0..31 {
        trial.step(16);
    }
    trial.check_size(1.);
    assert_eq!(observations.borrow().last(), Some(&1.));
}
