//! Irregular tile positions must not force eager child-count discovery.
use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollController, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverGrid, SliverGridGeometry, SliverGridLayout, Widget,
};
use std::{cell::RefCell, rc::Rc};

struct Pattern;
impl SliverGridLayout for Pattern {
    fn min_child_index_for_scroll_offset(&self, offset: f32) -> usize {
        (offset / 100.) as usize
    }
    fn max_child_index_for_scroll_offset(&self, offset: f32) -> usize {
        ((offset / 100.).ceil() as usize).saturating_sub(1)
    }
    fn geometry_for_child_index(&self, i: usize) -> SliverGridGeometry {
        SliverGridGeometry {
            scroll_offset: i as f32 * 100.,
            cross_axis_offset: if i.is_multiple_of(2) { 20. } else { 350. },
            main_axis_extent: 100.,
            cross_axis_extent: 200.,
        }
    }
    fn compute_max_scroll_offset(&self, child_count: usize) -> f32 {
        child_count as f32 * 100.
    }
}

#[test]
fn an_arbitrary_grid_uses_its_geometry_and_does_not_precount_children() {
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
        let grid = SliverGrid::custom_layout(children, |_| Pattern);
        assert!(
            calls.borrow().is_empty(),
            "construction called {:?}",
            calls.borrow()
        );
        let slivers = [Box::new(grid) as Box<dyn Sliver>];
        let scroll = ScrollController::new();
        let view = CustomScrollView::new(slivers).controller(scroll.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let viewport = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(viewport).unwrap();
        let tree = runtime.tree();
        assert_eq!(
            tree.element_bounds(tree.element_with_key(&1_u64.into()).unwrap()),
            Some(Rect::from_origin_size(
                Offset::new(350., 100.),
                Size::new(200., 100.)
            ))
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
            assert_eq!(scroll.metrics().max_scroll_extent, 600.);
        }
    }
}
