//! Retained sliver-list placements from rendering/slivers_block_test.dart.

use incular_config::Constraints;
use incular_core::{Offset, Size};
use incular_widgets::{
    ScrollCacheExtent, ScrollController, SizedBox, Sliver, SliverList, Viewport, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn view(controller: &ScrollController, reverse: bool) -> Widget {
    let list: Box<dyn Sliver> = Box::new(SliverList::builder(5, |i| {
        Widget::from(SizedBox::from_size(Size::new(100., 400.))).with_key(i as u64 + 1)
    }));
    Viewport::new([list])
        .controller(controller.clone())
        .scroll_cache_extent(ScrollCacheExtent::pixels(0.))
        .reverse(reverse)
        .into()
}

fn row_origins(tree: &WidgetTree) -> [Option<Offset>; 5] {
    std::array::from_fn(|index| {
        tree.element_with_key(&Key::from(index as u64 + 1))
            .map(|id| tree.element_bounds(id).unwrap().origin)
    })
}

fn sliver_list_placements(reverse: bool, samples: [[Option<f32>; 5]; 5]) {
    let mut tree = WidgetTree::new();
    let position = ScrollController::new();
    let root = tree.mount(view(&position, reverse)).unwrap();
    let constraints = Constraints::tight(VIEW);
    assert_eq!(row_origins(&tree), [None; 5], "rows are lazy before layout");
    tree.layout(constraints).unwrap();
    assert_eq!(tree.element_bounds(root).unwrap().size, VIEW);
    let points = |index: usize| samples[index].map(|value| value.map(|y| Offset::new(0., y)));
    assert_eq!(row_origins(&tree), points(0));

    // Rebuild only the viewport configuration with a fresh instance of the
    // same list. A real layout pass must give the same retained positions.
    let layouts = tree.diagnostics().lazy_layouts;
    tree.update(root, view(&position, reverse)).unwrap();
    tree.layout(constraints).unwrap();
    assert!(tree.diagnostics().lazy_layouts > layouts);
    assert_eq!(row_origins(&tree), points(0));

    for (step, pixels) in [200., 600., 900., 200.].into_iter().enumerate() {
        position.jump_to(pixels);
        tree.layout(constraints).unwrap();
        assert_eq!(position.offset(), pixels);
        assert_eq!(row_origins(&tree), points(step + 1), "offset {pixels}");
    }
}

#[test]
fn down_list_positions_and_evicts_the_exact_rows_with_no_cache() {
    sliver_list_placements(
        false,
        [
            [Some(0.), Some(400.), None, None, None],
            [Some(-200.), Some(200.), None, None, None],
            [None, Some(-200.), Some(200.), None, None],
            [None, None, Some(-100.), Some(300.), None],
            [Some(-200.), Some(200.), None, None, None],
        ],
    );
}

#[test]
fn up_list_positions_and_evicts_the_exact_rows_with_no_cache() {
    sliver_list_placements(
        true,
        [
            [Some(200.), Some(-200.), None, None, None],
            [Some(400.), Some(0.), None, None, None],
            [None, Some(400.), Some(0.), None, None],
            [None, None, Some(300.), Some(-100.), None],
            [Some(400.), Some(0.), None, None, None],
        ],
    );
}

#[test]
fn sliver_box_parent_data_formats_unattached_and_laid_out_values() {
    use incular_config::Axis;
    use incular_scroll::SliverConstraints;
    use incular_widgets::{SliverFixedExtentList, SliverMultiBoxAdaptorParentData};

    let mut candidate = SliverMultiBoxAdaptorParentData::default();
    assert!(!candidate.keep_alive);
    assert_eq!(candidate.index, None);
    assert_eq!(candidate.to_string(), "index=null; layoutOffset=None");
    candidate.keep_alive = true;
    assert_eq!(
        candidate.to_string(),
        "index=null; keepAlive; layoutOffset=None"
    );
    candidate.keep_alive = false;
    for index in [0, 1, -1] {
        candidate.index = Some(index);
        assert_eq!(
            candidate.to_string(),
            format!("index={index}; layoutOffset=None")
        );
    }
    candidate.layout_offset = Some(100.);
    assert_eq!(candidate.to_string(), "index=-1; layoutOffset=100.0");

    let sliver = SliverFixedExtentList::new(3, 100., |_| SizedBox::shrink());
    let mut render = sliver.create_render_sliver(&ScrollController::new(), Axis::Vertical, false);
    let layout = render.perform_layout(SliverConstraints::new(
        Axis::Vertical,
        false,
        100.,
        0.,
        0.,
        100.,
        800.,
        100.,
        100.,
        0.,
    ));
    assert_eq!(layout.children.len(), 1);
    assert_eq!(
        layout.children[0].parent_data().to_string(),
        "index=1; layoutOffset=100.0"
    );
}

#[test]
fn a_counted_sample_ending_at_the_last_row_uses_the_exact_trailing_edge() {
    let children = [4., 9., 12., 0.5, 0.5]
        .into_iter()
        .enumerate()
        .map(|(index, height)| Widget::from(SizedBox::new().height(height)).with_key(index as u64));
    let list = SliverList::list(children);
    // Exact upstream inputs: five rows, sampled slots 3 and 4.
    assert_eq!(list.estimate_max_scroll_offset(3, 4, 25., 26.), Some(26.));
    assert_eq!(list.estimate_max_scroll_offset(1, 2, 4., 24.), Some(44.));

    let position = ScrollController::new();
    let view = Viewport::new([Box::new(list) as Box<dyn Sliver>])
        .controller(position.clone())
        .scroll_cache_extent(ScrollCacheExtent::pixels(100.));
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    let bounds = Constraints::tight(Size::new(20., 1.));
    tree.layout(bounds).unwrap();
    assert_eq!(position.metrics().max_scroll_extent, 25.);
    assert!(position.jump_to(25.));
    tree.layout(bounds).unwrap();
    let last = tree.element_with_key(&Key::from(4_u64)).unwrap();
    let bounds = tree.element_bounds(last).unwrap();
    assert_eq!(position.offset(), 25.);
    assert_eq!(bounds.origin.y, 0.5);
    assert_eq!(bounds.size.height, 0.5);
}

#[test]
fn an_open_sample_stays_unknown_but_invalid_counted_samples_are_rejected() {
    let open = SliverList::builder_unbounded(|_| SizedBox::shrink());
    assert_eq!(
        open.estimate_max_scroll_offset(3, 4, 25., 26.),
        Some(f64::INFINITY)
    );
    let closed = SliverList::builder(5, |_| SizedBox::shrink());
    assert_eq!(closed.estimate_max_scroll_offset(4, 3, 25., 26.), None);
    assert_eq!(closed.estimate_max_scroll_offset(3, 5, 25., 26.), None);
    assert_eq!(closed.estimate_max_scroll_offset(3, 4, 26., 25.), None);
    assert_eq!(closed.estimate_max_scroll_offset(3, 4, f64::NAN, 26.), None);
}
