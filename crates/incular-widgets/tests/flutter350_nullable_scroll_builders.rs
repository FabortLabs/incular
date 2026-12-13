//! Mounted counterparts to the finite early-end registrations in scroll_view_test.dart.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_widgets::{
    Center, ListView, ScrollController, SizedBox, Text, Widget, WidgetsApp,
    internal::{Key, WidgetTree},
};

fn mount(view: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(WidgetsApp::new(Center::new(view)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    tree
}

fn item(index: usize) -> Widget {
    Widget::from(Text::new("item")).with_key(index as u64)
}

#[test]
fn a_nullable_list_builder_stops_at_the_first_missing_child() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let build_calls = calls.clone();
    let controller = ScrollController::new();
    let view = ListView::builder(42, move |index| {
        build_calls.borrow_mut().push(index);
        (index != 5).then(|| item(index))
    })
    .controller(controller.clone());
    assert!(
        calls.borrow().is_empty(),
        "constructing the list must stay lazy"
    );
    let tree = mount(view);
    for index in 0..42 {
        assert_eq!(
            tree.element_with_key(&Key::Value(index)).is_some(),
            index < 5,
            "index {index}",
        );
    }
    assert_eq!(*calls.borrow(), [0, 1, 2, 3, 4, 5]);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(controller.max_offset(), 0.);
}

#[test]
fn a_nullable_separated_list_keeps_the_separator_before_the_missing_item() {
    let items = Rc::new(RefCell::new(Vec::new()));
    let separators = Rc::new(RefCell::new(Vec::new()));
    let item_calls = items.clone();
    let separator_calls = separators.clone();
    let view = ListView::separated(
        42,
        move |index| {
            item_calls.borrow_mut().push(index);
            (index != 5).then(|| item(index))
        },
        move |index| {
            separator_calls.borrow_mut().push(index);
            Widget::from(Text::new("separator")).with_key(100 + index as u64)
        },
    );
    assert!(items.borrow().is_empty() && separators.borrow().is_empty());
    let tree = mount(view);
    for index in 0..42 {
        assert_eq!(
            tree.element_with_key(&Key::Value(index)).is_some(),
            index < 5
        );
        assert_eq!(
            tree.element_with_key(&Key::Value(100 + index)).is_some(),
            index < 5,
        );
    }
    assert_eq!(*items.borrow(), [0, 1, 2, 3, 4, 5]);
    assert_eq!(*separators.borrow(), [0, 1, 2, 3, 4]);
}

#[test]
fn early_end_caps_fixed_prototype_and_layout_callback_extents() {
    for mode in 0..3 {
        let controller = ScrollController::new();
        let view = ListView::builder(42, |index| (index < 5).then(|| item(index)))
            .controller(controller.clone());
        let view = match mode {
            0 => view.item_extent(80.),
            1 => view.prototype_item(SizedBox::new().height(80.)),
            _ => view.item_extent_builder_with_dimensions(|_, _| Some(80.)),
        };
        let tree = mount(view);
        for index in 0..5 {
            let row = tree.element_with_key(&Key::Value(index)).unwrap();
            let bounds = tree.element_bounds(row).unwrap();
            assert_eq!(bounds.origin.y, index as f32 * 80., "mode {mode}");
            assert_eq!(bounds.size.height, 80., "mode {mode}");
        }
        assert!(tree.element_with_key(&Key::Value(5)).is_none());
        assert_eq!(controller.max_offset(), 0., "mode {mode}");
    }
}

#[test]
fn a_nullable_grid_stops_partway_through_its_first_row() {
    use incular_widgets::{GridView, SliverGridDelegate};
    let calls = Rc::new(RefCell::new(Vec::new()));
    let build_calls = calls.clone();
    let controller = ScrollController::new();
    let view = GridView::builder(
        42,
        SliverGridDelegate::fixed_cross_axis_count(42),
        move |index| {
            build_calls.borrow_mut().push(index);
            (index != 5).then(|| item(index))
        },
    )
    .controller(controller.clone());
    assert!(calls.borrow().is_empty());
    let tree = mount(view);
    for index in 0..42 {
        assert_eq!(
            tree.element_with_key(&Key::Value(index)).is_some(),
            index < 5
        );
    }
    assert_eq!(*calls.borrow(), [0, 1, 2, 3, 4, 5]);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(controller.max_offset(), 0.);
}

#[test]
fn a_nullable_page_builder_stops_inside_a_fractional_viewport() {
    use incular_widgets::{PageController, PageView};
    let calls = Rc::new(RefCell::new(Vec::new()));
    let build_calls = calls.clone();
    let page = PageController::new().with_viewport_fraction(1. / 5.);
    let view = PageView::builder(5, move |index| {
        build_calls.borrow_mut().push(index);
        (index != 2).then(|| item(index))
    })
    .controller(page.clone());
    assert!(calls.borrow().is_empty());
    let tree = mount(view);
    for index in 0..5 {
        assert_eq!(
            tree.element_with_key(&Key::Value(index)).is_some(),
            index < 2
        );
    }
    assert_eq!(*calls.borrow(), [0, 1, 2]);
    assert_eq!(page.scroll_controller().max_offset(), 160.);
    assert_eq!(page.scroll_controller().offset(), 0.);
}
