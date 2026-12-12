//! PageView's app delegate should not enumerate uncounted pages.
use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, PageController, PageView, SizedBox, SliverChildBuilderDelegate, Widget,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

#[test]
fn fractional_pages_keep_custom_delegates_lazy_and_resolve_the_first_null() {
    for known in [false, true] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let calls = log.clone();
        let limit = if known { 3 } else { 6 };
        let children = SliverChildBuilderDelegate::new(move |i| {
            calls.borrow_mut().push(i);
            (i < limit).then(|| Widget::from(SizedBox::new().height(300.)).with_key(i as u64))
        });
        let children = if known {
            children.child_count(42)
        } else {
            children
        };
        let controller = PageController::new().with_viewport_fraction(0.25);
        let view = PageView::custom(children)
            .scroll_direction(Axis::Vertical)
            .pad_ends(false)
            .controller(controller.clone());
        assert!(
            log.borrow().is_empty(),
            "called during construction: {:?}",
            log.borrow()
        );
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let viewport = Constraints::tight(Size::new(800., 600.));
        let mut time = Instant::now();
        runtime.run_frame_at(viewport, time).unwrap();
        let tree = runtime.tree();
        assert_eq!(
            tree.element_bounds(tree.element_with_key(&0_u64.into()).unwrap())
                .unwrap()
                .size
                .height,
            150.
        );
        assert_eq!(log.borrow().as_slice(), &[0, 1, 2, 3]);
        if known {
            assert_eq!(controller.metrics().max_scroll_extent, 0.);
        } else {
            assert_eq!(controller.metrics().max_scroll_extent, f32::INFINITY);
            assert!(controller.jump_to(450.));
            for _ in 0..180 {
                time += Duration::from_millis(16);
                runtime.run_frame_at(viewport, time).unwrap();
                if controller.offset() == 300. && !controller.is_scrolling() {
                    break;
                }
            }
            assert_eq!(log.borrow().as_slice(), &[0, 1, 2, 3, 4, 5, 6, 2]);
            assert_eq!(controller.metrics().max_scroll_extent, 300.);
            assert_eq!(controller.offset(), 300.);
        }
    }
}
