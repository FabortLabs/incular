//! A `NavigationDrawer` with more destinations than fit.

use incular_config::Constraints;
use incular_core::{Offset, Size};
use incular_material::*;
use incular_widgets::{
    Column, Directionality, SizedBox, TextDirection, Widget,
    internal::{ElementId, WidgetTree},
};

fn drawer() -> NavigationDrawer {
    let destinations = (0..12).map(|index| {
        NavigationDrawerDestination::new(SizedBox::square(24.), format!("Place {index}"))
    });
    NavigationDrawer::new(destinations)
        .header(SizedBox::new().height(100.))
        .children([Widget::from(SizedBox::new().height(40.)).with_key("first")])
}

fn mount(content: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    let root = Theme::new(
        ThemeData::light(),
        Directionality::new(TextDirection::Ltr, content.into()),
    );
    tree.mount(root.into()).expect("mounts");
    tree.layout(Constraints::tight(Size::new(304., 480.)))
        .expect("lays out");
    tree
}

fn first(tree: &WidgetTree) -> ElementId {
    tree.element_with_key(&"first".into()).expect("is built")
}

#[test]
fn destinations_scroll_below_the_header() {
    let mut tree = mount(drawer());
    let first = first(&tree);
    assert_eq!(tree.element_bounds(first).unwrap().origin.y, 100.);
    let down = Offset::new(0., 60.);
    assert!(!tree.scroll_at(Offset::new(150., 50.), down), "the header");
    assert!(tree.scroll_at(Offset::new(150., 300.), down));
}

#[test]
fn a_drawer_inside_a_scrolling_page_is_as_tall_as_its_destinations() {
    let page = incular_widgets::ListView::new([Column::new([drawer()])]);
    let tree = mount(page);
    assert_eq!(tree.element_bounds(first(&tree)).unwrap().origin.y, 100.);
}
