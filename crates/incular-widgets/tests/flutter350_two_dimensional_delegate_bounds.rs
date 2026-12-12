use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_scroll::ScrollController;
use incular_widgets::{
    ChildVicinity, InvalidChildVicinity, TwoDimensionalChildDelegate, TwoDimensionalConfigError,
    TwoDimensionalViewport, Widget, internal::WidgetTree,
};

#[test]
fn bounded_builder_requests_past_either_maximum_never_invoke_the_callback() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let delegate = TwoDimensionalChildDelegate::try_from_max_indices(0, 0, {
        let calls = calls.clone();
        move |vicinity| {
            calls.borrow_mut().push(vicinity);
            Some(vicinity)
        }
    })
    .unwrap();
    assert_eq!((delegate.column_count(), delegate.row_count()), (1, 1));
    for outside in [
        ChildVicinity::new(1, 0),
        ChildVicinity::new(0, 1),
        ChildVicinity::new(1, 1),
        ChildVicinity::new(usize::MAX, usize::MAX),
    ] {
        assert_eq!(delegate.build(outside), None);
    }
    assert!(calls.borrow().is_empty());
    let only = ChildVicinity::new(0, 0);
    assert_eq!(delegate.build(only), Some(only));
    assert_eq!(&*calls.borrow(), &[only]);
}

#[test]
fn signed_cell_requests_cannot_turn_invalid_vicinities_into_large_indices() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let delegate = TwoDimensionalChildDelegate::new(1, 1, {
        let calls = calls.clone();
        move |vicinity| {
            calls.borrow_mut().push(vicinity);
            Some(vicinity)
        }
    });
    let request = |indices| ChildVicinity::try_from(indices).map(|cell| delegate.build(cell));
    for (x_index, y_index) in [(-1, -1), (-1, 0), (0, -1), (isize::MIN, 0)] {
        assert_eq!(
            request((x_index, y_index)),
            Err(InvalidChildVicinity { x_index, y_index })
        );
    }
    assert_eq!(request((isize::MAX, 0)), Ok(None));
    assert!(calls.borrow().is_empty());
    let valid = ChildVicinity::new(0, 0);
    assert_eq!(request((0, 0)), Ok(Some(valid)));
    assert_eq!(calls.borrow().as_slice(), [valid]);
}

#[test]
fn inclusive_bounds_accept_minus_one_and_reject_lower_values_without_mutating() {
    use TwoDimensionalConfigError::{InvalidMaxXIndex, InvalidMaxYIndex};
    let invalid_x = TwoDimensionalChildDelegate::<()>::try_from_max_indices(-2, 0, |_| Some(()));
    let invalid_y = TwoDimensionalChildDelegate::<()>::try_from_max_indices(0, -2, |_| Some(()));
    assert!(matches!(invalid_x, Err(InvalidMaxXIndex)));
    assert!(matches!(invalid_y, Err(InvalidMaxYIndex)));

    let mut bounded = TwoDimensionalChildDelegate::try_from_max_indices(0, 0, |_| Some(7)).unwrap();
    bounded.set_max_x_index(-1).unwrap();
    assert_eq!(bounded.set_max_x_index(-2), Err(InvalidMaxXIndex));
    assert_eq!((bounded.column_count(), bounded.row_count()), (0, 1));
    assert_eq!(bounded.build(ChildVicinity::new(0, 0)), None);
    bounded.set_max_x_index(0).unwrap();
    assert_eq!(bounded.build(ChildVicinity::new(0, 0)), Some(7));
    bounded.set_max_y_index(-1).unwrap();
    assert_eq!(bounded.set_max_y_index(-2), Err(InvalidMaxYIndex));
    assert_eq!((bounded.column_count(), bounded.row_count()), (1, 0));
    assert_eq!(bounded.build(ChildVicinity::new(0, 0)), None);
}

#[test]
fn an_eager_delegate_returns_none_for_short_rows_and_outside_list_bounds() {
    let delegate = TwoDimensionalChildDelegate::from_rows(vec![vec![0u8], vec![1, 2]]);
    assert_eq!(delegate.build(ChildVicinity::new(0, 0)), Some(0));
    assert_eq!(delegate.build(ChildVicinity::new(1, 0)), None);
    assert_eq!(delegate.build(ChildVicinity::new(1, 1)), Some(2));
    assert_eq!(delegate.build(ChildVicinity::new(2, 1)), None);
    assert_eq!(delegate.build(ChildVicinity::new(1, 2)), None);
}

#[test]
fn rebinding_a_live_viewport_respects_empty_and_expanded_axes() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut delegate = TwoDimensionalChildDelegate::try_from_max_indices(0, 0, {
        let calls = calls.clone();
        move |vicinity| {
            calls.borrow_mut().push(vicinity);
            Some(Widget::box_(Size::new(30., 20.), Color::WHITE))
        }
    })
    .unwrap();
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let make = |delegate| {
        TwoDimensionalViewport::new(delegate, horizontal.clone(), vertical.clone(), 20., 30.).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(delegate.clone())).unwrap();
    let bounds = Constraints::tight(Size::new(90., 60.));
    tree.layout(bounds).unwrap();
    assert_eq!(tree.children(root).unwrap().len(), 1);
    assert_eq!(&*calls.borrow(), &[ChildVicinity::new(0, 0)]);

    delegate.set_max_y_index(-1).unwrap();
    tree.update(root, make(delegate.clone())).unwrap();
    tree.layout(bounds).unwrap();
    assert!(tree.children(root).unwrap().is_empty());
    assert_eq!(calls.borrow().len(), 1);

    delegate.set_max_y_index(0).unwrap();
    delegate.set_max_x_index(1).unwrap();
    tree.update(root, make(delegate)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(tree.children(root).unwrap().len(), 2);
    assert_eq!(
        &calls.borrow()[1..],
        &[ChildVicinity::new(0, 0), ChildVicinity::new(1, 0)]
    );
}
