//! Custom ListView delegates stay lazy and can return no item before a count.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, ListView, ScrollController, SizedBox, SliverChildBuilderDelegate,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn custom_view_construction_does_not_count_children_and_null_ends_layout() {
    for count in [None, Some(42)] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let observed = calls.clone();
        let end = if count.is_none() { 12 } else { 4 };
        let delegate = SliverChildBuilderDelegate::new(move |index| {
            observed.borrow_mut().push(index);
            (index < end).then(|| SizedBox::new().height(100.).into())
        });
        let delegate = if let Some(count) = count {
            delegate.child_count(count)
        } else {
            delegate
        };
        let scroll = ScrollController::new();
        let list = ListView::custom(delegate).controller(scroll.clone());
        let widget = Directionality::new(TextDirection::Ltr, list).into();
        let mut runtime = Runtime::new(widget).unwrap();
        assert!(
            calls.borrow().is_empty(),
            "construction called {:?}",
            calls.borrow()
        );
        let viewport = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(viewport).unwrap();
        if count.is_none() {
            assert_eq!(*calls.borrow(), (0..9).collect::<Vec<_>>());
            assert_eq!(scroll.metrics().max_scroll_extent, f32::INFINITY);
            assert!(scroll.jump_to(600.));
            runtime.run_frame(viewport).unwrap();
            assert_eq!(*calls.borrow(), (0..13).collect::<Vec<_>>());
            assert_eq!(scroll.metrics().max_scroll_extent, 600.);
        } else {
            assert_eq!(calls.borrow().as_slice(), &[0, 1, 2, 3, 4]);
            assert_eq!(scroll.content_extent(), 400.);
            assert_eq!(scroll.metrics().max_scroll_extent, 0.);
        }
    }
}

#[test]
fn custom_list_uses_delegate_key_lookup_when_the_source_reorders() {
    use incular_core::Color;
    use incular_widgets::{Widget, internal::Key};
    use std::cell::Cell;

    let lookups = Rc::new(Cell::new(0));
    let scroll = ScrollController::new();
    let build = |ids: [u64; 3]| {
        let observed = lookups.clone();
        let delegate = SliverChildBuilderDelegate::new(move |i| {
            ids.get(i)
                .map(|&id| Widget::box_(Size::new(800., 100.), Color::BLACK).with_key(id))
        })
        .child_count(ids.len())
        .find_child_index_callback(move |key| {
            observed.set(observed.get() + 1);
            let Key::Value(id) = key else { return None };
            ids.iter().position(|i| i == id)
        });
        Directionality::new(
            TextDirection::Ltr,
            ListView::custom(delegate).controller(scroll.clone()),
        )
        .into()
    };
    let mut runtime = Runtime::new(build([1, 2, 3])).unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(viewport).unwrap();
    let key = 1_u64.into();
    let prior = runtime.tree().element_with_key(&key).unwrap();
    assert_eq!(runtime.tree().element_bounds(prior).unwrap().origin.y, 0.);
    assert_eq!(lookups.get(), 0);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), build([2, 1, 3]))
        .unwrap();
    runtime.run_frame(viewport).unwrap();
    assert!(lookups.get() > 0);
    assert_eq!(runtime.tree().element_with_key(&key), Some(prior));
    assert_eq!(runtime.tree().element_bounds(prior).unwrap().origin.y, 100.);
}
