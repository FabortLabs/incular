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
