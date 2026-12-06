use std::{cell::RefCell, panic::AssertUnwindSafe, rc::Rc};

use incular_config::{AxisDirection, Constraints};
use incular_core::{Color, Size, time::Instant};
use incular_widgets::{
    ChildVicinity, LayoutBuilder, ScrollController, TwoDimensionalChildDelegate,
    TwoDimensionalConfigError, TwoDimensionalScrollView, TwoDimensionalScrollable,
    TwoDimensionalScrollableState, Widget, internal::WidgetTree,
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

fn child() -> Widget {
    Widget::box_(Size::new(200.0, 200.0), Color::WHITE)
}

#[test]
fn descendants_resolve_the_actual_two_attached_positions_and_missing_scope_is_distinct() {
    let captured = Rc::new(RefCell::new(None::<Rc<TwoDimensionalScrollableState>>));
    let delegate = TwoDimensionalChildDelegate::new(6, 6, {
        let captured = captured.clone();
        move |vicinity| {
            Some(if vicinity == ChildVicinity::new(0, 0) {
                let captured = captured.clone();
                Widget::from(LayoutBuilder::new(move |context, _| {
                    let found = TwoDimensionalScrollable::of(context);
                    assert!(Rc::ptr_eq(
                        &found,
                        &TwoDimensionalScrollable::maybe_of(context).unwrap()
                    ));
                    captured.replace(Some(found));
                    child()
                }))
            } else {
                child()
            })
        }
    });
    let view = TwoDimensionalScrollView::new(delegate.clone(), 200.0, 200.0);
    let h = view.scrollable().horizontal_controller();
    let v = view.scrollable().vertical_controller();
    let mut tree = WidgetTree::new();
    let root = tree.mount(view.into()).unwrap();
    frame(&mut tree);
    let resolved = captured
        .borrow()
        .clone()
        .expect("mounted descendant resolves scope");
    assert_eq!(resolved.horizontal_controller(), h);
    assert_eq!(resolved.vertical_controller(), v);
    assert_ne!(h, v);
    assert_ne!(h.attachment_id(), v.attachment_id());
    assert!(h.has_clients() && v.has_clients());
    assert_eq!((h.offset(), v.offset()), (0.0, 0.0));
    assert!(h.jump_to(57.0));
    assert!(v.jump_to(81.0));
    frame(&mut tree);
    assert_eq!(
        (
            resolved.horizontal_controller().offset(),
            resolved.vertical_controller().offset()
        ),
        (57.0, 81.0)
    );

    let replacement = TwoDimensionalScrollView::new(delegate, 200.0, 200.0);
    let new_h = replacement.scrollable().horizontal_controller();
    let new_v = replacement.scrollable().vertical_controller();
    tree.update(root, replacement.into()).unwrap();
    frame(&mut tree);
    frame(&mut tree);
    assert!(Rc::ptr_eq(&resolved, captured.borrow().as_ref().unwrap()));
    assert_eq!(resolved.horizontal_controller(), new_h);
    assert_eq!(resolved.vertical_controller(), new_v);
    assert!(new_h.has_clients() && new_v.has_clients());
    assert!(!h.has_clients() && !v.has_clients());

    let mut outside = WidgetTree::new();
    outside
        .mount(Widget::from(LayoutBuilder::new(move |context, _| {
            assert!(TwoDimensionalScrollable::maybe_of(context).is_none());
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                TwoDimensionalScrollable::of(context)
            }));
            let panic = result
                .err()
                .expect("lookup without a grid reports a missing scope");
            let message = panic
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("");
            assert!(message.contains("TwoDimensionalScrollable"));
            child()
        })))
        .unwrap();
    frame(&mut outside);
}

#[test]
fn neither_invalid_axis_changes_the_existing_scrollable_directions() {
    use AxisDirection::{Down, Left, Right, Up};
    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut scrollable = TwoDimensionalScrollable::new(h, v);
    for (directions, error) in [
        (
            (Right, Left),
            TwoDimensionalConfigError::VerticalNotVertical,
        ),
        (
            (Down, Up),
            TwoDimensionalConfigError::HorizontalNotHorizontal,
        ),
        (
            (Down, Left),
            TwoDimensionalConfigError::HorizontalNotHorizontal,
        ),
    ] {
        assert_eq!(
            scrollable.try_set_axis_directions(directions.0, directions.1),
            Err(error)
        );
        assert_eq!(scrollable.axis_directions(), (Right, Down));
    }
}

#[test]
fn invalid_scroll_view_axes_never_change_its_existing_directions() {
    use AxisDirection::{Down, Left, Right, Up};

    let delegate = TwoDimensionalChildDelegate::new(6, 6, |_| Some(child()));
    let mut view = TwoDimensionalScrollView::new(delegate, 200., 200.);
    view.try_set_axis_directions(Left, Up).unwrap();
    for (directions, error) in [
        (
            (Right, Left),
            TwoDimensionalConfigError::VerticalNotVertical,
        ),
        (
            (Down, Down),
            TwoDimensionalConfigError::HorizontalNotHorizontal,
        ),
        (
            (Up, Left),
            TwoDimensionalConfigError::HorizontalNotHorizontal,
        ),
    ] {
        assert_eq!(
            view.try_set_axis_directions(directions.0, directions.1),
            Err(error)
        );
        assert_eq!(view.scrollable().axis_directions(), (Left, Up));
        assert_eq!(view.viewport().axis_directions(), (Left, Up));
    }
}

#[test]
fn the_same_mounted_scope_receives_direction_and_drag_option_changes() {
    use incular_config::TargetPlatform;
    use incular_core::DragStartBehavior;
    use incular_widgets::DiagonalDragBehavior;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let trace = Rc::new(RefCell::new(Vec::new()));
        let delegate = TwoDimensionalChildDelegate::new(6, 6, {
            let trace = trace.clone();
            move |cell| {
                Some(if cell == ChildVicinity::new(0, 0) {
                    let trace = trace.clone();
                    LayoutBuilder::new(move |context, _| {
                        let mounted = TwoDimensionalScrollable::of(context);
                        trace.borrow_mut().push((
                            mounted.axis_directions(),
                            mounted.diagonal_drag_behavior(),
                            mounted.drag_start_behavior(),
                            mounted,
                        ));
                        child()
                    })
                    .into()
                } else {
                    child()
                })
            }
        });
        let h = ScrollController::new();
        let v = ScrollController::new();
        let scene = |changed| {
            let mut grid = TwoDimensionalScrollView::with_controllers(
                delegate.clone(),
                h.clone(),
                v.clone(),
                200.,
                200.,
            );
            if changed {
                grid.try_set_axis_directions(AxisDirection::Left, AxisDirection::Up)
                    .unwrap();
                grid.scrollable_mut()
                    .set_diagonal_drag_behavior(DiagonalDragBehavior::WeightedContinuous);
                grid = grid.drag_start_behavior(DragStartBehavior::Down);
            }
            Widget::environment_scope(platform, grid.into())
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(false)).unwrap();
        frame(&mut tree);
        let initial_scope = {
            let events = trace.borrow();
            let initial = events.last().expect("first cell built with a real scope");
            assert_eq!(initial.0, (AxisDirection::Right, AxisDirection::Down));
            assert_eq!(initial.1, DiagonalDragBehavior::None);
            assert_eq!(initial.2, DragStartBehavior::Start);
            initial.3.clone()
        };

        tree.update(root, scene(true)).unwrap();
        frame(&mut tree);
        frame(&mut tree);
        let events = trace.borrow();
        let updated = events.last().expect("cell rebuilt with updated settings");
        assert!(Rc::ptr_eq(&initial_scope, &updated.3));
        assert_eq!(updated.0, (AxisDirection::Left, AxisDirection::Up));
        assert_eq!(updated.1, DiagonalDragBehavior::WeightedContinuous);
        assert_eq!(updated.2, DragStartBehavior::Down);
        assert_eq!(h.metrics().axis_direction, AxisDirection::Left);
        assert_eq!(v.metrics().axis_direction, AxisDirection::Up);
    }
}

#[test]
fn rejecting_each_axis_conflict_leaves_a_live_grid_unchanged() {
    use AxisDirection::{Down, Right};
    use incular_core::Offset;
    use incular_widgets::GlobalKey;

    let first_key = GlobalKey::new();
    let delegate = TwoDimensionalChildDelegate::new(6, 6, move |vicinity| {
        Some(if vicinity == ChildVicinity::new(0, 0) {
            child().with_key(first_key)
        } else {
            child()
        })
    });
    let h = ScrollController::new();
    let v = ScrollController::new();
    let scene = || {
        TwoDimensionalScrollView::with_controllers(
            delegate.clone(),
            h.clone(),
            v.clone(),
            200.,
            200.,
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene().into()).unwrap();
    frame(&mut tree);
    assert!(h.jump_to(75.));
    assert!(v.jump_to(125.));
    frame(&mut tree);

    let cell = tree.element_with_key(&first_key.into()).unwrap();
    let expected_origin = Offset::new(-75., -125.);
    assert_eq!(tree.element_bounds(cell).unwrap().origin, expected_origin);
    let attached = (h.attachment_id(), v.attachment_id());
    let former = (h.metrics(), v.metrics());

    for (horizontal, vertical, error) in [
        (
            Down,
            Down,
            TwoDimensionalConfigError::HorizontalNotHorizontal,
        ),
        (Right, Right, TwoDimensionalConfigError::VerticalNotVertical),
        (
            Down,
            Right,
            TwoDimensionalConfigError::HorizontalNotHorizontal,
        ),
    ] {
        let mut rejected = scene();
        assert_eq!(
            rejected.try_set_axis_directions(horizontal, vertical),
            Err(error),
        );
        assert_eq!((h.metrics(), v.metrics()), former);
        tree.update(root, rejected.into()).unwrap();
        frame(&mut tree);
        assert_eq!((h.attachment_id(), v.attachment_id()), attached);
        assert_eq!((h.metrics(), v.metrics()), former);
        assert_eq!(tree.element_with_key(&first_key.into()), Some(cell));
        assert_eq!(tree.element_bounds(cell).unwrap().origin, expected_origin);
    }
}
