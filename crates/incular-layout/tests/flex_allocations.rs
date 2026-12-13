//! `layout_flex` allocates only the returned child-layout vector.

use incular_tests::alloc::ALLOCATIONS;
use std::cell::Cell;

use incular_layout::{Constraints, Flex, FlexChild, MainAxisSize, Size, layout_flex};

#[test]
fn flex_layout_allocates_only_its_result() {
    // Before the change each call allocated a temporary size vector besides
    // the result vector: two allocations per call.
    const BEFORE: usize = 2;
    let children: Vec<FlexChild> = (0..64)
        .map(|index| {
            if index % 3 == 0 {
                FlexChild::expanded(Size::new(10., 20.), 1)
            } else {
                FlexChild::new(Size::new(30., 10. + index as f32))
            }
        })
        .collect();
    let config = Flex::row().with_main_axis_size(MainAxisSize::Max);
    let constraints = Constraints::tight(Size::new(800., 600.));
    let _ = layout_flex(constraints, &children, config);
    let start = ALLOCATIONS.with(Cell::get);
    let result = layout_flex(constraints, &children, config);
    let after = ALLOCATIONS.with(Cell::get) - start;
    println!("layout_flex allocations: before {BEFORE}, after {after}");
    assert_eq!(result.children.len(), children.len());
    assert!(after < BEFORE, "allocated {after} times");
}
