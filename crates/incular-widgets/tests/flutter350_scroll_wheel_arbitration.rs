use incular_config::{Axis, Constraints};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_widgets::{
    Column, CustomScrollView, Directionality, ListView, RawPointerEvent, ScrollController,
    ScrollPhysics, SingleChildScrollView, SizedBox, Sliver, SliverToBoxAdapter, TextDirection,
    Widget, internal::WidgetTree,
};

fn box_sliver(child: impl Into<Widget>) -> Box<dyn Sliver> {
    Box::new(SliverToBoxAdapter::new(child))
}

fn mount(view: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree
}

fn event(position: Offset, delta: Offset) -> RawPointerEvent {
    let mut event = RawPointerEvent::new(
        1,
        1,
        PointerDeviceKind::Mouse,
        0,
        position,
        PointerPhase::Move,
        Instant::now(),
    );
    event.scroll_delta = delta;
    event
}

fn signal(tree: &mut WidgetTree, position: Offset, delta: Offset) -> bool {
    tree.scroll_signal_at(event(position, delta), false)
}

fn nested_vertical() -> (WidgetTree, ScrollController, ScrollController) {
    let inner = ScrollController::new();
    let outer = ScrollController::new();
    let inner_view = CustomScrollView::new([box_sliver(SizedBox::new().height(2000.))])
        .controller(inner.clone());
    let tree = mount(
        CustomScrollView::new([
            box_sliver(SizedBox::new().height(300.).child(inner_view)),
            box_sliver(SizedBox::new().height(2000.)),
        ])
        .controller(outer.clone()),
    );
    (tree, inner, outer)
}

#[test]
fn pointer_signals_move_the_innermost_competing_view_without_overscroll() {
    let (mut tree, inner, outer) = nested_vertical();
    let point = Offset::new(400., 150.);
    assert!(signal(&mut tree, point, Offset::new(0., 20.)));
    assert_eq!(inner.offset(), 20.);
    assert_eq!(outer.offset(), 0.);
    assert!(signal(&mut tree, point, Offset::new(0., -30.)));
    assert_eq!(inner.offset(), 0.);
    assert_eq!(outer.offset(), 0.);
}

#[test]
fn a_discrete_signal_does_not_lend_clamped_remainder_to_another_view() {
    let (mut tree, inner, outer) = nested_vertical();
    let point = Offset::new(400., 150.);
    assert!(inner.jump_to(inner.max_offset() - 10.));
    assert!(signal(&mut tree, point, Offset::new(0., 30.)));
    assert_eq!(inner.offset(), inner.max_offset());
    assert_eq!(outer.offset(), 0.);
    assert!(signal(&mut tree, point, Offset::new(0., 30.)));
    assert_eq!(outer.offset(), 30.);
}

#[test]
fn a_disabled_inner_list_does_not_steal_wheel_input_from_its_parent() {
    let inner = ScrollController::new();
    let outer = ScrollController::new();
    let nested = ListView::builder(100, |_| SizedBox::new().height(40.))
        .controller(inner.clone())
        .physics(ScrollPhysics::clamping().never_scrollable());
    let rows: [Widget; 3] = [
        SizedBox::new().height(160.).into(),
        SizedBox::new().height(3000.).child(nested).into(),
        SizedBox::new().height(100.).into(),
    ];
    let mut tree = mount(SingleChildScrollView::new(Column::new(rows)).controller(outer.clone()));
    assert_eq!(outer.offset(), 0.);
    assert_eq!(inner.offset(), 0.);
    assert!(signal(
        &mut tree,
        Offset::new(400., 120.),
        Offset::new(0., 20.)
    ));
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(outer.offset(), 20.);
    assert_eq!(inner.offset(), 0.);
    assert!(signal(
        &mut tree,
        Offset::new(400., 400.),
        Offset::new(0., -20.)
    ));
    assert_eq!(outer.offset(), 0.);
    assert_eq!(inner.offset(), 0.);
}

#[test]
fn a_diagonal_signal_reports_one_claim_and_does_not_notify_the_outer_at_its_edge() {
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let horizontal = ListView::new([SizedBox::new().width(1000.).height(200.)])
        .scroll_direction(Axis::Horizontal)
        .controller(inner.clone());
    let rows: [Widget; 2] = [
        SizedBox::new().height(200.).child(horizontal).into(),
        SizedBox::new().height(1000.).into(),
    ];
    let mut tree = mount(ListView::new(rows).controller(outer.clone()));
    let mut responses = Vec::new();
    let point = Offset::new(400., 100.);
    assert_eq!(outer.offset(), 0.);
    assert!(tree.scroll_signal_at_with_platform_response(
        event(point, Offset::new(20., -20.)),
        false,
        |allowed| responses.push(allowed),
    ));
    assert_eq!(inner.offset(), 20.);
    assert_eq!(outer.offset(), 0.);
    assert_eq!(responses, [false]);
    // The outer can move on this sample, but the earlier inner claimant
    // still owns the whole signal rather than donating the other axis.
    assert!(tree.scroll_signal_at_with_platform_response(
        event(point, Offset::new(20., 20.)),
        false,
        |allowed| responses.push(allowed),
    ));
    assert_eq!(inner.offset(), 40.);
    assert_eq!(outer.offset(), 0.);
    assert!(!tree.scroll_signal_at_with_platform_response(
        event(point, Offset::new(0., -20.)),
        false,
        |allowed| responses.push(allowed),
    ));
    assert_eq!(responses, [false, false, true]);
}

#[test]
fn wheel_routing_does_not_allocate_for_a_retained_scroll_view() {
    use incular_core::Color;
    use incular_widgets::internal::ScrollView;

    let controller = ScrollController::new();
    let content = Widget::box_(Size::new(800., 2000.), Color::WHITE);
    let mut tree = mount(ScrollView::vertical(controller.clone(), content));
    let point = Offset::new(400., 150.);
    for discrete in [true, false] {
        let mut route = |position, delta| {
            if discrete {
                signal(&mut tree, position, Offset::new(0., delta))
            } else {
                tree.scroll_at(position, Offset::new(0., delta))
            }
        };
        assert!(route(point, 20.));
        let calls = incular_tests::alloc::allocations_during(|| {
            assert!(!route(Offset::new(-1., -1.), 20.));
            assert_eq!(controller.offset(), 20.);
            assert!(route(point, -20.));
            assert!(!route(point, -20.));
        });
        assert_eq!(controller.offset(), 0.);
        assert_eq!(calls, 0, "discrete={discrete}");
    }
}

#[test]
fn a_wheel_can_reach_the_outermost_of_three_nested_viewports() {
    use incular_core::Color;
    use incular_widgets::internal::ScrollView;

    let [inner, middle, outer] = std::array::from_fn(|_| ScrollController::new());
    let filler = || Widget::box_(Size::new(800., 1000.), Color::WHITE);
    let inner_view = ScrollView::vertical(inner.clone(), filler());
    let middle_view = ScrollView::vertical(
        middle.clone(),
        Column::new([
            SizedBox::new().height(200.).child(inner_view).into(),
            filler(),
        ]),
    );
    let mut tree = mount(ScrollView::vertical(
        outer.clone(),
        Column::new([
            SizedBox::new().height(300.).child(middle_view).into(),
            filler(),
        ]),
    ));
    let point = Offset::new(400., 100.);
    let delta = Offset::new(0., -20.);
    assert!(outer.jump_to(50.));
    assert!(signal(&mut tree, point, delta));
    assert_eq!(
        (inner.offset(), middle.offset(), outer.offset()),
        (0., 0., 30.)
    );
    assert!(inner.jump_to(5.));
    assert!(middle.jump_to(10.));
    assert!(tree.scroll_at(point, delta));
    assert_eq!(
        (inner.offset(), middle.offset(), outer.offset()),
        (0., 0., 25.)
    );
}
