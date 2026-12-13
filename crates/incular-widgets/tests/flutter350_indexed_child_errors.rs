//! Mounted grid and page builders must keep a throwing slot distinct from null.
#![cfg(panic = "unwind")]

use std::{cell::RefCell, rc::Rc};

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, FlutterError, Size};
use incular_rendering::PaintCommand;
use incular_widgets::{
    CustomScrollView, Directionality, GridView, PageController, PageView, ScrollController, Sliver,
    SliverFillViewport, SliverGrid, SliverGridDelegate, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 400.,
    height: 160.,
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
}

fn item(index: usize) -> Widget {
    Widget::box_(Size::new(40., 40.), Color::WHITE).with_key(index as u64)
}

fn fallback_drawn(tree: &mut WidgetTree) -> bool {
    let fallback = if cfg!(debug_assertions) {
        0xf0900000
    } else {
        0xf0c0c0c0
    };
    tree.paint().expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::Rect { color, .. } if color.to_argb32() == fallback)
    })
}

fn watch(operation: impl FnOnce(&RefCell<Vec<String>>)) {
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || operation(&reports),
    );
}

#[test]
fn a_grid_panic_paints_a_middle_fallback_but_none_still_ends_the_sequence() {
    let built = Rc::new(RefCell::new(Vec::new()));
    let grid = GridView::builder_unbounded(SliverGridDelegate::fixed_cross_axis_count(4), {
        let built = built.clone();
        move |index| {
            built.borrow_mut().push(index);
            match index {
                1 => panic!("grid callback failed"),
                3 => None,
                index => Some(item(index)),
            }
        }
    });
    watch(|reports| {
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, grid).into())
            .unwrap();
        frame(&mut tree);
        assert_eq!(*reports.borrow(), ["grid callback failed"]);
        assert!(fallback_drawn(&mut tree));
        let first = tree.element_with_key(&Key::from(0_u64)).unwrap();
        let third = tree.element_with_key(&Key::from(2_u64)).unwrap();
        let first_bounds = tree.element_bounds(first).unwrap();
        let third_bounds = tree.element_bounds(third).unwrap();
        assert_eq!(third_bounds.origin.x - first_bounds.origin.x, 200.);
        assert_eq!(*built.borrow(), [0, 1, 2, 3]);
        frame(&mut tree);
        assert_eq!(*reports.borrow(), ["grid callback failed"]);
        assert_eq!(tree.element_with_key(&Key::from(2_u64)), Some(third));
    });
}

#[test]
fn a_page_panic_paints_the_fallback_and_does_not_block_later_navigation() {
    let page = PageController::new();
    let pages = PageView::builder(3, |index| {
        if index == 1 {
            panic!("page callback failed");
        }
        item(index)
    })
    .controller(page.clone());
    watch(|reports| {
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, pages).into())
            .unwrap();
        frame(&mut tree);
        assert!(reports.borrow().is_empty());
        assert!(tree.element_with_key(&Key::from(0_u64)).is_some());

        assert!(page.jump_to_page(1));
        frame(&mut tree);
        assert_eq!(page.page(), Some(1.));
        assert_eq!(*reports.borrow(), ["page callback failed"]);
        assert!(fallback_drawn(&mut tree));
        frame(&mut tree);
        assert_eq!(*reports.borrow(), ["page callback failed"]);

        assert!(page.jump_to_page(2));
        frame(&mut tree);
        assert_eq!(page.page(), Some(2.));
        assert!(tree.element_with_key(&Key::from(2_u64)).is_some());
        assert!(!fallback_drawn(&mut tree));
        assert_eq!(*reports.borrow(), ["page callback failed"]);
    });
}

#[test]
fn direct_sliver_grid_builder_preserves_the_failed_slot_and_optional_end() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let grid = SliverGrid::builder_unbounded(SliverGridDelegate::fixed_cross_axis_count(4), {
        let calls = calls.clone();
        move |index| {
            calls.borrow_mut().push(index);
            match index {
                1 => panic!("direct sliver grid failed"),
                3 => None,
                index => Some(item(index)),
            }
        }
    });
    watch(|reports| {
        let mut tree = WidgetTree::new();
        let scroll = CustomScrollView::new([Box::new(grid) as Box<dyn Sliver>]);
        tree.mount(Directionality::new(TextDirection::Ltr, scroll).into())
            .unwrap();
        frame(&mut tree);
        assert_eq!(*reports.borrow(), ["direct sliver grid failed"]);
        assert!(fallback_drawn(&mut tree));
        let first = tree.element_with_key(&Key::from(0_u64)).unwrap();
        let third = tree.element_with_key(&Key::from(2_u64)).unwrap();
        let first_bounds = tree.element_bounds(first).unwrap();
        let third_bounds = tree.element_bounds(third).unwrap();
        assert_eq!(third_bounds.origin.x - first_bounds.origin.x, 200.);
        assert_eq!(*calls.borrow(), [0, 1, 2, 3]);
        frame(&mut tree);
        assert_eq!(*reports.borrow(), ["direct sliver grid failed"]);
        assert_eq!(tree.element_with_key(&Key::from(2_u64)), Some(third));
    });
}

#[test]
fn direct_sliver_fill_builder_preserves_the_later_pages() {
    let controller = ScrollController::new();
    let fill = SliverFillViewport::builder(3, |index| {
        if index == 1 {
            panic!("direct sliver fill failed");
        }
        item(index)
    });
    let scroll = CustomScrollView::new([Box::new(fill) as Box<dyn Sliver>])
        .controller(controller.clone())
        .scroll_direction(Axis::Horizontal)
        .cache_extent(0.);
    watch(|reports| {
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, scroll).into())
            .unwrap();
        frame(&mut tree);
        assert!(reports.borrow().is_empty());
        assert!(tree.element_with_key(&Key::from(0_u64)).is_some());
        assert_eq!(controller.max_offset(), 800.);

        assert!(controller.jump_to(400.));
        frame(&mut tree);
        assert_eq!(*reports.borrow(), ["direct sliver fill failed"]);
        assert!(fallback_drawn(&mut tree));
        frame(&mut tree);
        assert_eq!(reports.borrow().len(), 1);

        assert!(controller.jump_to(800.));
        frame(&mut tree);
        let last = tree.element_with_key(&Key::from(2_u64)).unwrap();
        assert_eq!(tree.element_bounds(last).unwrap().origin.x, 0.);
        assert!(!fallback_drawn(&mut tree));
        assert_eq!(reports.borrow().len(), 1);
    });
}

fn direct_list_item(index: usize) -> Widget {
    if index == 1 {
        panic!("direct sliver list failed");
    }
    item(index)
}

fn check_direct_list_recovery(sliver: impl Sliver + 'static, third_y: f32) {
    watch(|reports| {
        let mut tree = WidgetTree::new();
        let scroll = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]);
        tree.mount(Directionality::new(TextDirection::Ltr, scroll).into())
            .unwrap();
        frame(&mut tree);
        let first = tree.element_with_key(&Key::from(0_u64)).unwrap();
        let third = tree.element_with_key(&Key::from(2_u64)).unwrap();
        assert_eq!(tree.element_bounds(first).unwrap().origin.y, 0.);
        assert_eq!(tree.element_bounds(third).unwrap().origin.y, third_y);
        assert_eq!(*reports.borrow(), ["direct sliver list failed"]);
        assert!(fallback_drawn(&mut tree));
        frame(&mut tree);
        assert_eq!(*reports.borrow(), ["direct sliver list failed"]);
        assert_eq!(tree.element_with_key(&Key::from(2_u64)), Some(third));
    });
}

#[test]
fn direct_fixed_extent_list_builder_keeps_a_failed_row() {
    check_direct_list_recovery(
        incular_widgets::SliverFixedExtentList::new(3, 40., direct_list_item),
        80.,
    );
}

#[test]
fn direct_prototype_extent_list_builder_keeps_a_failed_row() {
    check_direct_list_recovery(
        incular_widgets::SliverPrototypeExtentList::new(
            3,
            incular_widgets::SizedBox::square(45.),
            direct_list_item,
        ),
        90.,
    );
}

#[test]
fn direct_varied_extent_list_builder_keeps_a_failed_row() {
    check_direct_list_recovery(
        incular_widgets::SliverVariedExtentList::new(
            3,
            |index| [30., 60., 35.][index],
            direct_list_item,
        ),
        90.,
    );
}

#[test]
fn direct_layout_extent_list_builder_keeps_a_failed_row() {
    check_direct_list_recovery(
        incular_widgets::SliverVariedExtentList::with_layout_dimensions(
            3,
            |index, _| [30., 60., 35.].get(index).copied(),
            direct_list_item,
        ),
        90.,
    );
}
