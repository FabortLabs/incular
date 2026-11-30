use incular_config::{Constraints, TextDirection};
use incular_core::{Rect, Size};
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticNodeId};
use incular_widgets::{
    Center, Directionality, ListView, MergeSemantics, ScrollController, Scrollable, SizedBox,
    Sliver, SliverToBoxAdapter, Text, Viewport, Widget,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn item_key(index: usize) -> incular_widgets::internal::Key {
    incular_widgets::internal::Key::Value(70_000 + index as u64)
}

fn item(index: usize, extent: f32) -> Widget {
    Widget::from(MergeSemantics::new(
        SizedBox::new()
            .height(extent)
            .child(Text::new(format!("container {index}"))),
    ))
    .with_key(item_key(index))
}

fn expect_projected_bounds(
    runtime: &Runtime,
    index: usize,
    raw_y: f32,
    height: f32,
    pane: [f32; 2],
) {
    let row = runtime.tree().element_with_key(&item_key(index)).unwrap();
    let raw = runtime.tree().element_bounds(row).unwrap();
    assert_eq!(
        (raw.origin.y, raw.size.height),
        (raw_y, height),
        "retained row {index}"
    );
    let expected_top = raw_y.max(pane[0]);
    let expected_bottom = (raw_y + height).min(pane[1]);
    let (_, projected) = target(runtime, index);
    assert_eq!(projected.origin.y, expected_top, "published row {index}");
    assert_eq!(projected.size.height, expected_bottom - expected_top);
}

fn mount(content: impl Into<Widget>) -> Runtime {
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, content).into()).unwrap();
    runtime.run_frame(Constraints::tight(WINDOW)).unwrap();
    runtime
}

fn target(runtime: &Runtime, index: usize) -> (SemanticNodeId, Rect) {
    let expected = format!("container {index}");
    let tree = runtime.tree().semantics();
    let mut matches = tree
        .iter()
        .filter(|(_, node)| node.label.as_deref() == Some(expected.as_str()));
    let (id, node) = matches
        .next()
        .expect("showOnScreen requires a laid-out semantic child");
    assert!(matches.next().is_none());
    assert!(node.children.is_empty());
    (id, node.bounds)
}

fn show(runtime: &mut Runtime, id: SemanticNodeId) {
    runtime.dispatch_semantic_action(id, SemanticAction::ShowOnScreen);
    runtime.run_frame(Constraints::tight(WINDOW)).unwrap();
}

#[test]
fn show_on_screen_reveals_the_first_item_in_an_eighty_item_list() {
    let scroll = ScrollController::new().with_initial_scroll_offset(20.);
    let list = ListView::new((0..80).map(|i| item(i, 40.))).controller(scroll.clone());
    let mut runtime = mount(list);
    let (id, _) = target(&runtime, 0);
    assert_eq!(scroll.offset(), 20.);
    expect_projected_bounds(&runtime, 0, -20., 40., [0., 600.]);
    show(&mut runtime, id);
    assert_eq!(scroll.offset(), 0.);
    let (updated, rect) = target(&runtime, 0);
    assert_eq!(updated, id);
    assert_eq!(rect.origin.y, 0.);
    assert_eq!(rect.size.height, 40.);
}

fn positive_reveal(index: usize, destination: f32, y: f32) {
    let scroll = ScrollController::new().with_initial_scroll_offset(50.);
    let list = ListView::new((0..10).map(|i| item(i, 100.))).controller(scroll.clone());
    let mut runtime = mount(Center::new(SizedBox::new().height(200.).child(list)));
    assert_eq!(scroll.offset(), 50.);
    let (id, _) = target(&runtime, index);
    expect_projected_bounds(
        &runtime,
        index,
        150. + 100. * index as f32,
        100.,
        [200., 400.],
    );
    show(&mut runtime, id);
    assert_eq!(scroll.offset(), destination);
    let (updated, _) = target(&runtime, index);
    assert_eq!(updated, id);
    expect_projected_bounds(&runtime, index, y, 100., [200., 400.]);
}

#[test]
fn positive_item_above_the_leading_edge_moves_to_the_leading_edge() {
    positive_reveal(0, 0., 200.);
}

#[test]
fn positive_item_below_the_trailing_edge_moves_to_the_trailing_edge() {
    positive_reveal(2, 100., 300.);
}

#[test]
fn visible_positive_item_does_not_move() {
    positive_reveal(1, 50., 250.);
}

fn negative_reveal(index: usize, destination: f32, y: f32) {
    let scroll = ScrollController::new().with_initial_scroll_offset(-250.);
    let list = Scrollable::new(|offset| {
        Viewport::new(
            (0..10).map(|i| Box::new(SliverToBoxAdapter::new(item(i, 100.))) as Box<dyn Sliver>),
        )
        .controller(offset.clone())
        .center(5)
        .scroll_cache_extent(incular_widgets::ScrollCacheExtent::pixels(0.))
    })
    .controller(scroll.clone());
    let mut runtime = mount(Center::new(SizedBox::new().height(200.).child(list)));
    assert_eq!(scroll.offset(), -250.);
    let (id, _) = target(&runtime, index);
    expect_projected_bounds(
        &runtime,
        index,
        150. + 100. * (index as f32 - 2.),
        100.,
        [200., 400.],
    );
    show(&mut runtime, id);
    assert_eq!(scroll.offset(), destination);
    let (updated, _) = target(&runtime, index);
    assert_eq!(updated, id);
    expect_projected_bounds(&runtime, index, y, 100., [200., 400.]);
}

#[test]
fn negative_item_above_the_leading_edge_moves_to_the_leading_edge() {
    negative_reveal(2, -300., 200.);
}

#[test]
fn negative_item_below_the_trailing_edge_moves_to_the_trailing_edge() {
    negative_reveal(4, -200., 300.);
}

#[test]
fn visible_negative_item_does_not_move() {
    negative_reveal(3, -250., 250.);
}

#[test]
fn show_on_screen_clears_a_56_pixel_pinned_header_above_a_sliver_list() {
    use incular_widgets::{SliverList, SliverPersistentHeader};
    let scroll = ScrollController::new().with_initial_scroll_offset(50.);
    let viewport = Scrollable::new(|offset| {
        let slivers: [Box<dyn Sliver>; 2] = [
            Box::new(SliverPersistentHeader::new(56., SizedBox::expand()).pinned(true)),
            Box::new(SliverList::builder(80, |i| item(i, 100.))),
        ];
        Viewport::new(slivers).controller(offset.clone())
    })
    .controller(scroll.clone());
    let mut runtime = mount(viewport);
    assert_eq!(scroll.offset(), 50.);
    let (id, _) = target(&runtime, 0);
    show(&mut runtime, id);
    let (updated, bounds) = target(&runtime, 0);
    assert_eq!(updated, id);
    assert_eq!(bounds.origin.y, 56.);
}

#[test]
fn show_on_screen_stops_at_the_collapsed_header_for_individual_slivers() {
    use incular_widgets::{SliverHeaderScrollBehavior, SliverPersistentHeader};
    let scroll = ScrollController::new().with_initial_scroll_offset(250.);
    let viewport = Scrollable::new(|offset| {
        let header = SliverPersistentHeader::with_delegate(56., 256., |_, _| SizedBox::expand())
            .scroll_behavior(SliverHeaderScrollBehavior::Pinned);
        let slivers = std::iter::once(Box::new(header) as Box<dyn Sliver>).chain(
            (0..30).map(|i| Box::new(SliverToBoxAdapter::new(item(i, 72.))) as Box<dyn Sliver>),
        );
        Viewport::new(slivers).controller(offset.clone())
    })
    .controller(scroll.clone());
    let mut runtime = mount(viewport);
    assert_eq!(scroll.offset(), 250.);
    let (id, _) = target(&runtime, 0);
    show(&mut runtime, id);
    let (updated, bounds) = target(&runtime, 0);
    assert_eq!(updated, id);
    assert_eq!(bounds.origin.y, 56.);
}
