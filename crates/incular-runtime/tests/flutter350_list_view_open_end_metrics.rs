//! A ListView reports the trailing edge only once its nullable delegate ends.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, Widget};
use std::{cell::RefCell, rc::Rc};

#[test]
fn fixed_and_variable_lists_publish_infinity_until_the_first_null() {
    for fixed in [false, true] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let built = log.clone();
        let scroll = ScrollController::new();
        let list = ListView::builder_unbounded(move |i| {
            built.borrow_mut().push(i);
            (i < 12).then(|| Widget::box_(Size::new(800., 100.), Color::BLACK).with_key(i as u64))
        })
        .controller(scroll.clone());
        let list = if fixed { list.item_extent(100.) } else { list };
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
        let constraints = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(constraints).unwrap();
        assert_eq!(
            scroll.metrics().max_scroll_extent,
            f32::INFINITY,
            "fixed={fixed}"
        );
        assert_eq!(
            log.borrow().as_slice(),
            &(0..9).collect::<Vec<_>>(),
            "fixed={fixed}"
        );

        assert!(scroll.jump_to(600.));
        runtime.run_frame(constraints).unwrap();
        assert_eq!(scroll.metrics().max_scroll_extent, 600., "fixed={fixed}");
        assert_eq!(scroll.offset(), 600.);
        assert_eq!(
            log.borrow().as_slice(),
            &(0..13).collect::<Vec<_>>(),
            "fixed={fixed}"
        );
        assert!(runtime.tree().element_with_key(&12_u64.into()).is_none());
    }
}
