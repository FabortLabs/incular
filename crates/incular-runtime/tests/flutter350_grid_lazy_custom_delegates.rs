//! Child delegates passed to GridView.custom and SliverGrid remain lazy.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, GridView, ScrollController, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverGrid, SliverGridDelegate, Widget,
};
use std::{cell::RefCell, rc::Rc};

fn verify(direct: bool) {
    for known in [false, true] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let log = calls.clone();
        let limit = if known { 4 } else { 12 };
        let children = SliverChildBuilderDelegate::new(move |i| {
            log.borrow_mut().push(i);
            (i < limit).then(|| Widget::from(SizedBox::new().height(300.)).with_key(i as u64))
        });
        let children = if known {
            children.child_count(42)
        } else {
            children
        };
        let layout = SliverGridDelegate::fixed_cross_axis_count(1).main_axis_extent(100.);
        let scroll = ScrollController::new();
        let view = if direct {
            let sliver = Box::new(SliverGrid::delegate(children, layout)) as Box<dyn Sliver>;
            Widget::from(CustomScrollView::new([sliver]).controller(scroll.clone()))
        } else {
            Widget::from(GridView::custom(layout, children).controller(scroll.clone()))
        };
        assert!(
            calls.borrow().is_empty(),
            "called during construction: {:?}",
            calls.borrow()
        );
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

#[test]
fn grid_view_custom_honors_a_nullable_delegate() {
    verify(false);
}

#[test]
fn sliver_grid_delegate_honors_a_nullable_delegate() {
    verify(true);
}

#[test]
fn both_grid_delegate_paths_retain_a_key_that_moves_across_rows() {
    use incular_widgets::internal::Key;
    use std::cell::Cell;

    for direct in [false, true] {
        let observed = Rc::new(Cell::new(0));
        let scroll = ScrollController::new();
        let build = |ids: [u64; 4]| {
            let lookups = observed.clone();
            let children = SliverChildBuilderDelegate::new(move |index| {
                ids.get(index)
                    .map(|&id| Widget::from(SizedBox::new().height(100.)).with_key(id))
            })
            .child_count(ids.len())
            .find_child_index_callback(move |key| {
                lookups.set(lookups.get() + 1);
                let Key::Value(id) = key else { return None };
                ids.iter().position(|i| i == id)
            });
            let layout = SliverGridDelegate::fixed_cross_axis_count(2).main_axis_extent(100.);
            let view = if direct {
                let sliver = Box::new(SliverGrid::delegate(children, layout)) as Box<dyn Sliver>;
                Widget::from(CustomScrollView::new([sliver]).controller(scroll.clone()))
            } else {
                Widget::from(GridView::custom(layout, children).controller(scroll.clone()))
            };
            Directionality::new(TextDirection::Ltr, view).into()
        };
        let mut runtime = Runtime::new(build([1, 2, 3, 4])).unwrap();
        let viewport = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(viewport).unwrap();
        let key = 1_u64.into();
        let tile = runtime.tree().element_with_key(&key).unwrap();
        let before = runtime.tree().element_bounds(tile).unwrap();
        assert_eq!((before.origin.x, before.origin.y), (0., 0.));
        assert_eq!(observed.get(), 0);
        runtime
            .schedule_update(runtime.tree().root().unwrap(), build([4, 2, 3, 1]))
            .unwrap();
        runtime.run_frame(viewport).unwrap();
        assert!(observed.get() > 0);
        assert_eq!(runtime.tree().element_with_key(&key), Some(tile));
        let after = runtime.tree().element_bounds(tile).unwrap();
        assert_eq!((after.origin.x, after.origin.y), (400., 100.));
    }
}
