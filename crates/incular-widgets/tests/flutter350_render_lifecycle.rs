//! Framework-facing render queries follow the real retained element lifetime.

use std::collections::HashMap;

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Container, ElementRenderLookupError as Error, GlobalKey, Placeholder, SizedBox, Stack, Widget,
    internal::{Key, WidgetTree},
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 40.)))
        .unwrap();
}

#[test]
fn global_key_count_tracks_the_owned_parent_and_child_until_final_unmount() {
    let outer = GlobalKey::new();
    let inner = GlobalKey::new();
    let sample = |child: Option<Widget>| {
        let shell = Container::new().width(20.).height(20.);
        let shell = child.map_or(shell.clone(), |child| shell.child(child));
        Widget::from(Stack::new([Widget::from(shell).with_key(outer)]))
    };
    let mut tree = WidgetTree::new();
    let start = tree.global_key_count();
    let root = tree.mount(sample(None)).unwrap();
    layout(&mut tree);
    assert_eq!(tree.global_key_count(), start + 1);

    tree.update(root, sample(Some(SizedBox::shrink().into())))
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.global_key_count(), start + 1);

    let second = Widget::from(SizedBox::shrink()).with_key(inner);
    tree.update(root, sample(Some(second))).unwrap();
    layout(&mut tree);
    assert_eq!(tree.global_key_count(), start + 2);

    tree.update(root, Stack::new([SizedBox::shrink()]).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.global_key_count(), start);
}

#[test]
fn a_disposed_render_object_cannot_be_reached_through_its_old_element_or_render_id() {
    let key = Key::from("rendered");
    let widget = Widget::from(Placeholder::new()).with_key(key.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(Stack::new([widget]).into()).unwrap();
    layout(&mut tree);
    let element = tree.element_with_key(&key).unwrap();
    let render = tree.find_render_object(element).unwrap();
    assert!(tree.render_size(render).is_some());

    tree.update(root, Stack::new([SizedBox::shrink()]).into())
        .unwrap();
    layout(&mut tree);
    assert!(!tree.element_exists(element));
    assert_eq!(tree.render_size(render), None);
    assert_eq!(
        tree.find_render_object(element),
        Err(Error::Unmounted { element })
    );
    let message = tree.find_render_object(element).unwrap_err().to_string();
    assert!(message.contains("inactive element"));
    assert!(message.contains("mounted state"));
}

#[test]
fn a_parked_key_is_inactive_and_its_old_identity_never_resolves_to_a_new_owner() {
    let key = GlobalKey::new();
    let make = || Stack::new([Widget::from(Placeholder::new()).with_key(key)]).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(make()).unwrap();
    layout(&mut tree);
    let old = tree.element_with_key(&Key::Global(key)).unwrap();
    let mut seen = HashMap::new();
    seen.insert(old, "old owner");

    tree.update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    assert!(tree.element_exists(old));
    assert_eq!(
        tree.find_render_object(old),
        Err(Error::AwaitingReattachment { element: old })
    );
    assert_eq!(
        tree.find_effective_render_object(old),
        Err(Error::AwaitingReattachment { element: old })
    );
    layout(&mut tree);
    assert_eq!(
        tree.find_render_object(old),
        Err(Error::Unmounted { element: old })
    );

    tree.update(root, make()).unwrap();
    layout(&mut tree);
    let new_owner = tree.element_with_key(&Key::Global(key)).unwrap();
    assert_ne!(old, new_owner);
    assert!(tree.find_render_object(new_owner).is_ok());
    seen.insert(new_owner, "new owner");
    assert_eq!((seen[&old], seen[&new_owner]), ("old owner", "new owner"));
}

/// widgets/framework_test.dart:1920, using a real mounted stateful component.
#[test]
fn effective_render_lookup_forwards_a_live_stateful_element_and_rejects_a_stale_one() {
    use incular_widgets::StatefulBuilder;

    let key = Key::from("stateful component");
    let leaf_key = Key::from("stateful mounted render");
    let widget = Widget::from(StatefulBuilder::new({
        let leaf_key = leaf_key.clone();
        move |_, _| Widget::from(SizedBox::square(12.)).with_key(leaf_key.clone())
    }))
    .with_key(key.clone());

    let mut tree = WidgetTree::new();
    let root = tree.mount(Stack::new([widget.clone()]).into()).unwrap();
    layout(&mut tree);
    let element = tree.element_with_key(&key).unwrap();
    let rendered_child = tree.element_with_key(&leaf_key).unwrap();
    let effective = tree.render_id(rendered_child).unwrap();
    assert_ne!(tree.render_id(element), Some(effective), "stateful proxy");
    assert_eq!(
        tree.find_effective_render_object(element),
        Ok(Some(effective))
    );
    assert_eq!(
        tree.with_element_context(element, |ctx| ctx.find_render_object()),
        Some(Some(effective)),
    );
    assert_eq!(tree.render_size(effective), Some(Size::new(12., 12.)));

    tree.update(root, Stack::new([Container::new()]).into())
        .unwrap();
    layout(&mut tree);
    let error = tree.find_effective_render_object(element).unwrap_err();
    assert_eq!(error, Error::Unmounted { element });
    assert!(error.to_string().contains("Check the mounted state"));
    assert_eq!(tree.render_size(effective), None);

    tree.update(root, Stack::new([widget]).into()).unwrap();
    layout(&mut tree);
    let new_element = tree.element_with_key(&key).unwrap();
    assert_ne!(new_element, element);
    assert!(
        tree.find_effective_render_object(new_element)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        tree.find_effective_render_object(element),
        Err(Error::Unmounted { element }),
    );
}
