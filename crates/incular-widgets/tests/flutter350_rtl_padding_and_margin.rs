use incular_config::{Constraints, EdgeInsets, EdgeInsetsDirectional};
use incular_core::{Offset, Size};
use incular_widgets::{
    Container, Directionality, GlobalKey, Padding, Placeholder, SizedBox, TextDirection, Widget,
    internal::{ElementId, Key, WidgetTree},
};

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(bounds()).unwrap();
    tree.verify_invariants().unwrap();
}

fn placeholder() -> Widget {
    Widget::from(Placeholder::new()).with_key("leaf")
}

fn corners(tree: &WidgetTree) -> (Offset, Offset, ElementId) {
    let leaf = tree.element_with_key(&Key::from("leaf")).unwrap();
    let width = tree.element_geometry(leaf).unwrap().1.width;
    (
        tree.element_local_to_global(leaf, Offset::ZERO, None)
            .unwrap(),
        tree.element_local_to_global(leaf, Offset::new(width, 0.), None)
            .unwrap(),
        leaf,
    )
}

/// rtl_test.dart:9
#[test]
fn padding_tracks_live_direction_and_can_move_across_scope_boundaries() {
    let padding: Widget =
        Padding::new(EdgeInsetsDirectional::only(10., 0., 0., 0.), placeholder()).into();
    let directional = |direction| Widget::from(Directionality::new(direction, padding.clone()));
    let mut tree = WidgetTree::new();
    let root = tree.mount(directional(TextDirection::Ltr)).unwrap();
    layout(&mut tree);
    let (left, right, leaf) = corners(&tree);
    assert_eq!((left, right), (Offset::new(10., 0.), Offset::new(800., 0.)));

    tree.update(root, directional(TextDirection::Rtl)).unwrap();
    layout(&mut tree);
    assert_eq!(corners(&tree), (Offset::ZERO, Offset::new(790., 0.), leaf));

    let key = GlobalKey::new();
    let plain = || Widget::from(Padding::empty(EdgeInsets::only(1., 0., 0., 0.))).with_key(key);
    let relative = || {
        Directionality::new(
            TextDirection::Rtl,
            Widget::from(Padding::empty(EdgeInsetsDirectional::only(1., 0., 0., 0.))).with_key(key),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(SizedBox::expand().child(plain()).into())
        .unwrap();
    layout(&mut tree);
    let key: Key = key.into();
    let retained = tree.element_with_key(&key).unwrap();
    let render = tree.render_id(retained).unwrap();
    tree.update(root, SizedBox::expand().child(relative()).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(retained));
    assert_eq!(tree.render_id(retained), Some(render));
    tree.update(root, SizedBox::expand().child(plain()).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(retained));
    assert_eq!(tree.render_id(retained), Some(render));
}

/// rtl_test.dart:42
#[test]
fn logical_padding_and_margin_flip_as_independent_layers() {
    container_corners(false, [10., 780.], [20., 790.]);
}

/// rtl_test.dart:56
#[test]
fn physical_padding_does_not_flip_with_the_container_margin() {
    container_corners(true, [10., 780.], [26., 796.]);
}

fn container_corners(physical: bool, ltr: [f32; 2], rtl: [f32; 2]) {
    let container = Container::new()
        .margin(EdgeInsetsDirectional::only(4., 0., 20., 0.))
        .child(placeholder());
    let content: Widget = if physical {
        container.padding(EdgeInsets::only(6., 0., 0., 0.)).into()
    } else {
        container
            .padding(EdgeInsetsDirectional::only(6., 0., 0., 0.))
            .into()
    };
    let scene = |direction| Widget::from(Directionality::new(direction, content.clone()));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(TextDirection::Ltr)).unwrap();
    layout(&mut tree);
    let (left, right, leaf) = corners(&tree);
    assert_eq!([left.x, right.x], ltr);
    tree.update(root, scene(TextDirection::Rtl)).unwrap();
    layout(&mut tree);
    assert_eq!(
        corners(&tree),
        (Offset::new(rtl[0], 0.), Offset::new(rtl[1], 0.), leaf)
    );
}

/// rtl_test.dart:70
#[test]
fn directional_zero_requires_a_direction_even_without_a_child() {
    let mut tree = WidgetTree::new();
    let result = tree
        .mount(Padding::empty(EdgeInsetsDirectional::ZERO).into())
        .and_then(|_| tree.layout(bounds()).map(|_| ()));
    let error = result.unwrap_err().to_string();
    assert!(
        error.contains("Padding") && error.contains("Directionality"),
        "{error}"
    );
    let mut tree = WidgetTree::new();
    tree.mount(Padding::empty(EdgeInsets::ZERO).into()).unwrap();
    layout(&mut tree);
}
