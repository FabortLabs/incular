use incular_config::{AxisDirection, Constraints};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_widgets::{
    CacheExtentStyle, ChildVicinity, ScrollController, TwoDimensionalChildDelegate,
    TwoDimensionalViewport, Widget, internal::WidgetTree,
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

#[test]
fn retained_grid_parent_data_preserves_logical_offsets_under_each_paint_direction() {
    use AxisDirection::{Down, Left, Right, Up};
    let h = ScrollController::new();
    let v = ScrollController::new();
    let data = TwoDimensionalChildDelegate::new(6, 6, |_| {
        Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
    });
    let viewport = |directions: (AxisDirection, AxisDirection)| {
        let mut viewport =
            TwoDimensionalViewport::new(data.clone(), h.clone(), v.clone(), 200.0, 200.0);
        viewport.set_cache_extent(500.0, CacheExtentStyle::Pixels);
        viewport.set_axis_directions(directions.0, directions.1);
        Widget::from(viewport)
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(viewport((Right, Down))).unwrap();
    assert!(tree.two_dimensional_layout(root).is_none());
    let first = ChildVicinity::new(0, 0);
    let cached = ChildVicinity::new(5, 5);
    for (directions, first_paint, cached_paint) in [
        ((Right, Down), Offset::ZERO, Offset::new(1000.0, 1000.0)),
        (
            (Right, Up),
            Offset::new(0.0, 400.0),
            Offset::new(1000.0, -600.0),
        ),
        (
            (Left, Down),
            Offset::new(600.0, 0.0),
            Offset::new(-400.0, 1000.0),
        ),
        (
            (Left, Up),
            Offset::new(600.0, 400.0),
            Offset::new(-400.0, -600.0),
        ),
    ] {
        tree.update(root, viewport(directions)).unwrap();
        frame(&mut tree);
        let layout = tree.two_dimensional_layout(root).unwrap();
        let visible = layout.child(first).unwrap();
        let cached_data = layout.child(cached).unwrap();
        assert_eq!(visible.vicinity, first);
        assert_eq!(visible.layout_offset, Offset::ZERO);
        assert_eq!(visible.paint_offset, first_paint);
        assert!(visible.visible);
        assert_eq!(cached_data.vicinity, cached);
        assert_eq!(cached_data.layout_offset, Offset::new(1000.0, 1000.0));
        assert_eq!(cached_data.paint_offset, cached_paint);
        assert!(!cached_data.visible);

        let child = tree.two_dimensional_child(root, first).unwrap();
        assert_eq!(tree.element_bounds(child).unwrap().origin, first_paint);
        let child = tree.two_dimensional_child(root, cached).unwrap();
        assert_eq!(tree.element_bounds(child).unwrap().origin, cached_paint);
    }
    tree.update(root, viewport((Right, Down))).unwrap();
    frame(&mut tree);
    assert!(h.jump_to(50.0));
    assert!(v.jump_to(50.0));
    frame(&mut tree);
    let first = tree
        .two_dimensional_layout(root)
        .unwrap()
        .child(first)
        .unwrap();
    assert_eq!(first.layout_offset, Offset::new(-50.0, -50.0));
    assert_eq!(first.paint_offset, first.layout_offset);
    assert!(first.visible);
}

#[test]
fn looking_up_a_materialized_vicinity_returns_its_live_child_without_building() {
    use std::{cell::Cell, rc::Rc};
    let calls = Rc::new(Cell::new(0));
    let data = TwoDimensionalChildDelegate::new(6, 6, {
        let calls = calls.clone();
        move |_| {
            calls.set(calls.get() + 1);
            Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
        }
    });
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            TwoDimensionalViewport::new(
                data,
                ScrollController::new(),
                ScrollController::new(),
                200.0,
                200.0,
            )
            .into(),
        )
        .unwrap();
    let first = ChildVicinity::new(0, 0);
    assert_eq!(tree.two_dimensional_child(root, first), None);
    frame(&mut tree);
    let count = calls.get();
    assert!(count > 0);
    assert_eq!(
        tree.two_dimensional_child(root, first),
        tree.children(root).unwrap().first().copied()
    );
    assert_eq!(
        tree.two_dimensional_child(root, ChildVicinity::new(10, 10)),
        None
    );
    assert_eq!(calls.get(), count);
}
