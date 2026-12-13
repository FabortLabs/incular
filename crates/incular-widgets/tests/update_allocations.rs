//! Unchanged updates must reuse shared widget descriptors instead of copying
//! them. This binary installs a counting allocator, so it holds one test only.

use incular_tests::alloc::ALLOCATIONS;
use std::cell::Cell;

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::{Key, WidgetTree};
use incular_widgets::{Column, Text, Widget};

fn allocations_during(f: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    f();
    ALLOCATIONS.with(Cell::get) - before
}

#[test]
fn unchanged_update_does_not_copy_leaf_descriptors() {
    const LEAVES: usize = 1_000;
    let children: Vec<Widget> = (0..LEAVES)
        .map(|index| {
            Widget::from(
                Text::new(format!("row {index}"))
                    .text_direction(incular_widgets::TextDirection::Ltr),
            )
            .with_key(Key::Value(index as u64))
        })
        .collect();
    let mut tree = WidgetTree::default();
    let root = tree
        .mount(Column::new(children.clone()).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(600., 6_000.)))
        .expect("layout");

    let next: Widget = Column::new(children).into();
    let allocations = allocations_during(|| tree.update(root, next).expect("update"));

    // Child-list bookkeeping allocates a handful of buffers per update; a
    // per-leaf descriptor copy would allocate at least once per leaf.
    assert!(
        allocations < LEAVES / 4,
        "unchanged update allocated {allocations} times for {LEAVES} leaves"
    );
}
