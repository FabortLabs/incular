use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, EdgeInsets};
use incular_core::Size;
use incular_widgets::{
    Builder, GlobalKey, Padding, SizedBox, StateSetter, StatefulBuilder, Widget,
    internal::WidgetTree,
};

#[derive(Clone, Copy)]
enum Flip {
    Unkeyed,
    Keyed,
    KeyedSharedChild,
    KeyedBuilder,
}

fn verify_flip(kind: Flip) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let left_visible = Rc::new(Cell::new(true));
    let setter = Rc::new(RefCell::new(None::<StateSetter>));
    let key = GlobalKey::new();
    let builder = |name| -> Widget {
        let log = log.clone();
        Builder::new(move |context| {
            log.borrow_mut()
                .push((name, context.depend_on::<u32>().unwrap()));
            SizedBox::shrink().into()
        })
        .into()
    };
    let keyed_container =
        |child: Widget| Widget::from(Padding::new(EdgeInsets::ZERO, child)).with_key(key);
    let (left, right, first_name, second_name) = match kind {
        Flip::Unkeyed => (builder("a"), builder("b"), "a", "b"),
        Flip::Keyed => (
            keyed_container(builder("a")),
            keyed_container(builder("b")),
            "a",
            "b",
        ),
        Flip::KeyedSharedChild => {
            let child = builder("shared");
            (
                keyed_container(child.clone()),
                keyed_container(child),
                "shared",
                "shared",
            )
        }
        Flip::KeyedBuilder => {
            let child = builder("shared").with_key(key);
            (child.clone(), child, "shared", "shared")
        }
    };
    let (root_value, left, right) = if matches!(kind, Flip::KeyedBuilder) {
        (2_u32, Widget::environment_scope(3_u32, left), right)
    } else {
        (
            1_u32,
            Widget::environment_scope(2_u32, Widget::environment_scope(3_u32, left)),
            Widget::environment_scope(2_u32, right),
        )
    };
    let flipper = StatefulBuilder::new({
        let left_visible = left_visible.clone();
        let setter = setter.clone();
        move |_, set| {
            setter.replace(Some(set));
            if left_visible.get() {
                left.clone()
            } else {
                right.clone()
            }
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(Widget::environment_scope(root_value, flipper.into()))
        .unwrap();
    let bounds = Constraints::tight(Size::new(80., 40.));
    tree.layout(bounds).unwrap();
    assert_eq!(
        log.borrow_mut().drain(..).collect::<Vec<_>>(),
        [(first_name, 3)]
    );
    let retained = tree.element_with_key(&key.into());
    if !matches!(kind, Flip::Unkeyed) {
        assert!(retained.is_some());
    }
    tree.layout(bounds).unwrap();
    assert!(log.borrow().is_empty());

    let set = setter.borrow().clone().unwrap();
    assert!(set.set_state(|| left_visible.set(false)));
    tree.layout(bounds).unwrap();
    assert_eq!(
        log.borrow_mut().drain(..).collect::<Vec<_>>(),
        [(second_name, 2)]
    );
    assert_eq!(tree.element_with_key(&key.into()), retained);

    assert!(set.set_state(|| left_visible.set(true)));
    tree.layout(bounds).unwrap();
    assert_eq!(
        log.borrow_mut().drain(..).collect::<Vec<_>>(),
        [(first_name, 3)]
    );
    assert_eq!(tree.element_with_key(&key.into()), retained);
}

#[test]
fn switching_branches_discards_the_inactive_inner_provider() {
    verify_flip(Flip::Unkeyed);
}

#[test]
fn switching_branches_moves_the_global_child_and_reads_the_new_providers() {
    verify_flip(Flip::Keyed);
}

#[test]
fn a_stable_child_of_the_moved_container_rebinds_its_provider() {
    verify_flip(Flip::KeyedSharedChild);
}

#[test]
fn a_stable_keyed_builder_rebinds_when_the_inner_scope_is_removed_and_reinserted() {
    verify_flip(Flip::KeyedBuilder);
}
