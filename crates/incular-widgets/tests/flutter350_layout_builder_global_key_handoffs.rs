//! Actual GlobalKey moves while box and sliver layout builders run.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Builder, Container, CustomScrollView, Directionality, GlobalKey, LayoutBuilder, Placeholder,
    Row, ScrollController, SizedBox, Sliver, SliverLayoutBuilder, SliverToBoxAdapter, StateSetter,
    StatefulBuilder, Widget,
    internal::{Key, WidgetTree},
};

type Setter = Rc<RefCell<Option<StateSetter>>>;

fn constraints() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn stateful(key: GlobalKey, setter: &Setter) -> Widget {
    let setter = setter.clone();
    Widget::from(StatefulBuilder::new(move |_, handle| {
        setter.replace(Some(handle));
        Container::new().height(100.).into()
    }))
    .with_key(key)
}

fn wrapper(child: Widget) -> Widget {
    Builder::new(move |_| child.clone()).into()
}

/// layout_builder_and_global_keys_test.dart:39.
#[test]
fn a_stateful_key_moves_up_inside_a_box_builder_while_its_setter_is_triggered() {
    let key = GlobalKey::new();
    let lookup = Key::Global(key);
    let setter = Setter::default();
    let before_setter = setter.clone();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(LayoutBuilder::new(move |_, _| wrapper(stateful(key, &before_setter))).into())
        .unwrap();
    tree.layout(constraints()).unwrap();
    let child = tree.element_with_key(&lookup).unwrap();
    let old_parent = tree.parent(child).unwrap();
    let render = tree.render_id(child);
    let handle = setter.borrow().as_ref().unwrap().clone();
    tree.update(
        root,
        LayoutBuilder::new({
            let setter = setter.clone();
            let handle = handle.clone();
            move |_, _| {
                assert!(handle.set_state(|| {}));
                stateful(key, &setter)
            }
        })
        .into(),
    )
    .unwrap();
    tree.layout(constraints()).unwrap();
    assert!(handle.is_mounted());
    assert_eq!(tree.element_with_key(&lookup), Some(child));
    assert_eq!(tree.render_id(child), render);
    assert_eq!(tree.parent(child), Some(root));
    assert!(!tree.element_exists(old_parent));
    tree.verify_invariants().unwrap();
}

/// layout_builder_and_global_keys_test.dart:62.
#[test]
fn a_keyed_directionality_reader_leaves_its_layout_builder_and_sees_rtl() {
    let key = GlobalKey::with_debug_label("widget key");
    let lookup = Key::Global(key);
    let readings = Rc::new(RefCell::new(Vec::new()));
    let child: Widget = Builder::new({
        let readings = readings.clone();
        move |context| {
            readings.borrow_mut().push(Directionality::of(context));
            Widget::from(SizedBox::new()).with_key(key)
        }
    })
    .into();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Directionality::new(
                TextDirection::Ltr,
                Row::new([LayoutBuilder::new({
                    let child = child.clone();
                    move |_, _| child.clone()
                })]),
            )
            .into(),
        )
        .unwrap();
    tree.layout(constraints()).unwrap();
    let node = tree.element_with_key(&lookup).unwrap();
    let old_parent = tree.parent(node).unwrap();
    let render = tree.render_id(node);
    assert_eq!(readings.borrow().last(), Some(&TextDirection::Ltr));

    let next = Directionality::new(
        TextDirection::Rtl,
        Row::new([
            Widget::from(LayoutBuilder::new(|_, _| Placeholder::new().into())),
            child,
        ]),
    );
    tree.update(root, next.into()).unwrap();
    tree.layout(constraints()).unwrap();
    assert_eq!(tree.global_key_count(), 1);
    assert_eq!(tree.element_with_key(&lookup), Some(node));
    assert_eq!(tree.render_id(node), render);
    assert_ne!(tree.parent(node), Some(old_parent));
    assert_eq!(readings.borrow().last(), Some(&TextDirection::Rtl));
    tree.verify_invariants().unwrap();
}

/// layout_builder_and_global_keys_test.dart:103.
#[test]
fn a_stateful_key_moves_up_inside_a_sliver_builder_without_remounting() {
    let key = GlobalKey::new();
    let lookup = Key::Global(key);
    let setter = Setter::default();
    let scroll = ScrollController::new();
    let scene = |old_handle: Option<StateSetter>| {
        let setter = setter.clone();
        let sliver: Box<dyn Sliver> = Box::new(SliverLayoutBuilder::sliver(move |_| {
            let mut child = stateful(key, &setter);
            if let Some(handle) = &old_handle {
                assert!(handle.set_state(|| {}));
            } else {
                child = wrapper(child);
            }
            Box::new(SliverToBoxAdapter::new(child))
        }));
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new([sliver]).controller(scroll.clone()),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    tree.layout(constraints()).unwrap();
    let lease = scroll.attachment_id().unwrap();
    let child = tree.element_with_key(&lookup).unwrap();
    let old_parent = tree.parent(child).unwrap();
    let render = tree.render_id(child);
    let handle = setter.borrow().as_ref().unwrap().clone();
    tree.update(root, scene(Some(handle.clone()))).unwrap();
    tree.layout(constraints()).unwrap();
    assert!(handle.is_mounted());
    assert_eq!(tree.element_with_key(&lookup), Some(child));
    assert_eq!(tree.render_id(child), render);
    assert_ne!(tree.parent(child), Some(old_parent));
    assert!(!tree.element_exists(old_parent));
    assert_eq!(scroll.attachment_id(), Some(lease));
    tree.verify_invariants().unwrap();
}
