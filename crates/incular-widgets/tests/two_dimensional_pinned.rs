//! Pinned leading tracks and explicit extents of the two-dimensional viewport.
use std::{cell::Cell, rc::Rc};

use incular_config::{Axis, AxisDirection, Constraints};
use incular_core::{Color, Offset, Rect, Size};
use incular_scroll::ScrollController;
use incular_widgets::{
    CacheExtentStyle, ChildVicinity, TwoDimensionalChildDelegate, TwoDimensionalConfigError,
    TwoDimensionalViewport, TwoDimensionalViewportLayout, Widget, internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 300.0,
    height: 200.0,
};

/// 1,000 rows of 20 px below a 30 px one, 50 columns of 100 px beside a
/// 60 px one.
fn grid() -> TwoDimensionalViewport<ChildVicinity> {
    let delegate = TwoDimensionalChildDelegate::new(1001, 51, Some);
    let mut viewport = TwoDimensionalViewport::new(
        delegate,
        ScrollController::new(),
        ScrollController::new(),
        20.0,
        100.0,
    );
    viewport.set_cache_extent(0.0, CacheExtentStyle::Pixels);
    viewport.set_pinned(Axis::Vertical, 1);
    viewport.set_pinned(Axis::Horizontal, 1);
    viewport.try_set_extents(Axis::Vertical, [30.0]).unwrap();
    viewport.try_set_extents(Axis::Horizontal, [60.0]).unwrap();
    viewport
}

fn rect(layout: &TwoDimensionalViewportLayout<ChildVicinity>, x: usize, y: usize) -> Rect {
    layout.child(ChildVicinity::new(x, y)).unwrap().paint_rect
}

#[test]
fn pinned_cells_stay_while_the_others_scroll_beneath_them() {
    let mut viewport = grid();
    let layout = viewport.layout(VIEW).unwrap();
    assert_eq!(layout.content_size, Size::new(5060.0, 20_030.0));
    assert_eq!(
        rect(&layout, 1, 1),
        Rect::from_origin_size(Offset::new(60.0, 30.0), Size::new(100.0, 20.0))
    );

    viewport.horizontal_controller().jump_to(250.0);
    viewport.vertical_controller().jump_to(1010.0);
    let layout = viewport.layout(VIEW).unwrap();
    assert_eq!(rect(&layout, 0, 0).origin, Offset::ZERO);
    assert_eq!(rect(&layout, 4, 0).origin, Offset::new(110.0, 0.0));
    assert_eq!(rect(&layout, 0, 52).origin, Offset::new(0.0, 40.0));
    assert_eq!(rect(&layout, 4, 52).origin, Offset::new(110.0, 40.0));
    // Only what shows is built: 3 or 4 columns and 9 or 10 rows, and the pins.
    assert!(layout.children.len() <= 5 * 11, "{}", layout.children.len());

    // The pinned cells come last, so they paint on top, and hits agree.
    assert_eq!(
        layout.children.last().unwrap().vicinity,
        ChildVicinity::new(0, 0)
    );
    for (point, hit) in [
        ((5.0, 5.0), (0, 0)),
        ((65.0, 5.0), (3, 0)),
        ((5.0, 31.0), (0, 51)),
        ((65.0, 31.0), (3, 51)),
    ] {
        assert_eq!(
            layout.hit_test(Offset::new(point.0, point.1)),
            Some(ChildVicinity::new(hit.0, hit.1)),
            "{point:?}"
        );
    }
}

#[test]
fn a_reveal_keeps_clear_of_the_pinned_cells() {
    let mut viewport = grid();
    viewport.layout(VIEW).unwrap();
    viewport.horizontal_controller().jump_to(250.0);
    viewport.vertical_controller().jump_to(1010.0);
    let layout = viewport.layout(VIEW).unwrap();
    assert!(viewport.show_in_viewport(&layout, ChildVicinity::new(3, 51), 0.0, 0.0));
    let layout = viewport.layout(VIEW).unwrap();
    assert_eq!(rect(&layout, 3, 51).origin, Offset::new(60.0, 30.0));
    assert!(!viewport.show_in_viewport(&layout, ChildVicinity::new(0, 0), 0.5, 0.5));
    assert!(viewport.show_in_viewport(&layout, ChildVicinity::new(3, 51), 1.0, 1.0));
    let layout = viewport.layout(VIEW).unwrap();
    assert_eq!(rect(&layout, 3, 51).origin, Offset::new(200.0, 180.0));
}

#[test]
fn pins_follow_the_reading_direction() {
    let mut viewport = grid()
        .with_axis_directions(AxisDirection::Left, AxisDirection::Down)
        .unwrap();
    viewport.layout(VIEW).unwrap();
    viewport.horizontal_controller().jump_to(100.0);
    let layout = viewport.layout(VIEW).unwrap();
    assert_eq!(rect(&layout, 0, 1).origin.x, 240.0);
    assert_eq!(rect(&layout, 2, 1).origin.x, 140.0);
}

#[test]
fn pins_that_fill_the_viewport_leave_the_others_no_room() {
    let mut viewport = grid();
    let layout = viewport.layout(Size::new(50.0, 25.0)).unwrap();
    let visible: Vec<_> = layout
        .children
        .iter()
        .filter(|child| child.visible)
        .map(|child| child.vicinity)
        .collect();
    assert_eq!(visible, [ChildVicinity::new(0, 0)]);
    // More pins than tracks pin every track.
    viewport.set_pinned(Axis::Horizontal, 100);
    let layout = viewport.layout(VIEW).unwrap();
    assert_eq!(rect(&layout, 50, 0).origin.x, 4960.0);
}

#[test]
fn an_extent_must_be_finite_and_positive() {
    let mut viewport = grid();
    for extent in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            viewport.try_set_extents(Axis::Horizontal, [10.0, extent]),
            Err(TwoDimensionalConfigError::InvalidExtent)
        );
    }
    // A refused list changes nothing.
    let layout = viewport.layout(VIEW).unwrap();
    assert_eq!(rect(&layout, 1, 0).origin.x, 60.0);
}

#[test]
fn a_mounted_viewport_resizes_a_column_without_building_its_cells() {
    let builds = Rc::new(Cell::new(0));
    let counter = builds.clone();
    let delegate = TwoDimensionalChildDelegate::new(20, 10, move |_| {
        counter.set(counter.get() + 1);
        Some(Widget::box_(Size::new(10.0, 10.0), Color::BLACK))
    });
    let (horizontal, vertical) = (ScrollController::new(), ScrollController::new());
    let widget = |widths: &[f32]| {
        let mut viewport = TwoDimensionalViewport::new(
            delegate.clone(),
            horizontal.clone(),
            vertical.clone(),
            20.0,
            100.0,
        );
        viewport.set_cache_extent(0.0, CacheExtentStyle::Pixels);
        viewport.set_pinned(Axis::Vertical, 1);
        viewport.try_set_extents(Axis::Horizontal, widths).unwrap();
        Widget::from(viewport)
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget(&[80.0, 80.0])).unwrap();
    let x = |tree: &mut WidgetTree, column| {
        tree.layout(Constraints::tight(VIEW)).unwrap();
        let layout = tree.two_dimensional_layout(root).unwrap();
        let cell = layout.child(ChildVicinity::new(column, 1)).unwrap();
        (cell.paint_offset.x, cell.size.width)
    };
    assert_eq!(x(&mut tree, 2), (160.0, 100.0));
    let built = builds.get();

    tree.update(root, widget(&[80.0, 120.0])).unwrap();
    assert_eq!(x(&mut tree, 1), (80.0, 120.0));
    assert_eq!(x(&mut tree, 2), (200.0, 100.0));
    assert_eq!(builds.get(), built, "cells were built again");

    // Without its own extent a column goes back to the estimate.
    tree.update(root, widget(&[80.0])).unwrap();
    assert_eq!(x(&mut tree, 1), (80.0, 100.0));
}
