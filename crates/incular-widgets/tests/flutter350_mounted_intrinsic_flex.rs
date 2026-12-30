//! A mounted intrinsic wrapper must measure Flex before requesting real layout.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_widgets::{
    Builder, Center, Column, Directionality, Expanded, IntrinsicHeight, IntrinsicWidth, Row,
    StateSetter, StatefulBuilder, Widget, Wrap,
    internal::{Key, TreeError, WidgetTree},
};

fn tile(key: &'static str, width: f32, height: f32) -> Widget {
    Widget::box_(Size::new(width, height), Color::WHITE).with_key(key)
}

fn row(middle: Widget) -> Widget {
    Widget::from(
        Row::new([
            tile("fixed", 20., 10.),
            middle,
            Expanded::new(tile("peer", 15., 10.)).into(),
        ])
        .text_direction(TextDirection::Ltr),
    )
    .with_key("row")
}

fn check(tree: &WidgetTree, key: &str, size: Size, origin: Offset) {
    let id = tree.element_with_key(&Key::from(key)).unwrap();
    let bounds = tree.element_bounds(id).unwrap();
    assert_eq!((bounds.size, bounds.origin), (size, origin));
}

fn wrapper(middle: Widget) -> Widget {
    Center::new(IntrinsicWidth::new(row(middle))).into()
}

#[test]
fn intrinsic_width_makes_a_row_of_two_direct_expanded_children_finite() {
    let mut tree = WidgetTree::new();
    let middle = Expanded::new(tile("built", 5., 10.)).into();
    tree.mount(wrapper(middle)).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 20.)))
        .unwrap();
    check(&tree, "row", Size::new(50., 10.), Offset::new(25., 5.));
    check(&tree, "built", Size::new(15., 10.), Offset::new(45., 5.));
    check(&tree, "peer", Size::new(15., 10.), Offset::new(60., 5.));
}

#[test]
fn intrinsic_width_resolves_a_stateful_builder_before_flex_and_retains_the_child() {
    let weight = Rc::new(Cell::new(1));
    let builds = Rc::new(Cell::new(0));
    let setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let built = StatefulBuilder::new({
        let (weight, builds, setter) = (weight.clone(), builds.clone(), setter.clone());
        move |_, update| {
            builds.set(builds.get() + 1);
            setter.replace(Some(update));
            Expanded::new(tile("built", 5., 10.))
                .flex(weight.get())
                .into()
        }
    });
    let mut tree = WidgetTree::new();
    let live_row = row(built.into());
    let transparent = Builder::new(move |_| live_row.clone());
    tree.mount(Center::new(IntrinsicWidth::new(transparent)).into())
        .unwrap();
    let mut original = None;
    for (index, (flex, width, share)) in [(1, 50., 15.), (3, 80., 45.), (1, 50., 15.)]
        .into_iter()
        .enumerate()
    {
        if weight.get() != flex {
            let update = setter.borrow().clone().unwrap();
            assert!(update.set_state(|| weight.set(flex)));
        }
        tree.layout(Constraints::tight(Size::new(100., 20.)))
            .unwrap();
        assert_eq!(builds.get(), index + 1);
        let left = (100. - width) / 2.;
        check(&tree, "row", Size::new(width, 10.), Offset::new(left, 5.));
        check(
            &tree,
            "built",
            Size::new(share, 10.),
            Offset::new(left + 20., 5.),
        );
        check(
            &tree,
            "peer",
            Size::new(15., 10.),
            Offset::new(left + 20. + share, 5.),
        );
        let id = tree.element_with_key(&Key::from("built")).unwrap();
        let identity = (id, tree.render_id(id).unwrap());
        assert_eq!(*original.get_or_insert(identity), identity);
    }
}

#[test]
fn intrinsic_height_makes_a_column_of_expanded_children_finite() {
    let column = Widget::from(Column::new([
        tile("fixed", 10., 20.),
        Expanded::new(tile("built", 10., 5.)).into(),
        Expanded::new(tile("peer", 10., 15.)).into(),
    ]))
    .with_key("column");
    let mut tree = WidgetTree::new();
    tree.mount(Center::new(IntrinsicHeight::new(column)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(20., 100.)))
        .unwrap();
    check(&tree, "column", Size::new(10., 50.), Offset::new(5., 25.));
    check(&tree, "built", Size::new(10., 15.), Offset::new(5., 45.));
    check(&tree, "peer", Size::new(10., 15.), Offset::new(5., 60.));
}

/// The children wrap in the share the row gives them, not in its whole width,
/// although the unbuilt builder can answer no dry query.
#[test]
fn intrinsic_height_of_a_row_measures_its_expanded_children_at_their_share() {
    let wrapping = Column::new([
        Wrap::new((0..4).map(|_| Widget::box_(Size::new(10., 10.), Color::WHITE))).into(),
        Widget::from(Builder::new(|_| tile("built", 5., 5.))),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(IntrinsicHeight::new(row(Expanded::new(wrapping).into()))),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(70., 100.)))
        .unwrap();
    // 25 px for each expanded child: two runs of two boxes, and the builder.
    check(&tree, "row", Size::new(70., 25.), Offset::new(0., 37.5));
}

#[test]
#[cfg(debug_assertions)]
fn a_genuinely_unbounded_row_still_rejects_expanded() {
    let mut tree = WidgetTree::new();
    tree.mount(row(Expanded::new(tile("built", 5., 10.)).into()))
        .unwrap();
    let failure = tree
        .layout(Constraints::at_most(f32::INFINITY, 20.))
        .unwrap_err();
    assert!(matches!(
        failure.cause(),
        TreeError::UnboundedFlex {
            dimension: "width",
            child_index: 1,
            ..
        }
    ));
}
