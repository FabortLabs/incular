//! A live Flex must see Expanded through an ordinary, stateful builder.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_widgets::{
    Builder, Expanded, Row, StateSetter, StatefulBuilder, Widget,
    internal::{Key, WidgetTree},
};

fn tile(key: &'static str, width: f32) -> Widget {
    Widget::box_(Size::new(width, 10.), Color::WHITE).with_key(key)
}

#[test]
fn stateful_builder_flex_updates_redistribute_live_space_without_moving_the_child() {
    let flex = Rc::new(Cell::new(1));
    let saved: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let builds = Rc::new(Cell::new(0));
    let stateful = StatefulBuilder::new({
        let (flex, saved, builds) = (flex.clone(), saved.clone(), builds.clone());
        move |_, setter| {
            builds.set(builds.get() + 1);
            saved.replace(Some(setter));
            Expanded::new(tile("built", 5.)).flex(flex.get()).into()
        }
    });
    let row = Row::new([
        tile("fixed", 20.),
        Builder::new(move |_| stateful.clone().into()).into(),
        Expanded::new(tile("peer", 15.)).into(),
    ])
    .text_direction(TextDirection::Ltr);
    let mut tree = WidgetTree::new();
    let root = tree.mount(row.into()).unwrap();
    let render = tree.render_id(root).unwrap();
    let mut identities = None;
    for (index, (weight, built, peer, intrinsic)) in
        [(1, 40., 40., 50.), (3, 60., 20., 80.), (1, 40., 40., 50.)]
            .into_iter()
            .enumerate()
    {
        if weight != flex.get() {
            let setter = saved.borrow().clone().unwrap();
            assert!(setter.set_state(|| flex.set(weight)));
        }
        tree.layout(Constraints::tight(Size::new(100., 20.)))
            .unwrap();
        assert_eq!(builds.get(), index + 1, "one build per weight change");
        assert_eq!(tree.max_intrinsic_width(render, 20.), Some(intrinsic));
        assert_eq!(
            builds.get(),
            index + 1,
            "a dry query must not execute a builder"
        );
        let children = ["fixed", "built", "peer"].map(|key| {
            let element = tree.element_with_key(&Key::from(key)).unwrap();
            (element, tree.render_id(element).unwrap())
        });
        assert_eq!(*identities.get_or_insert(children), children);
        for ((element, _), (width, x)) in
            children
                .into_iter()
                .zip([(20., 0.), (built, 20.), (peer, 20. + built)])
        {
            let bounds = tree.element_bounds(element).unwrap();
            assert_eq!(bounds.size, Size::new(width, 10.));
            assert_eq!(bounds.origin, Offset::new(x, 5.));
        }
    }
}
