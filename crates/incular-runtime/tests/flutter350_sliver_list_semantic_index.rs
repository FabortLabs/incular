//! The SliverList builder's semantic offset changes indexes, not layout order.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, CustomScrollView, Directionality, SizedBox, Sliver, SliverList, Text, Widget,
};

#[test]
fn builder_semantic_index_offset_applies_to_all_three_mounted_tiles() {
    let list = SliverList::builder(3, |index| {
        Widget::from(
            SizedBox::new()
                .height(50.)
                .child(Text::new(format!("Tile {index}"))),
        )
        .with_key(index as u64)
    })
    .semantic_index_offset(5);
    let viewport = CustomScrollView::new([Box::new(list) as Box<dyn Sliver>]);
    let scene = Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::new().height(200.).child(viewport)),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let tree = runtime.tree();
    let mut indexes: Vec<_> = tree
        .semantics()
        .iter()
        .filter(|(_, node)| {
            node.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Tile "))
        })
        .map(|(_, node)| {
            (
                node.label.as_deref().unwrap_or_default(),
                node.state.item_index,
            )
        })
        .collect();
    indexes.sort_unstable();
    assert_eq!(
        indexes,
        [
            ("Tile 0", Some(5)),
            ("Tile 1", Some(6)),
            ("Tile 2", Some(7))
        ]
    );
    for (i, y) in (0..3_u64).zip([200., 250., 300.]) {
        let child = tree.element_with_key(&i.into()).unwrap();
        assert_eq!(tree.element_bounds(child).unwrap().origin.y, y);
    }
}
