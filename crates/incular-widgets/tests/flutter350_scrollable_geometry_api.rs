use std::time::{Duration, Instant};

use incular_config::{Axis, AxisDirection, Constraints, TextDirection};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_widgets::{
    CustomScrollView, Directionality, EnsureVisible, ListView, PageController, PageView, Row,
    ScrollController, Scrollable, Sliver, SliverToBoxAdapter, Widget,
    internal::{Key, WidgetTree},
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(tree: &mut WidgetTree, now: Instant) {
    tree.pump_scroll_flings(now, false);
    tree.layout(Constraints::tight(WINDOW)).unwrap();
    tree.update_compositor(now).unwrap();
}

#[test]
fn scroll_origin_delta_follows_the_real_physical_axis_and_reversal() {
    for (axis, reverse, text_direction, direction, displacement) in [
        (
            Axis::Vertical,
            false,
            TextDirection::Ltr,
            AxisDirection::Down,
            Offset::new(0., -200.),
        ),
        (
            Axis::Vertical,
            true,
            TextDirection::Ltr,
            AxisDirection::Up,
            Offset::new(0., 200.),
        ),
        (
            Axis::Horizontal,
            false,
            TextDirection::Ltr,
            AxisDirection::Right,
            Offset::new(-200., 0.),
        ),
        (
            Axis::Horizontal,
            true,
            TextDirection::Ltr,
            AxisDirection::Left,
            Offset::new(200., 0.),
        ),
        (
            Axis::Horizontal,
            false,
            TextDirection::Rtl,
            AxisDirection::Left,
            Offset::new(200., 0.),
        ),
        (
            Axis::Horizontal,
            true,
            TextDirection::Rtl,
            AxisDirection::Right,
            Offset::new(-200., 0.),
        ),
    ] {
        let controller = ScrollController::new();
        let child = Widget::box_(Size::new(2000., 2000.), Color::WHITE);
        let content = Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>;
        let view = CustomScrollView::new([content])
            .scroll_direction(axis)
            .reverse(reverse)
            .controller(controller.clone());
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(text_direction, view).into())
            .unwrap();
        let start = Instant::now();
        frame(&mut tree, start);
        assert_eq!(controller.delta_to_scroll_origin(), Offset::ZERO);
        let center = Offset::new(400., 300.);
        for (phase, position, time) in [
            (PointerPhase::Down, center, 0),
            (PointerPhase::Move, center + displacement, 100),
        ] {
            let now = start + Duration::from_millis(time);
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Unknown,
                PointerEvent {
                    pointer: 1,
                    phase,
                    position,
                    time: now,
                },
            );
            frame(&mut tree, now);
        }
        assert_eq!(controller.metrics().axis_direction, direction);
        assert_eq!(controller.offset(), 200.);
        assert_eq!(
            controller.delta_to_scroll_origin(),
            Offset::ZERO - displacement
        );
    }
}

fn page_key(page: usize) -> Key {
    Key::Value(90_000 + page as u64)
}
fn cell_key(page: usize, row: usize, col: usize) -> Key {
    Key::Value(91_000 + (page * 1000 + row * 3 + col) as u64)
}

#[test]
fn ensure_visible_reveals_rows_within_the_current_page_without_switching_pages() {
    let pages = PageController::new();
    let pages_widgets = (0..3).map(|page| {
        let rows = (0..100).map(|row| {
            Row::new(
                [
                    Color::rgba(255, 0, 0, 255),
                    Color::rgba(0, 0, 255, 255),
                    Color::rgba(0, 255, 0, 255),
                ]
                .into_iter()
                .enumerate()
                .map(|(col, color)| {
                    Widget::box_(Size::new(200., 10.), color).with_key(cell_key(page, row, col))
                }),
            )
        });
        Widget::from(ListView::new(rows)).with_key(page_key(page))
    });
    let mut tree = WidgetTree::new();
    let root = Directionality::new(
        TextDirection::Ltr,
        PageView::new(pages_widgets).controller(pages.clone()),
    );
    tree.mount(root.into()).unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    assert_eq!(pages.page(), Some(0.));
    assert!(tree.element_with_key(&page_key(0)).is_some());
    assert!(tree.element_with_key(&page_key(1)).is_none());

    for (current, column, millis) in [(0, 2, 16), (1, 2, 48), (1, 0, 64)] {
        if current == 1 && pages.page() != Some(1.) {
            assert!(pages.jump_to_page(1));
            frame(&mut tree, start + Duration::from_millis(32));
        }
        let child = tree
            .element_with_key(&cell_key(current, 25, column))
            .unwrap();
        let other = 1 - current;
        assert!(tree.element_with_key(&page_key(other)).is_none());
        Scrollable::ensure_visible(&tree, child, EnsureVisible::new());
        frame(&mut tree, start + Duration::from_millis(millis));
        assert_eq!(pages.page(), Some(current as f32));
        assert_eq!(
            tree.element_with_key(&cell_key(current, 25, column)),
            Some(child)
        );
        assert!(tree.element_with_key(&cell_key(other, 25, 2)).is_none());
    }
}

#[test]
fn resolved_always_scrollable_keeps_platform_boundary_and_range_policies() {
    use incular_config::TargetPlatform;
    use incular_scroll::{BoundaryPhysics, ScrollPhysics, Scrollability};
    use incular_widgets::{ScrollBehavior, ScrollConfiguration};
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::MacOs,
    ] {
        let controller = ScrollController::new();
        let body = Box::new(SliverToBoxAdapter::new(Widget::box_(
            Size::new(800., 2000.),
            Color::WHITE,
        ))) as Box<dyn Sliver>;
        let scroll = CustomScrollView::new([body])
            .controller(controller.clone())
            .physics(ScrollPhysics::ALWAYS_SCROLLABLE);
        let view = ScrollConfiguration::new(scroll).behavior(
            ScrollBehavior::new()
                .platform(platform)
                .scrollbars(false)
                .overscroll(false),
        );
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, view).into())
            .unwrap();
        let start = Instant::now();
        frame(&mut tree, start);
        let physics = controller.attached_physics();
        assert_eq!(physics.scrollability, Scrollability::Always);
        assert!(physics.is_range_maintaining());
        assert_eq!(
            matches!(physics.boundary, BoundaryPhysics::Bouncing { .. }),
            platform.is_apple()
        );
        for (phase, y, millis) in [
            (PointerPhase::Down, 300., 0),
            (PointerPhase::Move, 500., 100),
        ] {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Unknown,
                PointerEvent {
                    pointer: 1,
                    phase,
                    position: Offset::new(400., y),
                    time: start + Duration::from_millis(millis),
                },
            );
        }
        assert_eq!(
            controller.offset(),
            if platform.is_apple() { -200. } else { 0. }
        );
    }
}

#[test]
fn swapping_a_scrollables_viewport_clears_and_recreates_its_two_pane_semantics() {
    use incular_widgets::{GlobalKey, Semantics, Text, Viewport};

    let key = GlobalKey::new();
    let make = |with_viewport| {
        let key = key.clone();
        let scroll = Scrollable::new(move |controller| {
            let child = Widget::from(Semantics::new(Text::new("text1")).container(true))
                .with_key(key.clone());
            if with_viewport {
                let children = [Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>];
                Widget::from(Viewport::new(children).controller(controller.clone()))
            } else {
                child
            }
        });
        Widget::from(Directionality::new(TextDirection::Ltr, scroll))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(true)).unwrap();
    let at = Instant::now();
    for (step, present) in [true, false, true].into_iter().enumerate() {
        if step != 0 {
            tree.update(root, make(present)).unwrap();
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        tree.update_semantics();
        let tag = Viewport::use_two_pane_semantics_tag();
        assert_eq!(
            tree.semantics().iter().any(|(_, node)| node.is_tagged(tag)),
            present
        );
        assert_eq!(
            tree.semantics()
                .iter()
                .filter(|(_, node)| node.label.as_deref() == Some("text1"))
                .count(),
            1
        );
    }
}

#[test]
fn unchanged_scrollable_physics_keeps_the_position_and_in_flight_scroll() {
    use std::{cell::RefCell, rc::Rc};

    use incular_animation::Curve;
    use incular_scroll::ScrollPhysics;
    use incular_widgets::{ScrollBehavior, SizedBox, Viewport};

    const SHARED: ScrollPhysics = ScrollPhysics::BOUNCING;
    let received = Rc::new(RefCell::new(None::<ScrollController>));
    let make = |with_viewport| {
        let received = received.clone();
        let scrollable = Scrollable::new(move |controller| {
            *received.borrow_mut() = Some(controller.clone());
            if with_viewport {
                let body = SliverToBoxAdapter::new(SizedBox::new().height(1800.));
                let children = [Box::new(body) as Box<dyn Sliver>];
                Widget::from(Viewport::new(children).controller(controller.clone()))
            } else {
                Widget::from(SizedBox::new())
            }
        })
        .scroll_behavior(ScrollBehavior::new().physics(SHARED));
        Directionality::new(TextDirection::Ltr, scrollable).into()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(make(false)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let retained = received.borrow().clone().unwrap();
    // Unlike Flutter, an Incular Scrollable whose builder returns no
    // viewport retains a controller but does not attach a scroll position.
    assert!(!retained.has_clients());
    tree.update(root, make(false)).unwrap();
    frame(&mut tree, at);
    assert_eq!(received.borrow().as_ref(), Some(&retained));
    assert!(!retained.has_clients());

    tree.update(root, make(true)).unwrap();
    frame(&mut tree, at);
    assert!(retained.has_clients());
    assert_eq!(retained.attached_physics(), SHARED);
    assert!(retained.animate_to(600., Duration::from_secs(1), Curve::Linear));
    tree.pump_scroll_flings(at, false);
    frame(&mut tree, at + Duration::from_millis(250));
    assert_eq!(retained.offset(), 150.);
    let revision = retained.revision();

    tree.update(root, make(true)).unwrap();
    frame(&mut tree, at + Duration::from_millis(250));
    assert_eq!(received.borrow().as_ref(), Some(&retained));
    assert_eq!(retained.attached_physics(), SHARED);
    assert_eq!(retained.revision(), revision);
    frame(&mut tree, at + Duration::from_millis(750));
    assert_eq!(retained.offset(), 450.);
}
