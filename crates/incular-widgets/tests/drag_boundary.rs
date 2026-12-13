//! Flutter's `DragBoundary` and its rectangle delegate.

use std::{cell::RefCell, rc::Rc, time::Instant};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Rect, Size};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    Builder, DragBoundary, DragBoundaryDelegate, Padding, RectDragBoundary, Widget,
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

/// Mounts a 100 x 80 boundary inset by 10 and returns the delegates a
/// descendant obtained, global and local, with the tree that publishes the
/// boundary.
fn delegates() -> (WidgetTree, RectDragBoundary, RectDragBoundary) {
    let found = Rc::new(RefCell::new(None));
    let builder = {
        let found = found.clone();
        Builder::new(move |context| {
            *found.borrow_mut() = Some((
                DragBoundary::for_rect_of(context, true),
                DragBoundary::for_rect_of(context, false),
            ));
            Widget::box_(Size::new(100., 80.), Color::WHITE)
        })
    };
    let mut tree = WidgetTree::new();
    tree.mount(Padding::new(EdgeInsets::all(10.), DragBoundary::new(builder)).into())
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(500., 500.)))
        .expect("layout");
    let _ = tree.paint();
    tree.update_compositor(Instant::now()).expect("compositor");
    let (global, local) = found.borrow_mut().take().expect("built");
    (tree, global, local)
}

#[test]
fn the_boundary_is_the_widgets_box() {
    let (_tree, global, local) = delegates();
    assert_eq!(global.boundary(), Some(rect(10., 10., 100., 80.)));
    assert_eq!(local.boundary(), Some(rect(0., 0., 100., 80.)));
}

#[test]
fn dragged_rects_are_kept_inside() {
    let (_tree, global, _) = delegates();
    assert!(global.is_within_boundary(&rect(20., 20., 10., 10.)));
    assert!(!global.is_within_boundary(&rect(5., 20., 10., 10.)));
    // Clamped to left 10 and to bottom 90 - 10.
    assert_eq!(
        global.nearest_position_within_boundary(rect(-5., 85., 10., 10.)),
        rect(10., 80., 10., 10.)
    );
}

#[test]
fn without_a_boundary_everything_is_allowed() {
    let found = Rc::new(RefCell::new(None));
    let builder = {
        let found = found.clone();
        Builder::new(move |context| {
            *found.borrow_mut() = Some(DragBoundary::for_rect_of(context, true));
            Widget::box_(Size::new(10., 10.), Color::WHITE)
        })
    };
    let mut tree = WidgetTree::new();
    tree.mount(builder.into()).expect("mount");
    tree.layout(Constraints::loose(Size::new(50., 50.)))
        .expect("layout");
    let delegate = found.borrow_mut().take().expect("built");
    let dragged = rect(-100., -100., 10., 10.);
    assert!(delegate.is_within_boundary(&dragged));
    assert_eq!(delegate.nearest_position_within_boundary(dragged), dragged);
}

#[test]
fn pinned_rect_delegates_clamp_in_the_selected_coordinate_space() {
    let observed = Rc::new(RefCell::new(None));
    let builder = {
        let observed = observed.clone();
        Builder::new(move |context| {
            *observed.borrow_mut() = Some((
                DragBoundary::for_rect_of(context, true),
                DragBoundary::for_rect_of(context, false),
            ));
            Widget::box_(Size::new(100., 100.), Color::WHITE)
        })
    };
    let mut tree = WidgetTree::new();
    tree.mount(
        Padding::new(
            EdgeInsets::only(100., 100., 0., 0.),
            DragBoundary::new(builder),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::loose(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    tree.update_compositor(Instant::now()).unwrap();

    let (global, local) = observed.borrow_mut().take().unwrap();
    let too_far = rect(50., 50., 20., 20.);
    let minimum = rect(100., 100., 20., 20.);
    let interior = rect(150., 150., 20., 20.);
    assert!(!global.is_within_boundary(&too_far));
    assert!(global.is_within_boundary(&minimum));
    assert_eq!(global.nearest_position_within_boundary(too_far), minimum);
    assert_eq!(global.nearest_position_within_boundary(interior), interior);

    let outside = rect(90., 90., 20., 20.);
    assert!(local.is_within_boundary(&too_far));
    assert!(!local.is_within_boundary(&outside));
    assert_eq!(local.nearest_position_within_boundary(too_far), too_far);
    assert_eq!(
        local.nearest_position_within_boundary(outside),
        rect(80., 80., 20., 20.)
    );
}

#[test]
fn a_positioned_child_without_a_boundary_does_not_clamp_even_large_rectangles() {
    let global = Rc::new(RefCell::new(None));
    let builder = {
        let global = global.clone();
        Builder::new(move |context| {
            *global.borrow_mut() = Some(DragBoundary::for_rect_of(context, true));
            Widget::box_(Size::new(100., 100.), Color::WHITE)
        })
    };
    let mut tree = WidgetTree::new();
    tree.mount(Padding::new(EdgeInsets::only(100., 100., 0., 0.), builder).into())
        .unwrap();
    tree.layout(Constraints::loose(Size::new(800., 600.)))
        .unwrap();
    let boundary = global.borrow_mut().take().unwrap();
    assert_eq!(boundary.boundary(), None);
    for input in [
        rect(50., 50., 20., 20.),
        rect(100., 100., 20., 20.),
        rect(150., 150., 20., 20.),
        rect(300., 300., 300., 300.),
    ] {
        assert!(boundary.is_within_boundary(&input));
        assert_eq!(boundary.nearest_position_within_boundary(input), input);
    }
}

#[test]
fn a_rotated_boundary_uses_its_transformed_diagonal_not_its_hull() {
    use incular_widgets::{Center, Transform, internal::Key};

    let delegates = Rc::new(RefCell::new(None));
    let key = Key::Value(345);
    let measured = {
        let delegates = delegates.clone();
        let key = key.clone();
        Builder::new(move |context| {
            *delegates.borrow_mut() = Some((
                DragBoundary::for_rect_of(context, true),
                DragBoundary::for_rect_of(context, false),
            ));
            Widget::box_(Size::new(100., 80.), Color::WHITE).with_key(key.clone())
        })
    };
    let mut tree = WidgetTree::new();
    tree.mount(
        Center::new(Transform::rotation(
            std::f32::consts::FRAC_PI_4,
            DragBoundary::new(measured),
        ))
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    tree.update_compositor(Instant::now()).unwrap();
    let (global, local) = delegates.borrow_mut().take().unwrap();

    let child = tree.element_with_key(&key).unwrap();
    let start = tree
        .element_local_to_global(child, Offset::ZERO, None)
        .unwrap();
    let end = tree
        .element_local_to_global(child, Offset::new(100., 80.), None)
        .unwrap();
    let diagonal = rect(
        start.x.min(end.x),
        start.y.min(end.y),
        (end.x - start.x).abs(),
        (end.y - start.y).abs(),
    );
    assert!((diagonal.size.width - 20. * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
    assert!((diagonal.size.height - 180. * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
    assert_eq!(global.boundary(), Some(diagonal));
    let clamped = global.nearest_position_within_boundary(rect(-1000., -1000., 5., 5.));
    assert_eq!(clamped.origin, diagonal.origin);
    assert_eq!(
        global.try_nearest_position_within_boundary(rect(0., 0., 20., 20.)),
        None
    );
    assert!(local.is_within_boundary(&rect(10., 10., 20., 20.)));
    assert_eq!(
        local.nearest_position_within_boundary(rect(10., 10., 20., 20.)),
        rect(10., 10., 20., 20.)
    );
}
