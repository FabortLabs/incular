use incular_config::{Axis, AxisDirection, Constraints};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_widgets::{
    RawPointerEvent, ScrollController, TwoDimensionalChildDelegate, TwoDimensionalScrollView,
    TwoDimensionalViewport, Widget, internal::WidgetTree,
};

fn size() -> Size {
    Size::new(800.0, 600.0)
}

fn delegate() -> TwoDimensionalChildDelegate<Widget> {
    TwoDimensionalChildDelegate::new(6, 6, |_| {
        Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
    })
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(size())).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

fn scroll_at(tree: &mut WidgetTree, point: Offset, delta: Offset, flip: bool) -> bool {
    let mut event = RawPointerEvent::new(
        1,
        1,
        PointerDeviceKind::Mouse,
        0,
        point,
        PointerPhase::Move,
        Instant::now(),
    );
    event.scroll_delta = delta;
    tree.scroll_signal_at(event, flip)
}

#[test]
fn mounted_scroll_view_routes_wheel_by_inner_then_outer_dimension() {
    let view = TwoDimensionalScrollView::new(delegate(), 200.0, 200.0);
    let h = view.scrollable().horizontal_controller();
    let v = view.scrollable().vertical_controller();
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    frame(&mut tree);
    let inside = Offset::new(100.0, 100.0);

    assert!(scroll_at(&mut tree, inside, Offset::new(60.0, 35.0), false));
    assert_eq!((h.offset(), v.offset()), (60.0, 0.0));
    assert!(tree.has_dirty_dependencies());
    frame(&mut tree);

    assert!(scroll_at(&mut tree, inside, Offset::new(0.0, 35.0), false));
    assert_eq!((h.offset(), v.offset()), (60.0, 35.0));
    frame(&mut tree);

    assert!(h.jump_to(h.max_offset()));
    frame(&mut tree);
    assert!(scroll_at(&mut tree, inside, Offset::new(60.0, 35.0), false));
    assert_eq!((h.offset(), v.offset()), (400.0, 70.0));
    assert!(!scroll_at(
        &mut tree,
        Offset::new(900.0, 100.0),
        Offset::new(0.0, 35.0),
        false
    ));
    assert_eq!((h.offset(), v.offset()), (400.0, 70.0));
}

#[test]
fn flipped_mouse_axis_respects_reversal_and_a_bare_viewport_is_not_a_scrollable() {
    let mut view = TwoDimensionalScrollView::new(delegate(), 200.0, 200.0);
    view.viewport_mut()
        .set_axis_directions(AxisDirection::Left, AxisDirection::Up);
    let h = view.scrollable().horizontal_controller();
    let v = view.scrollable().vertical_controller();
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    frame(&mut tree);
    let inside = Offset::new(100.0, 100.0);
    assert!(scroll_at(&mut tree, inside, Offset::new(0.0, -25.0), true));
    assert_eq!((h.offset(), v.offset()), (25.0, 0.0));
    assert!(scroll_at(&mut tree, inside, Offset::new(0.0, -35.0), false));
    assert_eq!((h.offset(), v.offset()), (25.0, 35.0));

    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut bare = WidgetTree::new();
    bare.mount(TwoDimensionalViewport::new(delegate(), h.clone(), v.clone(), 200.0, 200.0).into())
        .unwrap();
    frame(&mut bare);
    assert!(!scroll_at(
        &mut bare,
        inside,
        Offset::new(60.0, 35.0),
        false
    ));
    assert_eq!((h.offset(), v.offset()), (0.0, 0.0));
}

#[test]
fn empty_scrollable_surfaces_still_claim_a_wheel_but_legacy_distance_stays_two_axis() {
    let view = TwoDimensionalScrollView::new(
        TwoDimensionalChildDelegate::<Widget>::new(6, 6, |_| None),
        200.0,
        200.0,
    );
    let h = view.scrollable().horizontal_controller();
    let v = view.scrollable().vertical_controller();
    let mut tree = WidgetTree::new();
    let root = tree.mount(view.into()).unwrap();
    frame(&mut tree);
    assert!(tree.children(root).unwrap().is_empty());
    let inside = Offset::new(100.0, 100.0);
    assert!(scroll_at(&mut tree, inside, Offset::new(40.0, 10.0), false));
    assert_eq!((h.offset(), v.offset()), (40.0, 0.0));

    // Incular's separate legacy distance API carries per-axis remainder.
    assert!(tree.scroll_at(inside, Offset::new(10.0, 25.0)));
    assert_eq!((h.offset(), v.offset()), (50.0, 25.0));
}

#[test]
fn mounted_grid_wheel_policy_inherits_and_overrides_each_axis_without_detaching() {
    use incular_scroll::ScrollPhysics;
    use incular_widgets::ScrollConfiguration;

    let h = ScrollController::new();
    let v = ScrollController::new();
    let cells = delegate();
    let build = |ambient, horizontal_override, viewport_override| {
        let mut grid = TwoDimensionalScrollView::with_controllers(
            cells.clone(),
            h.clone(),
            v.clone(),
            200.0,
            200.0,
        );
        grid.scrollable_mut()
            .set_axis_physics(Axis::Horizontal, horizontal_override);
        grid.viewport_mut()
            .set_axis_physics(Axis::Horizontal, viewport_override);
        let configuration = ScrollConfiguration::new(grid);
        match ambient {
            Some(ambient) => configuration.physics(ambient).into(),
            None => configuration.into(),
        }
    };
    let blocked = Some(ScrollPhysics::NEVER_SCROLLABLE);
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(blocked, None, None)).unwrap();
    frame(&mut tree);
    let inside = Offset::new(100.0, 100.0);
    let (h_lease, v_lease) = (h.attachment_id().unwrap(), v.attachment_id().unwrap());
    assert!(!scroll_at(&mut tree, inside, Offset::new(60.0, 0.0), false));
    assert!(!scroll_at(&mut tree, inside, Offset::new(0.0, 35.0), false));
    assert_eq!((h.offset(), v.offset()), (0.0, 0.0));
    assert!(v.jump_to(10.0));
    frame(&mut tree);
    assert_eq!(v.offset(), 10.0);

    tree.update(
        root,
        build(blocked, Some(ScrollPhysics::ALWAYS_SCROLLABLE), None),
    )
    .unwrap();
    frame(&mut tree);
    assert!(scroll_at(&mut tree, inside, Offset::new(60.0, 0.0), false));
    assert!(!scroll_at(&mut tree, inside, Offset::new(0.0, 35.0), false));
    assert_eq!((h.offset(), v.offset()), (60.0, 10.0));

    tree.update(
        root,
        build(
            blocked,
            Some(ScrollPhysics::ALWAYS_SCROLLABLE),
            Some(ScrollPhysics::NEVER_SCROLLABLE),
        ),
    )
    .unwrap();
    frame(&mut tree);
    assert!(!scroll_at(&mut tree, inside, Offset::new(60.0, 0.0), false));
    assert_eq!((h.offset(), v.offset()), (60.0, 10.0));

    tree.update(root, build(blocked, None, None)).unwrap();
    frame(&mut tree);
    assert!(!scroll_at(&mut tree, inside, Offset::new(60.0, 0.0), false));
    assert_eq!((h.offset(), v.offset()), (60.0, 10.0));

    tree.update(root, build(None, None, None)).unwrap();
    frame(&mut tree);
    assert!(scroll_at(&mut tree, inside, Offset::new(0.0, 35.0), false));
    assert_eq!((h.offset(), v.offset()), (60.0, 45.0));
    assert_eq!(
        (h.attachment_id(), v.attachment_id()),
        (Some(h_lease), Some(v_lease))
    );
}
