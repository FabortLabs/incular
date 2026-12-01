//! Explicit views claim controller allocation identity, not a numeric ID.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Builder, Column, Directionality, MediaQuery, SizedBox, View, ViewController, ViewId,
    ViewMetrics, Widget,
    internal::{TreeError, WidgetTree},
};

fn scene(children: impl IntoIterator<Item = Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Column::new(children)).into()
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(400., 300.)))
        .unwrap();
}

#[test]
fn two_widgets_cannot_mount_the_same_view_controller_even_with_distinct_outer_keys() {
    let controller = ViewController::primary(ViewMetrics::default());
    let view = |key| {
        Widget::from(View::with_controller(
            controller.clone(),
            SizedBox::shrink(),
        ))
        .with_key(key)
    };
    let mut tree = WidgetTree::new();
    assert!(matches!(
        tree.mount(scene([view("left"), view("right")])),
        Err(TreeError::DuplicateGlobalKey { .. })
    ));
}

#[test]
fn rejected_duplicate_update_keeps_the_live_view_and_its_render() {
    let controller = ViewController::primary(ViewMetrics::default());
    let child_key = "view child".into();
    let view = |outer, inner| {
        Widget::from(View::with_controller(
            controller.clone(),
            Widget::from(SizedBox::new().width(40.).height(40.)).with_key(inner),
        ))
        .with_key(outer)
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene([view("left", "view child")])).unwrap();
    layout(&mut tree);
    let child = tree.element_with_key(&child_key).unwrap();
    let render = tree.render_id(child);

    assert!(matches!(
        tree.update(
            root,
            scene([view("left", "view child"), view("right", "other child")])
        ),
        Err(TreeError::DuplicateGlobalKey { .. })
    ));
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&child_key), Some(child));
    assert_eq!(tree.render_id(child), render);
    assert!(tree.element_with_key(&"other child".into()).is_none());

    tree.update(root, scene(Vec::<Widget>::new())).unwrap();
    layout(&mut tree);
    assert!(tree.element_with_key(&child_key).is_none());
    tree.update(root, scene([view("right", "view child")]))
        .unwrap();
    layout(&mut tree);
    assert_ne!(tree.element_with_key(&child_key), Some(child));
    assert!(tree.element_with_key(&child_key).is_some());
}

#[test]
fn separate_view_objects_with_the_same_numeric_id_have_isolated_providers() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let scoped = |factor| {
        let controller = ViewController::primary(ViewMetrics::new(400, 300, factor));
        let seen = seen.clone();
        View::with_controller(
            controller,
            Builder::new(move |context| {
                let view = View::of(context);
                let ratio = MediaQuery::device_pixel_ratio_of(context);
                seen.borrow_mut()
                    .push((view.id, view.metrics.scale_factor(), ratio));
                SizedBox::shrink().into()
            }),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    tree.mount(scene([scoped(1.), scoped(2.)])).unwrap();
    layout(&mut tree);
    assert_eq!(
        *seen.borrow(),
        [(ViewId::PRIMARY, 1., 1.), (ViewId::PRIMARY, 2., 2.)]
    );
}

#[test]
fn moving_an_explicit_view_reuses_the_render_subtree_and_updates_its_metrics() {
    let controller = ViewController::primary(ViewMetrics::new(400, 300, 1.));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let child: Widget = Widget::from(Builder::new({
        let seen = seen.clone();
        move |context| {
            seen.borrow_mut()
                .push(MediaQuery::device_pixel_ratio_of(context));
            SizedBox::new().width(20.).height(20.).into()
        }
    }))
    .with_key("retained content");
    let outer = |right: bool| {
        let view: Widget = View::with_controller(controller.clone(), child.clone()).into();
        let pane = |name, children: Vec<Widget>| Widget::from(Column::new(children)).with_key(name);
        if right {
            scene([pane("left", vec![]), pane("right", vec![view])])
        } else {
            scene([pane("left", vec![view]), pane("right", vec![])])
        }
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(outer(false)).unwrap();
    layout(&mut tree);
    let key = "retained content".into();
    let id = tree.element_with_key(&key).unwrap();
    let render = tree.render_id(id);

    tree.update(root, outer(true)).unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(id));
    assert_eq!(tree.render_id(id), render);
    assert_eq!(seen.borrow().last(), Some(&1.));

    assert!(controller.update_metrics(ViewMetrics::new(400, 300, 2.)));
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(id));
    assert_eq!(seen.borrow().last(), Some(&2.));
}
