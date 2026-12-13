use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Size, ValueNotifier};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Builder, GlobalKey, InheritedNotifier, Padding, SizedBox, Stack, Widget};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 40.)))
        .unwrap();
}

fn container(key: GlobalKey, child: impl Into<Widget>) -> Widget {
    Widget::from(Padding::new(EdgeInsets::ZERO, child)).with_key(key)
}

fn scene(child: Widget) -> Widget {
    Stack::new([child]).into()
}

#[test]
fn a_globally_keyed_descendant_follows_the_new_inherited_parent_without_remounting() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let key = GlobalKey::new();
    let child = container(
        key,
        Builder::new({
            let seen = seen.clone();
            move |context| {
                seen.borrow_mut().push(context.depend_on::<u32>().unwrap());
                SizedBox::shrink().into()
            }
        }),
    );
    let first = Widget::environment_scope(1_u32, child.clone()).with_key("first inherited parent");
    let second = Widget::environment_scope(2_u32, child).with_key("replacement inherited parent");
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(first)).unwrap();
    frame(&mut tree);
    let retained = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(*seen.borrow(), [1]);

    tree.update(root, scene(second)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.element_with_key(&key.into()), Some(retained));
    assert_eq!(*seen.borrow(), [1, 2]);
}

#[test]
fn a_tracked_lookup_that_was_missing_rebuilds_when_a_scope_is_inserted() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let key = GlobalKey::new();
    let child = container(
        key,
        Builder::new({
            let seen = seen.clone();
            move |context| {
                seen.borrow_mut().push(context.depend_on::<u32>());
                SizedBox::shrink().into()
            }
        }),
    );
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(child.clone())).unwrap();
    frame(&mut tree);
    let retained = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(*seen.borrow(), [None]);

    tree.update(root, scene(Widget::environment_scope(3_u32, child)))
        .unwrap();
    frame(&mut tree);
    assert_eq!(*seen.borrow(), [None, Some(3)]);
    assert_eq!(tree.element_with_key(&key.into()), Some(retained));
}

#[test]
fn inserting_an_inherited_scope_does_not_rebuild_a_child_without_dependencies() {
    let count = Rc::new(Cell::new(0));
    let key = GlobalKey::new();
    let child = container(
        key,
        Builder::new({
            let count = count.clone();
            move |_| {
                count.set(count.get() + 1);
                SizedBox::shrink().into()
            }
        }),
    );
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(child.clone())).unwrap();
    frame(&mut tree);
    assert_eq!(count.get(), 1);

    tree.update(root, scene(Widget::environment_scope(3_u32, child)))
        .unwrap();
    frame(&mut tree);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_reparented_child_with_a_dependency_rebuilds_even_if_the_provider_is_inner() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let child = container(
        GlobalKey::new(),
        Widget::environment_scope(
            42_u8,
            Builder::new({
                let seen = seen.clone();
                move |context| {
                    seen.borrow_mut().push(context.depend_on::<u8>().unwrap());
                    SizedBox::shrink().into()
                }
            })
            .into(),
        ),
    );
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(child.clone())).unwrap();
    frame(&mut tree);
    assert_eq!(*seen.borrow(), [42]);

    tree.update(root, scene(Widget::environment_scope(3_u32, child)))
        .unwrap();
    frame(&mut tree);
    assert_eq!(*seen.borrow(), [42, 42]);
}

#[test]
fn an_untracked_notifier_lookup_gets_the_provider_without_observing_its_changes() {
    let count = Rc::new(Cell::new(0));
    let notifier = Rc::new(ValueNotifier::new(1_u32));
    let child = Builder::new({
        let count = count.clone();
        let notifier = notifier.clone();
        move |context| {
            let seen = context.find::<Rc<ValueNotifier<u32>>>().unwrap();
            assert!(Rc::ptr_eq(&seen, &notifier));
            count.set(count.get() + 1);
            SizedBox::shrink().into()
        }
    });
    let scene: Widget = InheritedNotifier::new(notifier.clone(), child).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene.clone()).unwrap();
    frame(&mut tree);
    assert_eq!(count.get(), 1);

    assert!(notifier.set_value(2));
    tree.update(root, scene).unwrap();
    frame(&mut tree);
    assert_eq!(count.get(), 1);
}
