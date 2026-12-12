use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use incular_core::{Offset, Rect, Size};
use incular_scroll::{MetricOwner, MetricWriteError};
use incular_widgets::SignedWheelViewport;

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[test]
fn sparse_destination_windows_center_negative_and_positive_item_1000() {
    let touched = Rc::new(RefCell::new(BTreeMap::new()));
    let requests = touched.clone();
    let mut wheel = SignedWheelViewport::new(0, 100., move |index| {
        *requests.borrow_mut().entry(index).or_insert(0) += 1;
        Some(index)
    });
    let controller = wheel.controller();
    let size = |_: &i64, _| Size::new(400., 100.);
    let first = wheel.layout_with_measure(VIEW, size).unwrap();
    assert_eq!(first.selected_index, Some(0));
    assert_eq!(
        first
            .children
            .iter()
            .map(|row| row.index)
            .collect::<Vec<_>>(),
        (-3..=3).collect::<Vec<_>>()
    );
    for (offset, selected) in [(-100_000., -1000), (100_000., 1000), (-100_000., -1000)] {
        assert!(controller.jump_to(offset));
        let layout = wheel.layout_with_measure(VIEW, size).unwrap();
        assert_eq!(layout.offset, offset);
        assert_eq!(layout.selected_index, Some(selected));
        assert_eq!(
            layout
                .children
                .iter()
                .map(|row| row.index)
                .collect::<Vec<_>>(),
            (selected - 3..=selected + 3).collect::<Vec<_>>()
        );
        let row = layout
            .children
            .iter()
            .find(|row| row.index == selected)
            .unwrap();
        assert_eq!(row.child, selected);
        assert_eq!(
            row.untransformed_rect,
            Rect::from_origin_size(Offset::new(200., 250.), Size::new(400., 100.)),
        );
        assert_eq!(layout.hit_test(Offset::new(400., 300.)), Some(selected));
        assert_eq!(
            (layout.min_scroll_extent, layout.max_scroll_extent),
            (f32::NEG_INFINITY, f32::INFINITY)
        );
    }
    let calls = touched.borrow();
    assert_eq!(calls.len(), 21);
    assert!(calls.values().all(|count| *count == 1));
}

#[test]
fn discovers_both_negative_endpoints_without_walking_the_gap() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let observed = requests.clone();
    let mut wheel = SignedWheelViewport::new(-10, 100., move |index| {
        observed.borrow_mut().push(index);
        (-15..=-5).contains(&index).then_some(index)
    });
    let size = |_: &i64, _| Size::new(400., 100.);
    let controller = wheel.controller();
    let first = wheel.layout_with_measure(VIEW, size).unwrap();
    assert_eq!(first.selected_index, Some(-10));
    assert_eq!(
        first
            .children
            .iter()
            .map(|row| row.index)
            .collect::<Vec<_>>(),
        (-13..=-7).collect::<Vec<_>>()
    );

    assert!(controller.jump_to(-100_000.));
    let leading = wheel.layout_with_measure(VIEW, size).unwrap();
    assert_eq!(
        (leading.offset, leading.min_scroll_extent),
        (-1500., -1500.)
    );
    assert_eq!(leading.selected_index, Some(-15));

    assert!(controller.jump_to(100_000.));
    let trailing = wheel.layout_with_measure(VIEW, size).unwrap();
    assert_eq!(
        (trailing.offset, trailing.max_scroll_extent),
        (-500., -500.)
    );
    assert_eq!(trailing.selected_index, Some(-5));
    assert_eq!(
        (controller.min_offset(), controller.max_offset()),
        (-1500., -500.)
    );
    assert!(requests.borrow().len() < 35, "{:?}", requests.borrow());
}

#[test]
fn headless_rejection_does_not_run_the_delegate_or_measure_a_foreign_position() {
    let mut wheel: SignedWheelViewport<i64> = SignedWheelViewport::new(-10, 100., |_| {
        panic!("foreign controller must not be measured")
    });
    let controller = wheel.controller();
    let _owner = controller.try_attach(MetricOwner::of_tree(7)).unwrap();
    let result = wheel.layout_with_measure(VIEW, |_, _| {
        panic!("foreign controller must not be measured")
    });
    assert!(matches!(
        result,
        Err(MetricWriteError::AttachedOwner { owner_tree: 7 })
    ));
}
