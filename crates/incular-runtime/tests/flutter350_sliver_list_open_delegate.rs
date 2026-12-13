//! An omitted builder count must not enumerate the source during construction.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollController, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverList, Widget,
};
use std::{cell::RefCell, rc::Rc};

fn verify_uncounted(delegated: bool) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let calls = log.clone();
    let build = move |index| -> Option<Widget> {
        calls.borrow_mut().push(index);
        (index < 12).then(|| SizedBox::new().height(100.).into())
    };
    let list = if delegated {
        SliverList::delegate(SliverChildBuilderDelegate::new(build))
    } else {
        SliverList::builder_unbounded(build)
    };
    let slivers = [Box::new(list) as Box<dyn Sliver>];
    let scroll = ScrollController::new();
    let view = CustomScrollView::new(slivers).controller(scroll.clone());
    assert!(
        log.borrow().is_empty(),
        "construction called {:?}",
        log.borrow()
    );
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));

    runtime.run_frame(viewport).unwrap();
    assert_eq!(*log.borrow(), (0..9).collect::<Vec<_>>());
    assert_eq!(scroll.metrics().max_scroll_extent, f32::INFINITY);
    assert!(scroll.jump_to(600.));
    runtime.run_frame(viewport).unwrap();
    assert_eq!(*log.borrow(), (0..13).collect::<Vec<_>>());
    assert_eq!(scroll.metrics().max_scroll_extent, 600.);
}

#[test]
fn an_uncounted_sliver_list_delegate_is_lazy_and_resolves_its_end() {
    verify_uncounted(true);
}

#[test]
fn an_uncounted_direct_sliver_builder_uses_the_same_open_end_contract() {
    verify_uncounted(false);
}

#[test]
fn a_declared_count_does_not_replace_a_null_row_with_a_placeholder() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let calls = log.clone();
    let builder = SliverChildBuilderDelegate::new(move |index| {
        calls.borrow_mut().push(index);
        (index < 4).then(|| SizedBox::new().height(100.).into())
    })
    .child_count(42);
    let slivers = [Box::new(SliverList::delegate(builder)) as Box<dyn Sliver>];
    let scroll = ScrollController::new();
    let view = CustomScrollView::new(slivers).controller(scroll.clone());
    assert!(log.borrow().is_empty());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(log.borrow().as_slice(), &[0, 1, 2, 3, 4]);
    assert_eq!(scroll.content_extent(), 400.);
    assert_eq!(scroll.metrics().max_scroll_extent, 0.);
}
