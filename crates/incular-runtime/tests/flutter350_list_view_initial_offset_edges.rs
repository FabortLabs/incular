//! Variable-size geometry and the bounded-work fast path for initial scroll offsets.
use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, SizedBox, Widget};
use std::{cell::RefCell, rc::Rc};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[test]
fn an_initially_offset_mixed_list_keeps_its_measured_row_offsets() {
    const SIZES: [f32; 5] = [140., 80., 230., 60., 90.];
    let controller = ScrollController::new().with_initial_scroll_offset(270.);
    let rows = ListView::builder_unbounded(|index| {
        Widget::from(SizedBox::new().height(SIZES[index % SIZES.len()])).with_key(index as u64)
    })
    .controller(controller.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, rows).into()).unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert_eq!(controller.offset(), 270.);
    let tree = runtime.tree();
    for (i, y) in [0., 140., 220., 450., 510., 600., 740., 820.]
        .into_iter()
        .enumerate()
    {
        let id = tree.element_with_key(&(i as u64).into()).unwrap();
        assert_eq!(
            tree.element_bounds(id),
            Some(Rect::from_origin_size(
                Offset::new(0., y - 270.),
                Size::new(800., SIZES[i % SIZES.len()])
            )),
            "row {i}"
        );
    }
}

#[test]
fn a_genuinely_deep_initial_seek_does_not_walk_the_skipped_prefix() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let calls = log.clone();
    let controller = ScrollController::new().with_initial_scroll_offset(50_000.);
    let rows = ListView::builder_unbounded(move |index| {
        calls.borrow_mut().push(index);
        SizedBox::new().height(48.)
    })
    .controller(controller.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, rows).into()).unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert_eq!(controller.offset(), 50_000.);
    let log = log.borrow();
    assert!(log.len() < 64, "builder calls: {log:?}");
    assert!(
        log.iter().any(|&index| index >= 1000),
        "builder calls: {log:?}"
    );
    assert!(!log.iter().any(|&index| (1..1000).contains(&index)));
}
