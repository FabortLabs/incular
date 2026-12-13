use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Size};
use incular_widgets::{
    LayoutBuilder, Row, TextDirection, Widget,
    internal::{TreeError, WidgetTree},
};

#[test]
fn moving_keyed_children_updates_real_offsets_but_keeps_clean_child_layouts() {
    let visits = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let child = |index: usize, key: &'static str| {
        let visits = visits[index].clone();
        Widget::from(LayoutBuilder::new(move |_, _| {
            visits.set(visits.get() + 1);
            Widget::box_(Size::new(20., 20.), Color::WHITE)
        }))
        .with_key(key)
    };
    let left = child(0, "left");
    let right = child(1, "right");
    let row = |widgets| Row::new(widgets).text_direction(TextDirection::Ltr).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(row([left.clone(), right.clone()])).unwrap();
    let bounds = Constraints::tight(Size::new(100., 40.));
    assert_eq!([visits[0].get(), visits[1].get()], [0, 0]);
    tree.layout(bounds).unwrap();
    assert_eq!([visits[0].get(), visits[1].get()], [1, 1]);
    let old_left = tree.element_with_key(&"left".into()).unwrap();
    let old_right = tree.element_with_key(&"right".into()).unwrap();
    let initial = [
        tree.element_bounds(old_left).unwrap().origin,
        tree.element_bounds(old_right).unwrap().origin,
    ];
    assert_eq!(initial[1].x - initial[0].x, 20.);
    tree.layout(bounds).unwrap();
    assert_eq!([visits[0].get(), visits[1].get()], [1, 1]);

    tree.update(root, row([right.clone(), left])).unwrap();
    assert_eq!([visits[0].get(), visits[1].get()], [1, 1]);
    tree.layout(bounds).unwrap();
    assert_eq!(tree.children(root).unwrap(), [old_right, old_left]);
    assert_eq!(tree.element_bounds(old_left).unwrap().origin, initial[1]);
    assert_eq!(tree.element_bounds(old_right).unwrap().origin, initial[0]);
    tree.layout(bounds).unwrap();
    assert_eq!([visits[0].get(), visits[1].get()], [1, 1]);
}

#[test]
fn a_retired_element_cannot_dirty_or_move_its_live_replacement() {
    let left = Widget::box_(Size::new(20., 20.), Color::WHITE).with_key("retire");
    let replacement = Widget::box_(Size::new(40., 20.), Color::BLACK).with_key("replacement");
    let make = |child| Row::new([child]).text_direction(TextDirection::Ltr).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(left)).unwrap();
    let limits = Constraints::tight(Size::new(100., 40.));
    tree.layout(limits).unwrap();
    let retired = tree.element_with_key(&"retire".into()).unwrap();
    tree.update(root, make(replacement)).unwrap();
    tree.layout(limits).unwrap();
    let _ = tree.paint();
    let new = tree.element_with_key(&"replacement".into()).unwrap();
    let render = tree.render_id(new).unwrap();
    assert_eq!(tree.render_needs_paint(render), Some(false));
    let before = tree.element_bounds(new).unwrap();
    assert_eq!(before.origin.x, Offset::ZERO.x);
    assert!(
        matches!(tree.mark_paint(retired), Err(TreeError::MissingElement(id)) if id == retired)
    );
    assert_eq!(tree.render_needs_paint(render), Some(false));
    assert_eq!(tree.element_bounds(new), Some(before));
}

#[test]
#[cfg(feature = "devtools")]
fn keyed_reordering_skips_actual_child_layout_until_cross_constraints_change() {
    use incular_config::CrossAxisAlignment;
    use incular_devtools_protocol::DevWindowId;

    let first = Widget::box_(Size::new(20., 20.), Color::WHITE).with_key("first");
    let second = Widget::box_(Size::new(20., 20.), Color::BLACK).with_key("second");
    let row = |children| {
        Row::new(children)
            .text_direction(TextDirection::Ltr)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(row([first.clone(), second.clone()])).unwrap();
    let bounds = |height| Constraints::tight(Size::new(100., height));
    tree.layout(bounds(40.)).unwrap();

    let children = [
        tree.element_with_key(&"first".into()).unwrap(),
        tree.element_with_key(&"second".into()).unwrap(),
    ];
    let renders = children.map(|id| tree.render_id(id).unwrap());
    let work = |tree: &WidgetTree, id| {
        let target = tree.devtools_id_for_element(id).unwrap();
        tree.devtools_node_details(id, target, DevWindowId::new(1, 1))
            .unwrap()
            .state
            .layouts
    };
    let child_work = |tree: &WidgetTree| children.map(|child| work(tree, child));
    let initial = child_work(&tree);
    let parent_before = work(&tree, root);
    assert_eq!(initial, [1, 1]);
    tree.layout(bounds(40.)).unwrap();
    assert_eq!(child_work(&tree), initial);
    assert_eq!(work(&tree, root), parent_before);

    tree.update(root, row([second, first])).unwrap();
    tree.layout(bounds(40.)).unwrap();
    assert_eq!(tree.children(root).unwrap(), [children[1], children[0]]);
    assert_eq!(children.map(|id| tree.render_id(id).unwrap()), renders);
    assert_eq!(child_work(&tree), initial);
    assert_eq!(work(&tree, root), parent_before + 1);
    assert_eq!(tree.element_bounds(children[0]).unwrap().origin.x, 20.);
    assert_eq!(tree.element_bounds(children[1]).unwrap().origin.x, 0.);
    tree.layout(bounds(40.)).unwrap();
    assert_eq!(child_work(&tree), initial);

    tree.layout(bounds(60.)).unwrap();
    assert_eq!(child_work(&tree), [2, 2]);
    assert_eq!(children.map(|id| tree.render_id(id).unwrap()), renders);
    for child in children {
        assert_eq!(
            tree.element_bounds(child).unwrap().size,
            Size::new(20., 60.)
        );
    }
}
