//! Flutter build_scope_test.dart:179: a dirty keyed ancestor/descendant swap.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Builder, Container, GlobalKey, Stack, StateSetter, StatefulBuilder, Widget,
    internal::{ElementId, Key, WidgetTree},
};

#[derive(Default)]
struct Builds {
    drew_middle: Cell<bool>,
    serial: Cell<u32>,
    counts: [Cell<Option<u32>>; 2],
    outer_setters: [RefCell<Option<StateSetter>>; 2],
    probe_setters: [RefCell<Option<StateSetter>>; 2],
}

const PROBE_KEY: [&str; 2] = ["part 0 probe", "part 1 probe"];

fn wrapper(child: Widget) -> Widget {
    Builder::new(move |_| child.clone()).into()
}

fn part(index: usize, builds: &Rc<Builds>, keys: [GlobalKey; 2]) -> Widget {
    let desc = StatefulBuilder::new({
        let builds = builds.clone();
        move |_, setter| {
            builds.outer_setters[index].replace(Some(setter));
            let show_nested = !builds.drew_middle.replace(true);
            let child = if show_nested {
                part(1 - index, &builds, keys)
            } else {
                Container::new().into()
            };
            let probe = StatefulBuilder::new({
                let builds = builds.clone();
                move |_, setter| {
                    builds.probe_setters[index].replace(Some(setter));
                    let serial = builds.serial.get() + 1;
                    builds.serial.set(serial);
                    builds.counts[index].set(Some(serial));
                    child.clone()
                }
            });
            wrapper(wrapper(Widget::from(probe).with_key(PROBE_KEY[index])))
        }
    });
    wrapper(Widget::from(desc).with_key(keys[index]))
}

fn host(child: Widget) -> Widget {
    Stack::new([child])
        .text_direction(TextDirection::Ltr)
        .into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn belongs_to(tree: &WidgetTree, mut child: ElementId, ancestor: ElementId) -> bool {
    while let Some(parent) = tree.parent(child) {
        if parent == ancestor {
            return true;
        }
        child = parent;
    }
    false
}

#[test]
fn dirty_keyed_ancestor_and_descendant_swap_depth_and_rebuild_their_retained_states() {
    let mut tree = WidgetTree::new();
    let keys = [
        GlobalKey::with_debug_label("key1"),
        GlobalKey::with_debug_label("key2"),
    ];
    let builds = Rc::new(Builds::default());
    let root = tree.mount(host(part(0, &builds, keys))).unwrap();
    frame(&mut tree);

    let scopes = keys.map(|key| tree.element_with_key(&key.into()).unwrap());
    let probes = PROBE_KEY.map(|key| {
        let element = tree.element_with_key(&Key::from(key)).unwrap();
        (element, tree.render_id(element).unwrap())
    });
    assert!(belongs_to(&tree, scopes[1], scopes[0]));
    let old_counts = std::array::from_fn::<_, 2, _>(|i| builds.counts[i].get().unwrap());
    for (index, probe_setter) in builds.probe_setters.iter().enumerate() {
        let setter = probe_setter.borrow().clone().unwrap();
        assert!(setter.set_state(|| builds.counts[index].set(None)));
    }
    for setter in &builds.outer_setters {
        assert!(setter.borrow().clone().unwrap().set_state(|| {}));
    }

    builds.serial.set(0);
    builds.drew_middle.set(false);
    tree.update(root, host(part(1, &builds, keys))).unwrap();
    frame(&mut tree);

    assert_eq!(tree.global_key_count(), 2);
    assert!(belongs_to(&tree, scopes[0], scopes[1]));
    assert!(!belongs_to(&tree, scopes[1], scopes[0]));
    for index in 0..2 {
        assert_eq!(
            tree.element_with_key(&keys[index].into()),
            Some(scopes[index])
        );
        assert_eq!(
            tree.element_with_key(&Key::from(PROBE_KEY[index])),
            Some(probes[index].0)
        );
        assert_eq!(tree.render_id(probes[index].0), Some(probes[index].1));
        assert_ne!(
            builds.counts[index].get().expect("must rebuild"),
            old_counts[index]
        );
    }
    tree.verify_invariants().unwrap();
}
