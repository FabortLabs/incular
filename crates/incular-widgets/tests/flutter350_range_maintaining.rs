use std::time::{Duration, Instant};

use incular_animation::Curve;
use incular_config::{Alignment, Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Rect, Size};
use incular_gestures::PointerEvent;
use incular_widgets::{
    Align, Center, Directionality, ListView, Padding, PageController, PageView, ScrollBehavior,
    ScrollConfiguration, ScrollController, ScrollPhysics, SizedBox, Widget, internal::WidgetTree,
};

const SCREEN: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(tree: &mut WidgetTree, time: Instant) -> bool {
    let ballistic = tree.pump_scroll_flings(time, false);
    tree.update_compositor(time).unwrap();
    tree.layout(Constraints::tight(SCREEN)).unwrap();
    ballistic
}

fn bounds(tree: &WidgetTree, name: &str) -> Rect {
    let element = tree.element_with_key(&name.into()).unwrap();
    tree.element_bounds(element).unwrap()
}

fn center(rect: Rect) -> Offset {
    rect.origin + Offset::new(rect.size.width * 0.5, rect.size.height * 0.5)
}

#[test]
fn widening_a_paged_viewport_keeps_page_two_and_recenters_its_child() {
    let controller = PageController::new();
    let make = |padding| {
        let pages = ["car", "bus", "bike"].map(|name| {
            Widget::from(Center::new(
                Widget::box_(Size::new(24., 18.), Color::BLACK).with_key(name),
            ))
        });
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Padding::new(
                EdgeInsets::only(0., 0., padding, 0.),
                PageView::new(pages).controller(controller.clone()),
            ),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(200.)).unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    assert!(controller.animate_to_page(2, Duration::from_millis(300), Curve::Ease));
    frame(&mut tree, start + Duration::from_millis(16));
    frame(&mut tree, start + Duration::from_millis(1_016));
    assert_eq!(controller.page(), Some(2.));
    let before = center(bounds(&tree, "bike"));
    assert_eq!(before.x, 300.);

    tree.update(root, make(0.)).unwrap();
    frame(&mut tree, start + Duration::from_millis(1_016));
    assert_eq!(controller.page(), Some(2.));
    assert_eq!(
        center(bounds(&tree, "bike")),
        before + Offset::new(100., 0.)
    );
    assert_eq!(
        controller.scroll_controller().metrics().viewport_dimension,
        800.
    );
}

#[test]
fn taller_viewport_leaves_the_actual_overscrolled_child_where_it_was() {
    let controller = ScrollController::new();
    let policy = ScrollPhysics::BOUNCING
        .range_maintaining()
        .always_scrollable();
    let make = |height| {
        let items =
            [Widget::box_(Size::new(100., 100.), Color::WHITE).with_key("overscrolled box")];
        let list = ListView::new(items)
            .controller(controller.clone())
            .physics(policy);
        let sized = SizedBox::new().width(100.).height(height).child(list);
        Widget::from(Directionality::new(
            TextDirection::Rtl,
            ScrollConfiguration::new(Align::new(Alignment::TOP_LEFT, sized))
                .behavior(ScrollBehavior::new().overscroll(false).scrollbars(false)),
        ))
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(make(200.)).unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    let state = [
        (PointerPhase::Down, 50., 0),
        (PointerPhase::Move, 150., 16),
        (PointerPhase::Up, 150., 500),
    ];
    for (phase, y, ms) in state {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                position: Offset::new(50., y),
                phase,
                time: start + Duration::from_millis(ms),
            },
        );
    }
    frame(&mut tree, start + Duration::from_millis(500));
    let old_position = bounds(&tree, "overscrolled box");
    assert!(controller.offset() < 0.);
    assert_eq!(controller.metrics().viewport_dimension, 200.);
    tree.update(root, make(220.)).unwrap();
    frame(&mut tree, start + Duration::from_millis(500));
    assert_eq!(controller.metrics().viewport_dimension, 220.);
    assert_eq!(bounds(&tree, "overscrolled box"), old_position);
}

fn touch(tree: &mut WidgetTree, at: Instant, phase: PointerPhase, y: f32) {
    tree.dispatch_pointer_gesture_in_window(
        0,
        1,
        PointerDeviceKind::Touch,
        PointerEvent {
            pointer: 1,
            phase,
            position: Offset::new(10., y),
            time: at,
        },
    );
}

fn expanding_list(
    controller: &ScrollController,
    expanded: bool,
    physics: ScrollPhysics,
) -> ListView {
    ListView::builder(2, move |index| {
        let height = if index == 0 {
            if expanded { 1200. } else { 400. }
        } else {
            300.
        };
        Widget::box_(
            Size::new(800., height),
            if index == 0 {
                Color::WHITE
            } else {
                Color::BLACK
            },
        )
        .with_key(if index == 0 {
            "expanding first row"
        } else {
            "second range row"
        })
    })
    .controller(controller.clone())
    .physics(physics)
}

#[test]
fn shrinking_a_lazy_list_clamps_idle_or_active_drag_without_breaking_the_contact() {
    let policy = ScrollPhysics::CLAMPING.range_maintaining();
    for held in [false, true] {
        let controller = ScrollController::new();
        let make = |expanded| {
            Widget::from(Directionality::new(
                TextDirection::Ltr,
                expanding_list(&controller, expanded, policy),
            ))
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(make(false)).unwrap();
        let start = Instant::now();
        frame(&mut tree, start);
        assert_eq!(
            (
                controller.min_offset(),
                controller.max_offset(),
                controller.offset()
            ),
            (0., 100., 0.)
        );
        tree.update(root, make(true)).unwrap();
        frame(&mut tree, start);
        if held {
            assert_eq!(controller.max_offset(), 1800.);
        }
        let input = |tree: &mut WidgetTree, phase, y, ms| {
            let at = start + Duration::from_millis(ms);
            touch(tree, at, phase, y);
            assert!(
                !frame(tree, at),
                "a slow drag/hold must not start a ballistic"
            );
        };
        input(&mut tree, PointerPhase::Down, 500., 1);
        input(&mut tree, PointerPhase::Move, 0., 101);
        input(&mut tree, PointerPhase::Up, 0., 901);
        assert_eq!(
            (
                controller.min_offset(),
                controller.max_offset(),
                controller.offset()
            ),
            (0., 900., 500.)
        );
        input(&mut tree, PointerPhase::Down, 500., 1000);
        input(&mut tree, PointerPhase::Move, 100., 2000);
        if !held {
            input(&mut tree, PointerPhase::Up, 100., 2700);
        }
        assert_eq!(
            (
                controller.min_offset(),
                controller.max_offset(),
                controller.offset()
            ),
            (0., 900., 900.)
        );
        let before = controller.current_activity_id();
        assert_eq!(before.is_some(), held);

        tree.update(root, make(false)).unwrap();
        assert!(!frame(&mut tree, start + Duration::from_millis(2700)));
        assert_eq!(
            (
                controller.min_offset(),
                controller.max_offset(),
                controller.offset()
            ),
            (0., 100., 100.)
        );
        assert_eq!(controller.current_activity_id(), before);
        if held {
            input(&mut tree, PointerPhase::Move, 150., 3000);
            input(&mut tree, PointerPhase::Up, 150., 3900);
            assert_eq!(
                (
                    controller.min_offset(),
                    controller.max_offset(),
                    controller.offset()
                ),
                (0., 100., 50.)
            );
            assert!(controller.current_activity_id().is_none());
        }
    }
}

#[test]
fn shrinking_during_a_bouncing_ballistic_still_settles_at_the_new_leading_edge() {
    use incular_widgets::GestureDetector;

    let controller = ScrollController::new();
    let policy = ScrollPhysics::BOUNCING.range_maintaining();
    let make = |expanded| {
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            GestureDetector::new(expanding_list(&controller, expanded, policy))
                .on_tap(|| panic!("a drag must not be delivered as a competing tap")),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(false)).unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    assert_eq!(
        (
            controller.min_offset(),
            controller.max_offset(),
            controller.offset()
        ),
        (0., 100., 0.)
    );
    assert!(controller.current_activity_id().is_none());

    tree.update(root, make(true)).unwrap();
    frame(&mut tree, start);
    assert_eq!((controller.max_offset(), controller.offset()), (1800., 0.));
    touch(
        &mut tree,
        start + Duration::from_millis(1),
        PointerPhase::Down,
        10.,
    );
    assert_eq!(controller.offset(), 0.);
    touch(
        &mut tree,
        start + Duration::from_millis(80),
        PointerPhase::Move,
        50.,
    );
    touch(
        &mut tree,
        start + Duration::from_millis(100),
        PointerPhase::Move,
        550.,
    );
    assert_eq!(controller.offset(), -500.);
    let activity = controller
        .current_activity_id()
        .expect("the active overscrolled drag");
    touch(
        &mut tree,
        start + Duration::from_millis(800),
        PointerPhase::Up,
        550.,
    );
    let release = start + Duration::from_millis(800);
    assert!(frame(&mut tree, release));
    assert_eq!(controller.offset(), -500.);
    assert_eq!(controller.current_activity_id(), Some(activity));

    tree.update(root, make(false)).unwrap();
    assert!(frame(&mut tree, release));
    assert!(controller.current_activity_id().is_some());
    for tick in 1..=120 {
        if !frame(&mut tree, release + Duration::from_millis(tick * 16)) {
            break;
        }
        assert_ne!(tick, 120, "the resized scroll activity did not settle");
    }
    assert_eq!(
        (
            controller.min_offset(),
            controller.max_offset(),
            controller.offset()
        ),
        (0., 100., 0.)
    );
    assert!(controller.current_activity_id().is_none());
}

#[test]
fn inserting_and_removing_content_during_trailing_overscroll_keeps_relative_geometry() {
    let controller = ScrollController::new();
    let policy = ScrollPhysics::BOUNCING
        .always_scrollable()
        .range_maintaining();
    let make = |two: bool| {
        let items = (0..if two { 2 } else { 1 }).map(|index| {
            Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(if index == 0 {
                "range row zero"
            } else {
                "range row one"
            })
        });
        let list = ListView::new(items)
            .controller(controller.clone())
            .physics(policy);
        let square = SizedBox::new().width(100.).height(100.).child(list);
        Widget::from(Directionality::new(
            TextDirection::Rtl,
            ScrollConfiguration::new(Align::new(Alignment::CENTER, square))
                .behavior(ScrollBehavior::new().overscroll(false).scrollbars(false)),
        ))
    };
    let mut tree = WidgetTree::new();
    tree.set_environment(incular_config::RuntimeEnvironment {
        viewport: SCREEN,
        scale_factor: 3.,
        ..Default::default()
    });
    let root = tree.mount(make(false)).unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    let first_row = "range row zero";
    let point = center(bounds(&tree, first_row));
    let mut millis = 0;
    let mut input = |tree: &mut WidgetTree, pointer, phase, position: Offset, step: u64| {
        millis += step;
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer,
                phase,
                position,
                time: start + Duration::from_millis(millis),
            },
        );
        start + Duration::from_millis(millis)
    };

    input(&mut tree, 1, PointerPhase::Down, point, 0);
    let time = input(
        &mut tree,
        1,
        PointerPhase::Move,
        point + Offset::new(0., -50.),
        100,
    );
    frame(&mut tree, time);
    let first_hold = bounds(&tree, first_row);
    let initial_overscroll = controller.offset() - controller.max_offset();
    assert!(initial_overscroll > 0.);
    tree.update(root, make(true)).unwrap();
    frame(&mut tree, time);
    assert_eq!(bounds(&tree, first_row), first_hold);
    assert_eq!(
        controller.offset() - controller.max_offset(),
        initial_overscroll - 100.
    );

    let time = input(
        &mut tree,
        1,
        PointerPhase::Up,
        point + Offset::new(0., -50.),
        100,
    );
    assert!(
        !frame(&mut tree, time),
        "the first release is no longer overscrolled"
    );
    let point = center(bounds(&tree, first_row));
    input(&mut tree, 2, PointerPhase::Down, point, 100);
    let time = input(
        &mut tree,
        2,
        PointerPhase::Move,
        point + Offset::new(0., -100.),
        100,
    );
    frame(&mut tree, time);
    let second_overscroll = controller.offset() - controller.max_offset();
    assert!(second_overscroll > 0.);
    if let Some(element) = tree.element_with_key(&first_row.into()) {
        let row = tree.element_bounds(element).unwrap();
        assert!(
            row.origin.y + row.size.height <= 250.,
            "the first row has left the viewport"
        );
    }
    tree.update(root, make(false)).unwrap();
    frame(&mut tree, time);
    assert_eq!(bounds(&tree, first_row), first_hold);
    assert_eq!(
        controller.offset() - controller.max_offset(),
        second_overscroll
    );

    let release = input(
        &mut tree,
        2,
        PointerPhase::Up,
        point + Offset::new(0., -100.),
        100,
    );
    let mut offsets = Vec::new();
    for i in 1..=30 {
        let active = frame(&mut tree, release + Duration::from_millis(100 * i));
        offsets.push(controller.offset());
        if !active {
            break;
        }
    }
    assert_eq!(controller.metrics().device_pixel_ratio, 3.);
    assert_eq!(controller.offset(), 0.);
    // Flutter has seven physical samples, plus one scheduled frame
    // at rest. Compare all coordinates, not just the final position.
    let reference = [
        50.,
        18.575_115,
        6.900_628_6,
        2.563_573_6,
        0.952_363_97,
        0.353_801_85,
        0.,
    ];
    assert_eq!(offsets.len(), reference.len());
    for (actual, expected) in offsets.into_iter().zip(reference) {
        assert!(
            (actual - expected).abs() < 0.00005,
            "{actual} != {expected}"
        );
    }
    assert!(!frame(&mut tree, release + Duration::from_millis(800)));
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn shrinking_a_driven_list_does_not_jump_on_the_layout_frame() {
    use incular_scroll::ScrollNotificationType;
    use std::{cell::RefCell, rc::Rc};

    let controller = ScrollController::new();
    let physics = ScrollPhysics::CLAMPING.range_maintaining();
    let list = |count| {
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            ListView::new((0..count).map(|_| SizedBox::new()))
                .item_extent(25.)
                .controller(controller.clone())
                .physics(physics),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(list(28)).unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    assert_eq!(controller.max_offset(), 100.);
    assert!(controller.jump_to(70.));
    frame(&mut tree, start);
    assert!(controller.animate_to(100., Duration::from_millis(300), Curve::Linear));
    frame(&mut tree, start);
    frame(&mut tree, start + Duration::from_millis(200));
    assert!((controller.offset() - 90.).abs() < 1e-4);
    assert!(controller.activity_velocity() > 0.);
    let retained = controller.offset();
    tree.update(root, list(26)).unwrap();
    tree.layout(Constraints::tight(SCREEN)).unwrap();
    assert_eq!(controller.max_offset(), 50.);
    assert_eq!(controller.offset(), retained);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let events = observed.clone();
    let _subscription = controller.add_listener(move |notification| {
        events.borrow_mut().push(notification);
        false
    });
    frame(&mut tree, start + Duration::from_millis(216));
    assert_eq!(controller.offset(), retained);
    assert!(controller.current_activity_id().is_none());
    let observed = observed.borrow();
    assert!(
        !observed
            .iter()
            .any(|event| event.kind == ScrollNotificationType::Update)
    );
    let mut overflow = observed
        .iter()
        .filter(|event| event.kind == ScrollNotificationType::Overscroll);
    let sample = overflow.next().unwrap();
    assert!(overflow.next().is_none());
    assert!((sample.overscroll - 1.6).abs() < 1e-4, "{sample:?}");
    assert!((sample.velocity - 100.).abs() < 1e-3, "{sample:?}");
    assert_eq!(sample.metrics.pixels, retained);
    assert_eq!(
        observed
            .iter()
            .filter(|event| event.kind == ScrollNotificationType::End)
            .count(),
        1,
    );
    drop(observed);
    frame(&mut tree, start + Duration::from_millis(350));
    assert_eq!(controller.offset(), retained);
    tree.verify_invariants().unwrap();
}
