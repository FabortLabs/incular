use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{AxisDirection, Constraints};
use incular_core::{Color, Size, time::Instant};
use incular_scroll::ScrollController;
use incular_widgets::{
    ChildVicinity, TwoDimensionalChildDelegate, TwoDimensionalConfigError,
    TwoDimensionalScrollView, TwoDimensionalScrollable, TwoDimensionalViewport, Widget,
    internal::WidgetTree,
};

#[test]
fn child_vicinity_compares_columns_first_with_exact_signed_difference() {
    let base = ChildVicinity::new(0, 0);
    for (other, difference, description) in [
        (base, 0, "(xIndex: 0, yIndex: 0)"),
        (ChildVicinity::new(0, 2), -2, "(xIndex: 0, yIndex: 2)"),
        (ChildVicinity::new(3, 0), -3, "(xIndex: 3, yIndex: 0)"),
        (ChildVicinity::new(20, 30), -20, "(xIndex: 20, yIndex: 30)"),
    ] {
        assert_eq!(base == other, difference == 0);
        assert_eq!(base.compare_to(other), difference);
        assert_eq!(other.compare_to(base), -difference);
        assert_eq!(base.cmp(&other), difference.cmp(&0));
        assert_eq!(other.to_string(), description);
    }
    assert_eq!(
        base.compare_to(ChildVicinity::new(usize::MAX, 0)),
        -(usize::MAX as i128)
    );
}

#[test]
fn both_axis_config_entry_points_reject_each_mismatch_without_mutation() {
    use AxisDirection::{Down, Left, Right, Up};
    use TwoDimensionalConfigError::{HorizontalNotHorizontal, VerticalNotVertical};
    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut scrollable = TwoDimensionalScrollable::new(h.clone(), v.clone());
    let mut viewport = TwoDimensionalViewport::new(
        TwoDimensionalChildDelegate::new(2, 2, |_| {
            Some(Widget::box_(Size::new(20.0, 20.0), Color::WHITE))
        }),
        h,
        v,
        20.0,
        20.0,
    );
    for (horizontal, vertical, error) in [
        (Right, Left, VerticalNotVertical),
        (Down, Up, HorizontalNotHorizontal),
        (Down, Left, HorizontalNotHorizontal),
    ] {
        assert_eq!(
            viewport.try_set_axis_directions(horizontal, vertical),
            Err(error)
        );
        assert_eq!(
            scrollable.try_set_axis_directions(horizontal, vertical),
            Err(error)
        );
        assert_eq!(scrollable.axis_directions(), (Right, Down));
    }
    let mut tree = WidgetTree::new();
    let root = tree.mount(viewport.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(40.0, 40.0)))
        .unwrap();
    let children = tree.children(root).unwrap();
    assert_eq!(children.len(), 4);
    assert_eq!(
        tree.element_bounds(children[0]).unwrap().origin,
        incular_core::Offset::ZERO
    );
    assert_eq!(
        tree.element_bounds(children[3]).unwrap().origin,
        incular_core::Offset::new(20.0, 20.0)
    );
}

#[test]
fn a_fresh_viewport_validates_axis_pair_before_the_factory_or_controllers_are_used() {
    use AxisDirection::{Down, Left, Right, Up};
    use TwoDimensionalConfigError::{HorizontalNotHorizontal, VerticalNotVertical};

    let h = ScrollController::new().with_initial_scroll_offset(7.);
    let v = ScrollController::new().with_initial_scroll_offset(11.);
    let calls = Rc::new(Cell::new(0));
    let make = || {
        TwoDimensionalViewport::new(
            TwoDimensionalChildDelegate::new(2, 2, {
                let calls = calls.clone();
                move |vicinity| {
                    calls.set(calls.get() + 1);
                    Some(vicinity)
                }
            }),
            h.clone(),
            v.clone(),
            20.,
            20.,
        )
    };
    for (horizontal, vertical, error) in [
        (Right, Left, VerticalNotVertical),
        (Down, Up, HorizontalNotHorizontal),
        (Down, Left, HorizontalNotHorizontal),
    ] {
        assert!(
            matches!(make().with_axis_directions(horizontal, vertical), Err(actual) if actual == error)
        );
    }
    assert_eq!(calls.get(), 0);
    assert_eq!(
        (
            h.pending_initial_pixel_offset(),
            v.pending_initial_pixel_offset()
        ),
        (Some(7.), Some(11.))
    );
    assert_eq!((h.offset(), v.offset()), (0., 0.));

    let mut valid = make().with_axis_directions(Left, Up).unwrap();
    assert_eq!(valid.axis_directions(), (Left, Up));
    let result = valid.layout(Size::new(40., 40.)).unwrap();
    let first = result.child(ChildVicinity::new(0, 0)).unwrap();
    assert_eq!(first.paint_offset, incular_core::Offset::new(20., 20.));
    assert_eq!(calls.get(), 4);
}

#[test]
fn mounted_scrollable_accepts_zero_area() {
    let mut tree = WidgetTree::new();
    let scroll_view = TwoDimensionalScrollView::new(
        TwoDimensionalChildDelegate::new(1, 1, |_| {
            Some(Widget::box_(Size::new(20.0, 20.0), Color::WHITE))
        }),
        20.0,
        20.0,
    );
    let root = tree.mount(scroll_view.into()).unwrap();
    tree.layout(Constraints::tight(Size::ZERO)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
    assert_eq!(tree.element_layout_size(root), Some(Size::ZERO));
}

#[test]
fn a_nonempty_grid_with_no_materializable_visible_children_lays_out() {
    let requests = Rc::new(RefCell::new(Vec::<ChildVicinity>::new()));
    let delegate = TwoDimensionalChildDelegate::new(51, 51, {
        let requests = requests.clone();
        move |child| {
            requests.borrow_mut().push(child);
            (child.x_index > 10).then(|| Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
        }
    })
    .add_repaint_boundaries(false);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(TwoDimensionalScrollView::new(delegate, 200.0, 200.0).into())
        .unwrap();
    let viewport = Size::new(800.0, 600.0);
    tree.layout(Constraints::tight(viewport)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
    assert_eq!(tree.element_layout_size(root), Some(viewport));
    assert!(tree.children(root).unwrap().is_empty());
    assert!(!requests.borrow().is_empty());
    assert!(requests.borrow().iter().all(|cell| cell.x_index <= 10));
}
