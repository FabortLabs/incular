//! The maximum of parallel slivers stays unknown until every lane resolves.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollController, SizedBox, Sliver, SliverCrossAxisGroup,
    SliverGrid, SliverGridDelegate, SliverToBoxAdapter, Widget,
};

#[test]
fn parallel_lazy_lane_resolves_before_the_following_sliver() {
    let scroll = ScrollController::new();
    let indices = Rc::new(RefCell::new(Vec::new()));
    let seen = indices.clone();
    let lazy = SliverGrid::builder_unbounded(
        SliverGridDelegate::fixed_cross_axis_count(1).main_axis_extent(40.),
        move |index| {
            seen.borrow_mut().push(index);
            (index < 8).then(|| Widget::from(SizedBox::new()).with_key(index as u64))
        },
    );
    let lanes = vec![
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(160.))) as Box<dyn Sliver>,
        Box::new(lazy),
    ];
    let slivers = vec![
        Box::new(SliverCrossAxisGroup::new(lanes)) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(
            Widget::from(SizedBox::new().height(30.)).with_key("footer"),
        )),
    ];
    let view = CustomScrollView::new(slivers)
        .controller(scroll.clone())
        .cache_extent(0.);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let viewport = Constraints::tight(Size::new(200., 100.));
    let bounds = |runtime: &Runtime, key| {
        let tree = runtime.tree();
        tree.element_with_key(&key)
            .and_then(|element| tree.element_bounds(element))
    };
    let rect = |x, y, w, h| Some(Rect::from_origin_size(Offset::new(x, y), Size::new(w, h)));

    runtime.run_frame(viewport).unwrap();
    assert_eq!(scroll.metrics().max_scroll_extent, f32::INFINITY);
    assert_eq!(*indices.borrow(), [0, 1, 2]);
    assert_eq!(bounds(&runtime, 7_u64.into()), None);
    assert!(bounds(&runtime, "footer".into()).is_none_or(|box_| box_.origin.y >= 100.));

    // Moving within the materialized rows still uses the retained path.
    let layouts = runtime.tree().diagnostics().layouts;
    assert!(scroll.jump_to(1.));
    runtime.run_frame(viewport).unwrap();
    assert_eq!(*indices.borrow(), [0, 1, 2]);
    assert_eq!(runtime.tree().diagnostics().layouts, layouts);

    assert!(scroll.jump_to(225.));
    runtime.run_frame(viewport).unwrap();
    assert_eq!(scroll.offset(), 225.);
    assert_eq!(
        scroll.metrics().max_scroll_extent,
        250.,
        "builders: {:?}, last row: {:?}, footer: {:?}",
        *indices.borrow(),
        bounds(&runtime, 7_u64.into()),
        bounds(&runtime, "footer".into()),
    );
    assert_eq!(bounds(&runtime, 7_u64.into()), rect(100., 55., 100., 40.));
    assert_eq!(bounds(&runtime, "footer".into()), rect(0., 95., 200., 30.));
    assert!(indices.borrow().contains(&8));

    assert!(scroll.jump_to(250.));
    runtime.run_frame(viewport).unwrap();
    assert_eq!(bounds(&runtime, "footer".into()), rect(0., 70., 200., 30.));
}
