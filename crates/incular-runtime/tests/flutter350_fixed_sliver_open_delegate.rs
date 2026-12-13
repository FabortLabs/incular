//! A fixed sliver must not pre-count nullable children.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollController, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverFixedExtentList, Widget,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn a_fixed_sliver_honors_a_nullable_delegate_and_its_own_item_extent() {
    for known in [false, true] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let log = calls.clone();
        let limit = if known { 4 } else { 12 };
        let delegate = SliverChildBuilderDelegate::new(move |i| {
            log.borrow_mut().push(i);
            (i < limit).then(|| Widget::from(SizedBox::new().height(300.)).with_key(i as u64))
        });
        let delegate = if known {
            delegate.child_count(42)
        } else {
            delegate
        };
        let fixed = SliverFixedExtentList::delegate(100., delegate);
        assert!(
            calls.borrow().is_empty(),
            "called during construction: {:?}",
            calls.borrow()
        );
        let scroll = ScrollController::new();
        let slivers = [Box::new(fixed) as Box<dyn Sliver>];
        let view = CustomScrollView::new(slivers).controller(scroll.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let viewport = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(viewport).unwrap();
        let tree = runtime.tree();
        assert_eq!(
            tree.element_bounds(tree.element_with_key(&0_u64.into()).unwrap())
                .unwrap()
                .size
                .height,
            100.
        );
        if known {
            assert_eq!(calls.borrow().as_slice(), &[0, 1, 2, 3, 4]);
            assert_eq!(scroll.metrics().max_scroll_extent, 0.);
        } else {
            assert_eq!(*calls.borrow(), (0..9).collect::<Vec<_>>());
            assert_eq!(scroll.metrics().max_scroll_extent, f32::INFINITY);
            assert!(scroll.jump_to(600.));
            runtime.run_frame(viewport).unwrap();
            assert_eq!(*calls.borrow(), (0..13).collect::<Vec<_>>());
            assert_eq!(scroll.offset(), 600.);
            assert_eq!(scroll.metrics().max_scroll_extent, 600.);
        }
    }
}
