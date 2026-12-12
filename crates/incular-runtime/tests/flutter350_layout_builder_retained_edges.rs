//! Exact Flutter LayoutBuilder parent-data and same-frame state moves.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Column, Directionality, Expanded, GlobalKey, LayoutBuilder, Row, SizedBox,
    StateSetter, StatefulBuilder, Widget,
    internal::{Key, WidgetTree},
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn flex_parent_data_is_reapplied_to_a_retained_child_when_constraints_change() {
    for has_sibling in [false, true] {
        let flex = Rc::new(Cell::new(1));
        let constraints_seen = Rc::new(RefCell::new(Vec::new()));
        let layout: Widget = LayoutBuilder::new({
            let flex = flex.clone();
            let constraints_seen = constraints_seen.clone();
            move |_, constraints: Constraints| {
                constraints_seen.borrow_mut().push(constraints.max_height());
                let primary = Widget::from(SizedBox::new().height(100.)).with_key("primary");
                let mut children = vec![Widget::from(Expanded::new(primary).flex(flex.get()))];
                if has_sibling {
                    children.push(Expanded::new(SizedBox::new()).into());
                }
                Column::new(children).into()
            }
        })
        .into();
        let scene = |height| -> Widget {
            Directionality::new(
                TextDirection::Ltr,
                Row::new([SizedBox::new()
                    .width(100.)
                    .height(height)
                    .child(layout.clone())]),
            )
            .into()
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(100.)).unwrap();
        let view = Constraints::tight(Size::new(800., 600.));
        tree.layout(view).unwrap();
        let key = Key::from("primary");
        let primary = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(primary);
        let before = tree.element_layout_size(primary).unwrap().height;
        let expected_before = if has_sibling { 50. } else { 100. };
        assert_eq!(before, expected_before);

        flex.set(2);
        tree.update(root, scene(50.)).unwrap();
        tree.layout(view).unwrap();
        assert_eq!(*constraints_seen.borrow(), [100., 50.]);
        assert_eq!(tree.element_with_key(&key), Some(primary));
        assert_eq!(tree.render_id(primary), render);
        let after = tree.element_layout_size(primary).unwrap().height;
        let expected_after = if has_sibling { 100. / 3. } else { 50. };
        assert!(
            (after - expected_after).abs() < 0.001,
            "{after} != {expected_after}"
        );
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn a_dirty_stateful_child_keeps_its_identity_when_flipped_in_and_out_of_a_layout_builder() {
    let child_setter = Rc::<RefCell<Option<StateSetter>>>::default();
    let outer_setter = Rc::<RefCell<Option<StateSetter>>>::default();
    let builds = Rc::new(Cell::new(0));
    let state = Rc::new(Cell::new(0));
    let seen = Rc::new(Cell::new(0));
    let key = Key::Global(GlobalKey::new());
    let inner = Widget::from(StatefulBuilder::new({
        let child_setter = child_setter.clone();
        let builds = builds.clone();
        let state = state.clone();
        let seen = seen.clone();
        move |_, setter| {
            child_setter.replace(Some(setter));
            builds.set(builds.get() + 1);
            seen.set(state.get());
            SizedBox::new().into()
        }
    }))
    .with_key(key.clone());
    let inner: Widget = Builder::new(move |_| inner.clone()).into();
    let through_layout: Widget = LayoutBuilder::new({
        let inner = inner.clone();
        move |_, _| inner.clone()
    })
    .into();
    let show_layout = Rc::new(Cell::new(true));
    let mut runtime = Runtime::new(
        StatefulBuilder::new({
            let outer_setter = outer_setter.clone();
            let show_layout = show_layout.clone();
            move |_, setter| {
                outer_setter.replace(Some(setter));
                if show_layout.get() {
                    through_layout.clone()
                } else {
                    inner.clone()
                }
            }
        })
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let child = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(child);
    let child_handle = child_setter.borrow().as_ref().unwrap().clone();
    let outer_handle = outer_setter.borrow().as_ref().unwrap().clone();
    assert_eq!(builds.get(), 1);

    for expected in 1..=3 {
        let previous_builds = builds.get();
        assert!(child_handle.set_state(|| state.set(expected)));
        assert!(outer_handle.set_state(|| show_layout.set(!show_layout.get())));
        frame(&mut runtime);
        assert!(builds.get() > previous_builds);
        assert_eq!(seen.get(), expected);
        assert!(child_handle.is_mounted());
        assert_eq!(runtime.tree().element_with_key(&key), Some(child));
        assert_eq!(runtime.tree().render_id(child), render);
        runtime.tree().verify_invariants().unwrap();
    }
}

#[test]
fn a_layout_built_global_child_keeps_mount_state_when_its_parent_is_wrapped() {
    let created = Rc::new(Cell::new(0));
    let wrapper = incular_runtime::Signal::new(false);
    let key = Key::Global(GlobalKey::new());
    let child = Widget::with_mounted_value(
        {
            let created = created.clone();
            move || created.set(created.get() + 1)
        },
        |_, _| SizedBox::new().into(),
    )
    .with_key(key.clone());
    let root = Builder::new({
        let wrapper = wrapper.clone();
        move |_| {
            let child = child.clone();
            let layout = LayoutBuilder::new(move |_, _| child.clone());
            if wrapper.get() {
                SizedBox::new().child(layout).into()
            } else {
                layout.into()
            }
        }
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    let child = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(child).unwrap();
    assert_eq!(created.get(), 1);
    for next in [true, false] {
        wrapper.set(next);
        frame(&mut runtime);
        assert_eq!(created.get(), 1);
        assert_eq!(runtime.tree().element_with_key(&key), Some(child));
        assert_eq!(runtime.tree().render_id(child), Some(render));
        runtime.tree().verify_invariants().unwrap();
    }
}

#[test]
fn a_dirty_dependent_moves_out_before_the_layout_builder_runs_again() {
    use incular_core::Color;
    use incular_widgets::{ColoredBox, MediaQuery, MediaQueryData};

    let leaf_handle = Rc::<RefCell<Option<StateSetter>>>::default();
    let layout_handle = Rc::<RefCell<Option<StateSetter>>>::default();
    let deep_handle = Rc::<RefCell<Option<StateSetter>>>::default();
    let key = Key::Global(GlobalKey::new());
    let layout_reads = Rc::new(Cell::new(0));
    let media_seen = Rc::new(RefCell::new(Vec::new()));
    let keyed = Widget::from(StatefulBuilder::new({
        let leaf_handle = leaf_handle.clone();
        let media_seen = media_seen.clone();
        move |context, state| {
            leaf_handle.replace(Some(state));
            media_seen.borrow_mut().push(MediaQuery::size_of(context));
            SizedBox::square(10.).into()
        }
    }))
    .with_key(key.clone());
    let layout_child = Rc::new(RefCell::new(keyed.clone()));
    let deep_child = Rc::new(RefCell::new(Widget::from(SizedBox::shrink())));
    let layout: Widget = StatefulBuilder::new({
        let layout_handle = layout_handle.clone();
        let layout_reads = layout_reads.clone();
        let layout_child = layout_child.clone();
        move |_, state| {
            layout_handle.replace(Some(state));
            let child = layout_child.clone();
            let reads = layout_reads.clone();
            LayoutBuilder::new(move |_, _| {
                reads.set(reads.get() + 1);
                child.borrow().clone()
            })
            .into()
        }
    })
    .into();
    let deep: Widget = StatefulBuilder::new({
        let deep_handle = deep_handle.clone();
        let deep_child = deep_child.clone();
        move |_, state| {
            deep_handle.replace(Some(state));
            deep_child.borrow().clone()
        }
    })
    .into();
    let green = Color::rgba(0, 255, 0, 255);
    let deep = (0..6).fold(deep, |child, _| ColoredBox::new(green, child).into());
    let media = MediaQueryData {
        viewport: Size::new(800., 600.),
        ..Default::default()
    };
    let scene = Directionality::new(
        TextDirection::Ltr,
        MediaQuery::new(media, Column::new([layout, deep])),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime);
    assert_eq!(layout_reads.get(), 1);
    let element = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    let previous_parent = runtime.tree().parent(element).unwrap();
    let original = leaf_handle.borrow().clone().unwrap();
    assert!(original.set_state(|| {}));
    assert!(deep_handle.borrow().as_ref().unwrap().set_state(|| {
        deep_child.replace(keyed);
    }));
    assert!(layout_handle.borrow().as_ref().unwrap().set_state(|| {
        layout_child.replace(Widget::from(SizedBox::shrink()));
    }));
    frame(&mut runtime);
    assert_eq!(layout_reads.get(), 2);
    assert_eq!(runtime.tree().element_with_key(&key), Some(element));
    assert_eq!(runtime.tree().render_id(element), Some(render));
    assert_ne!(runtime.tree().parent(element), Some(previous_parent));
    assert!(original.is_mounted());
    assert!(media_seen.borrow().len() >= 2);
    assert!(
        media_seen
            .borrow()
            .iter()
            .all(|size| *size == Size::new(800., 600.))
    );
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn dirty_nested_global_key_state_survives_unkeyed_wrapper_reordering() {
    use incular_widgets::{Container, Text};

    let outer = Rc::<RefCell<Option<StateSetter>>>::default();
    let setters: Rc<[RefCell<Option<StateSetter>>; 2]> = Rc::default();
    let builds = Rc::new(RefCell::new([0_u32; 2]));
    let order = Rc::new(Cell::new([1, 0]));
    let containers = [GlobalKey::new(), GlobalKey::new()];
    let leaves = [GlobalKey::new(), GlobalKey::new()];
    let mut runtime = Runtime::new(
        StatefulBuilder::new({
            let outer = outer.clone();
            let order = order.clone();
            let setters = setters.clone();
            let builds = builds.clone();
            move |_, setter| {
                outer.replace(Some(setter));
                Column::new(order.get().map(|i| {
                    // The outer Builder deliberately has no key. Both the
                    // container it produces and the stateful leaf do.
                    Widget::from(Builder::new({
                        let setters = setters.clone();
                        let builds = builds.clone();
                        move |_| {
                            let leaf = Widget::from(StatefulBuilder::new({
                                let setters = setters.clone();
                                let builds = builds.clone();
                                move |_, setter| {
                                    setters[i].replace(Some(setter));
                                    builds.borrow_mut()[i] += 1;
                                    Text::new("leaf").text_direction(TextDirection::Ltr).into()
                                }
                            }))
                            .with_key(leaves[i]);
                            Widget::from(Container::new().child(leaf)).with_key(containers[i])
                        }
                    }))
                }))
                .into()
            }
        })
        .into(),
    )
    .unwrap();

    let locate = |runtime: &Runtime, keys: [GlobalKey; 2]| {
        keys.map(|key| runtime.tree().element_with_key(&Key::Global(key)).unwrap())
    };
    frame(&mut runtime);
    let initial_containers = locate(&runtime, containers);
    let initial_leaves = locate(&runtime, leaves);
    let initial_renders = initial_leaves.map(|leaf| runtime.tree().render_id(leaf));
    let initial_rects = initial_leaves.map(|leaf| runtime.tree().element_bounds(leaf).unwrap());
    assert!(initial_rects[1].origin.y < initial_rects[0].origin.y);
    assert_eq!(*builds.borrow(), [1, 1]);

    let first_leaf = setters[1].borrow().as_ref().unwrap().clone();
    assert!(first_leaf.set_state(|| {}));
    frame(&mut runtime);
    assert_eq!(*builds.borrow(), [1, 2]);

    assert!(
        outer
            .borrow()
            .as_ref()
            .unwrap()
            .set_state(|| order.set([0, 1]))
    );
    frame(&mut runtime);
    assert_eq!(locate(&runtime, containers), initial_containers);
    assert_eq!(locate(&runtime, leaves), initial_leaves);
    assert_eq!(
        initial_leaves.map(|leaf| runtime.tree().render_id(leaf)),
        initial_renders
    );
    assert_eq!(
        initial_leaves.map(|leaf| runtime.tree().element_bounds(leaf).unwrap()),
        [initial_rects[1], initial_rects[0]]
    );
    let before = *builds.borrow();
    assert!(first_leaf.set_state(|| {}));
    frame(&mut runtime);
    assert_eq!(*builds.borrow(), [before[0], before[1] + 1]);
    runtime.tree().verify_invariants().unwrap();
}
