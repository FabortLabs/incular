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

#[cfg(debug_assertions)]
#[test]
fn a_child_cannot_invalidate_an_active_tree_ancestor() {
    use incular_widgets::{SizedBox, StateSetterError, internal::Key};

    let saved = Saved::default();
    let calls = Rc::new(Cell::new(0));
    let parent_builds = Rc::new(Cell::new(0));
    let requested = Rc::new(Cell::new(false));
    let result = Rc::new(Cell::new(None));
    let width = Rc::new(Cell::new(4));
    let parent = StatefulBuilder::new({
        let (calls, parent_builds, requested, result, width, saved) = (
            calls.clone(),
            parent_builds.clone(),
            requested.clone(),
            result.clone(),
            width.clone(),
            saved.clone(),
        );
        move |_, parent| {
            parent_builds.set(parent_builds.get() + 1);
            saved.replace(Some(parent.clone()));
            let measured = Widget::from(SizedBox::new().width(width.get() as f32).height(10.))
                .with_key("parent-state-width");
            let child = Widget::from(Builder::new({
                let (calls, requested, result, width) = (
                    calls.clone(),
                    requested.clone(),
                    result.clone(),
                    width.clone(),
                );
                move |_| {
                    if !requested.replace(true) {
                        result.set(Some(parent.try_set_state(|| {
                            calls.set(calls.get() + 1);
                            width.set(8);
                        })));
                    }
                    Container::new().into()
                }
            }));
            Stack::new([measured, child]).into()
        }
    });

    let mut tree = WidgetTree::new();
    let root = tree.mount(host(parent)).unwrap();
    frame(&mut tree);
    frame(&mut tree);
    assert_eq!(result.get(), Some(Err(StateSetterError::DuringBuild)));
    assert_eq!((calls.get(), width.get(), parent_builds.get()), (1, 8, 1));
    let measured = tree
        .element_with_key(&Key::from("parent-state-width"))
        .unwrap();
    assert_eq!(tree.element_layout_size(measured), Some(Size::new(4., 10.)));

    let setter = saved.take().unwrap();
    assert!(setter.set_state(|| width.set(12)));
    frame(&mut tree);
    frame(&mut tree);
    assert_eq!(parent_builds.get(), 2);
    assert_eq!(
        tree.element_layout_size(measured),
        Some(Size::new(12., 10.))
    );
    replace(&mut tree, root, Container::new());
    assert_eq!(calls.get(), 1);
    tree.verify_invariants().unwrap();
}

#[test]
fn a_parent_can_invalidate_its_retained_descendant_during_build() {
    use incular_widgets::{SizedBox, internal::Key};

    let parent_setter = Saved::default();
    let child_setter = Saved::default();
    let width = Rc::new(Cell::new(4));
    let should_update = Rc::new(Cell::new(false));
    let child = Widget::from(StatefulBuilder::new({
        let (child_setter, width) = (child_setter.clone(), width.clone());
        move |_, setter| {
            child_setter.replace(Some(setter));
            SizedBox::new().width(width.get() as f32).height(10.).into()
        }
    }))
    .with_key("retained-child");
    let parent = StatefulBuilder::new({
        let (parent_setter, should_update, width) =
            (parent_setter.clone(), should_update.clone(), width.clone());
        move |_, setter| {
            parent_setter.replace(Some(setter));
            if should_update.replace(false) {
                let descendant = child_setter.borrow().clone().unwrap();
                assert_eq!(descendant.try_set_state(|| width.set(8)), Ok(()));
            }
            child.clone()
        }
    });

    let mut tree = WidgetTree::new();
    tree.mount(host(parent)).unwrap();
    frame(&mut tree);
    let element = tree.element_with_key(&Key::from("retained-child")).unwrap();
    assert_eq!(tree.element_layout_size(element), Some(Size::new(4., 10.)));
    assert!(
        parent_setter
            .borrow()
            .as_ref()
            .unwrap()
            .set_state(|| should_update.set(true))
    );
    frame(&mut tree);
    assert_eq!(tree.element_layout_size(element), Some(Size::new(8., 10.)));
    tree.verify_invariants().unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn a_build_rejects_a_sibling_invalidation_but_not_an_independent_tree() {
    use incular_widgets::StateSetterError;

    let sibling = Saved::default();
    let unrelated = Saved::default();
    let stateful = |saved: Saved| -> Widget {
        StatefulBuilder::new(move |_, setter| {
            saved.replace(Some(setter));
            Container::new().into()
        })
        .into()
    };
    let mut other_tree = WidgetTree::new();
    other_tree.mount(host(stateful(unrelated.clone()))).unwrap();
    frame(&mut other_tree);

    let attempts = Rc::new(Cell::new(None));
    let callbacks = Rc::new(Cell::new(0));
    let actor_saved = Saved::default();
    let sibling_widget = stateful(sibling.clone());
    let actor = Widget::from(StatefulBuilder::new({
        let (attempts, callbacks, actor_saved) =
            (attempts.clone(), callbacks.clone(), actor_saved.clone());
        move |_, setter| {
            actor_saved.replace(Some(setter));
            if attempts.get().is_none()
                && let (Some(sibling), Some(unrelated)) =
                    (sibling.borrow().clone(), unrelated.borrow().clone())
            {
                let tick = || callbacks.set(callbacks.get() + 1);
                attempts.set(Some((
                    sibling.try_set_state(tick),
                    unrelated.try_set_state(tick),
                )));
            }
            Container::new().into()
        }
    }));
    // Rebuild the actor on demand so the sibling is already mounted, even
    // if the retained engine's initial traversal visits the actor first.
    let mut tree = WidgetTree::new();
    tree.mount(host(Stack::new([actor, sibling_widget])))
        .unwrap();
    frame(&mut tree);
    assert!(actor_saved.borrow().as_ref().unwrap().set_state(|| {}));
    frame(&mut tree);
    assert_eq!(
        attempts.get(),
        Some((Err(StateSetterError::DuringBuild), Ok(())))
    );
    assert_eq!(callbacks.get(), 2);
}

#[cfg(debug_assertions)]
#[test]
fn a_retained_setter_uses_its_new_ancestors_after_a_global_key_move() {
    use incular_widgets::{GlobalKey, StateSetterError, internal::Key};

    let key = GlobalKey::new();
    let saved_child = Saved::default();
    let parent_a = Saved::default();
    let parent_b = Saved::default();
    let in_first_branch = Rc::new(Cell::new(true));
    let should_try = Rc::new(Cell::new(false));
    let actual = Rc::new(Cell::new(None));
    let child = Widget::from(StatefulBuilder::new({
        let saved_child = saved_child.clone();
        move |_, setter| {
            saved_child.replace(Some(setter));
            Container::new().into()
        }
    }))
    .with_key(key);
    let branch = |id: &'static str, first: bool, saved_parent: Saved| {
        Widget::from(StatefulBuilder::new({
            let (in_first_branch, should_try, actual, child, saved_child) = (
                in_first_branch.clone(),
                should_try.clone(),
                actual.clone(),
                child.clone(),
                saved_child.clone(),
            );
            move |_, setter| {
                saved_parent.replace(Some(setter));
                if should_try.replace(false) {
                    actual.set(Some(
                        saved_child.borrow().as_ref().unwrap().try_set_state(|| {}),
                    ));
                }
                if in_first_branch.get() == first {
                    child.clone()
                } else {
                    Container::new().into()
                }
            }
        }))
        .with_key(id)
    };
    let first = branch("first", true, parent_a.clone());
    let second = branch("second", false, parent_b.clone());
    let mut tree = WidgetTree::new();
    tree.mount(host(Stack::new([first, second]))).unwrap();
    frame(&mut tree);
    let child_before = tree.element_with_key(&Key::Global(key)).unwrap();
    let old_parent = tree.parent(child_before).unwrap();
    let old_child_setter = saved_child.borrow().clone().unwrap();

    // Move the child before trying either branch's invalidation.
    in_first_branch.set(false);
    assert!(parent_a.borrow().as_ref().unwrap().set_state(|| {}));
    assert!(parent_b.borrow().as_ref().unwrap().set_state(|| {}));
    frame(&mut tree);
    assert_eq!(tree.element_with_key(&Key::Global(key)), Some(child_before));
    assert_ne!(tree.parent(child_before), Some(old_parent));
    assert!(old_child_setter.is_mounted());
    saved_child.replace(Some(old_child_setter));

    for (parent, expected) in [
        (&parent_a, Err(StateSetterError::DuringBuild)),
        (&parent_b, Ok(())),
    ] {
        let setter = parent.borrow().clone().unwrap();
        assert!(setter.set_state(|| should_try.set(true)));
        frame(&mut tree);
        assert_eq!(actual.take(), Some(expected));
    }
    tree.verify_invariants().unwrap();
}

#[test]
fn an_ordinary_builder_can_invalidate_a_retained_descendant_in_the_same_frame() {
    update_retained_descendant_during_build(false);
}

#[test]
fn a_box_layout_builder_can_invalidate_a_retained_descendant_in_the_same_frame() {
    update_retained_descendant_during_build(true);
}

fn update_retained_descendant_during_build(constraint_dependent: bool) {
    use incular_widgets::{LayoutBuilder, SizedBox, internal::Key};

    let child_setter = Saved::default();
    let updates = Rc::new(Cell::new(0));
    let width = Rc::new(Cell::new(4));
    let child = Widget::from(StatefulBuilder::new({
        let (child_setter, width) = (child_setter.clone(), width.clone());
        move |_, setter| {
            child_setter.replace(Some(setter));
            SizedBox::new().width(width.get() as f32).height(10.).into()
        }
    }))
    .with_key("stateless-descendant");
    let parent = |do_update: bool| -> Widget {
        let build = {
            let (child, child_setter, updates, width) = (
                child.clone(),
                child_setter.clone(),
                updates.clone(),
                width.clone(),
            );
            move || {
                if do_update && updates.get() == 0 {
                    let descendant = child_setter.borrow().clone().unwrap();
                    assert_eq!(
                        descendant.try_set_state(|| {
                            updates.set(updates.get() + 1);
                            width.set(8);
                        }),
                        Ok(())
                    );
                }
                child.clone()
            }
        };
        if constraint_dependent {
            LayoutBuilder::new(move |_, _| build()).into()
        } else {
            Builder::new(move |_| build()).into()
        }
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(host(parent(false))).unwrap();
    frame(&mut tree);
    let element = tree
        .element_with_key(&Key::from("stateless-descendant"))
        .unwrap();
    assert_eq!(tree.element_layout_size(element), Some(Size::new(4., 10.)));
    replace(&mut tree, root, parent(true));
    assert_eq!(tree.element_layout_size(element), Some(Size::new(8., 10.)));
    assert_eq!(updates.get(), 1);
    tree.verify_invariants().unwrap();
}

#[test]
fn a_subtree_build_does_not_drain_unrelated_reactive_work() {
    use incular_core::reactivity::DependencySource;
    use incular_widgets::{SizedBox, internal::Key};

    let source = DependencySource::default();
    let width = Rc::new(Cell::new(4));
    let calls = Rc::new(Cell::new(0));
    let passive = Widget::from(Builder::new({
        let (source, width) = (source.clone(), width.clone());
        move |_| {
            source.track();
            SizedBox::new().width(width.get() as f32).height(10.).into()
        }
    }))
    .with_key("reactive-sibling");
    let tree_description = |active: bool| {
        Stack::new([
            Widget::from(Builder::new({
                let (source, width, calls) = (source.clone(), width.clone(), calls.clone());
                move |_| {
                    if active && calls.get() == 0 {
                        calls.set(1);
                        width.set(8);
                        source.notify();
                    }
                    Container::new().into()
                }
            })),
            passive.clone(),
        ])
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(host(tree_description(false))).unwrap();
    frame(&mut tree);
    let passive_id = tree
        .element_with_key(&Key::from("reactive-sibling"))
        .unwrap();
    assert_eq!(
        tree.element_layout_size(passive_id),
        Some(Size::new(4., 10.))
    );
    replace(&mut tree, root, tree_description(true));
    assert_eq!(calls.get(), 1);
    assert_eq!(
        tree.element_layout_size(passive_id),
        Some(Size::new(4., 10.))
    );
    frame(&mut tree);
    assert_eq!(
        tree.element_layout_size(passive_id),
        Some(Size::new(8., 10.))
    );
    tree.verify_invariants().unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn child_disposal_cannot_invalidate_a_still_mounted_parent() {
    use incular_widgets::{SizedBox, StateSetterError, internal::Key};

    let saved = Saved::default();
    let visible = Rc::new(Cell::new(true));
    let width = Rc::new(Cell::new(4));
    let builds = Rc::new(Cell::new(0));
    let ran = Rc::new(Cell::new(0));
    let result = Rc::new(Cell::new(None));
    let parent = StatefulBuilder::new({
        let (saved, visible, width, builds, ran, result) = (
            saved.clone(),
            visible.clone(),
            width.clone(),
            builds.clone(),
            ran.clone(),
            result.clone(),
        );
        move |_, setter| {
            builds.set(builds.get() + 1);
            saved.replace(Some(setter.clone()));
            let measured = Widget::from(SizedBox::new().width(width.get() as f32).height(10.))
                .with_key("width");
            if !visible.get() {
                return Stack::new([measured]).into();
            }
            let (width, ran, result) = (width.clone(), ran.clone(), result.clone());
            let child = Widget::from(SizedBox::shrink()).observe_retained_mount(move |mounted| {
                if !mounted {
                    assert!(setter.is_mounted());
                    result.set(Some(setter.try_set_state(|| {
                        ran.set(ran.get() + 1);
                        width.set(8);
                    })));
                }
            });
            Stack::new([measured, child]).into()
        }
    });

    let mut tree = WidgetTree::new();
    tree.mount(host(parent)).unwrap();
    frame(&mut tree);
    let measured = tree.element_with_key(&Key::from("width")).unwrap();
    assert_eq!(tree.element_layout_size(measured), Some(Size::new(4., 10.)));
    let setter = saved.borrow().clone().unwrap();
    assert!(setter.set_state(|| visible.set(false)));
    frame(&mut tree);
    assert_eq!(result.get(), Some(Err(StateSetterError::DuringDisposal)));
    assert_eq!((ran.get(), width.get(), builds.get()), (1, 8, 2));
    assert_eq!(tree.element_layout_size(measured), Some(Size::new(4., 10.)));
    frame(&mut tree);
    assert_eq!(builds.get(), 2);
    assert_eq!(tree.element_layout_size(measured), Some(Size::new(4., 10.)));

    assert!(setter.set_state(|| width.set(12)));
    frame(&mut tree);
    assert_eq!(builds.get(), 3);
    assert_eq!(
        tree.element_layout_size(measured),
        Some(Size::new(12., 10.))
    );
    tree.verify_invariants().unwrap();
}

/// widgets/build_scope_test.dart:167, a setter from the retiring owner
/// is invoked synchronously by an actual unmount callback.
#[test]
fn a_retiring_owners_setter_rejects_updates_during_unmount() {
    use incular_widgets::{SizedBox, StateSetterError};

    let unmounts = Rc::new(Cell::new(0));
    let ran = Rc::new(Cell::new(false));
    let result = Rc::new(Cell::new(None));
    let owner = StatefulBuilder::new({
        let (unmounts, ran, result) = (unmounts.clone(), ran.clone(), result.clone());
        move |_, setter| {
            let (unmounts, ran, result) = (unmounts.clone(), ran.clone(), result.clone());
            Widget::from(SizedBox::shrink()).observe_retained_mount(move |mounted| {
                if !mounted {
                    unmounts.set(unmounts.get() + 1);
                    assert!(!setter.is_mounted());
                    result.set(Some(setter.try_set_state(|| ran.set(true))));
                }
            })
        }
    });

    let mut tree = WidgetTree::new();
    let root = tree.mount(host(owner)).unwrap();
    frame(&mut tree);
    assert_eq!(unmounts.get(), 0);
    assert!(result.get().is_none());

    replace(&mut tree, root, SizedBox::shrink());
    assert_eq!(unmounts.get(), 1);
    assert_eq!(result.get(), Some(Err(StateSetterError::Unmounted)));
    assert!(!ran.get());
    tree.verify_invariants().unwrap();
}
