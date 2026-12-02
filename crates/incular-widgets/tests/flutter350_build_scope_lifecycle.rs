//! Measured widget build order, self updates, and parent updates.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Builder, Container, Stack, StateSetter, StatefulBuilder, Widget,
    internal::{ElementId, WidgetTree},
};

type Saved = Rc<RefCell<Option<StateSetter>>>;

fn host(child: impl Into<Widget>) -> Widget {
    Stack::new([child.into()])
        .text_direction(TextDirection::Ltr)
        .into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(100., 60.)))
        .unwrap();
}

fn replace(tree: &mut WidgetTree, root: ElementId, next: impl Into<Widget>) {
    tree.update(root, host(next)).unwrap();
    frame(tree);
}

#[test]
fn benign_self_updates_during_build_follow_the_original_mount_flip_counts() {
    let builds = Rc::new(Cell::new(0));
    let probe = {
        let builds = builds.clone();
        move |key: &'static str| {
            Widget::from(StatefulBuilder::new({
                let builds = builds.clone();
                move |_, setter| {
                    assert!(setter.set_state(|| {}));
                    builds.set(builds.get() + 1);
                    Container::new().into()
                }
            }))
            .with_key(key)
        }
    };
    let mut tree = WidgetTree::new();
    assert_eq!(builds.get(), 0);
    let root = tree.mount(host(probe("a"))).unwrap();
    frame(&mut tree);
    assert_eq!(builds.get(), 1);
    replace(&mut tree, root, probe("b"));
    assert_eq!(builds.get(), 2);

    let saved = Saved::default();
    let right = Rc::new(Cell::new(false));
    let flip = StatefulBuilder::new({
        let (saved, right) = (saved.clone(), right.clone());
        move |_, setter| {
            saved.replace(Some(setter));
            if right.get() {
                probe("c")
            } else {
                Container::new().into()
            }
        }
    });
    replace(&mut tree, root, flip);
    assert_eq!(builds.get(), 2);
    for (show, expected) in [(true, 3), (false, 3)] {
        let setter = saved.borrow().clone().unwrap();
        assert!(setter.set_state(|| right.set(show)));
        frame(&mut tree);
        assert_eq!(builds.get(), expected);
        frame(&mut tree);
        assert_eq!(
            builds.get(),
            expected,
            "benign self update must not schedule an extra frame"
        );
    }
    replace(&mut tree, root, Container::new());
    assert_eq!(builds.get(), 3);
}

#[test]
fn the_self_update_executes_and_a_later_external_update_still_schedules_a_build() {
    use incular_widgets::{SizedBox, internal::Key};

    let saved = Saved::default();
    let value = Rc::new(Cell::new(4));
    let builds = Rc::new(Cell::new(0));
    let widget = StatefulBuilder::new({
        let (saved, value, builds) = (saved.clone(), value.clone(), builds.clone());
        move |_, setter| {
            builds.set(builds.get() + 1);
            if value.get() == 4 {
                assert!(setter.set_state(|| value.set(8)));
            }
            saved.replace(Some(setter));
            Widget::from(SizedBox::new().width(value.get() as f32).height(10.)).with_key("measured")
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(host(widget)).unwrap();
    frame(&mut tree);
    let element = tree.element_with_key(&Key::from("measured")).unwrap();
    assert_eq!(tree.element_layout_size(element), Some(Size::new(8., 10.)));
    frame(&mut tree);
    assert_eq!(builds.get(), 1);

    let setter = saved.borrow().clone().unwrap();
    assert!(setter.set_state(|| value.set(12)));
    frame(&mut tree);
    assert_eq!(tree.element_layout_size(element), Some(Size::new(12., 10.)));
    frame(&mut tree);
    assert_eq!(builds.get(), 2);
}

#[test]
fn a_child_build_can_call_a_live_parent_setter_in_incular() {
    let calls = Rc::new(Cell::new(0));
    let parent_builds = Rc::new(Cell::new(0));
    let requested = Rc::new(Cell::new(false));
    let parent = StatefulBuilder::new({
        let (calls, parent_builds, requested) =
            (calls.clone(), parent_builds.clone(), requested.clone());
        move |_, parent| {
            parent_builds.set(parent_builds.get() + 1);
            Builder::new({
                let (calls, requested) = (calls.clone(), requested.clone());
                move |_| {
                    if !requested.replace(true) {
                        assert!(parent.set_state(|| calls.set(calls.get() + 1)));
                    }
                    Container::new().into()
                }
            })
            .into()
        }
    });
    let mut tree = WidgetTree::new();
    let root = tree.mount(host(parent)).unwrap();
    frame(&mut tree);
    frame(&mut tree);
    assert_eq!(calls.get(), 1);
    assert!(
        parent_builds.get() >= 2,
        "the accepted parent invalidation has an effect"
    );
    replace(&mut tree, root, Container::new());
    assert_eq!(calls.get(), 1);
    tree.verify_invariants().unwrap();
}
