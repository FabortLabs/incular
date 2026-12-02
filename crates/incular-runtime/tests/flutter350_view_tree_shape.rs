//! Pinned Flutter tree_shape_test.dart: explicit views versus a native tree host.

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Center, ColoredBox, Container, GlobalKey, SizedBox, View, ViewAnchor, ViewId, Widget,
    internal::{ElementId, Key, RenderKind},
};

const SAMPLE: Color = Color::rgba(255, 255, 0, 255);
const SECONDARY: ViewId = ViewId::new(100);
const BOUNDS: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime.run_frame(Constraints::tight(BOUNDS)).unwrap().0
}

fn scoped(runtime: &Runtime, element: ElementId) -> Option<ViewId> {
    runtime
        .tree()
        .with_element_context(element, |context| {
            View::maybe_of(context).map(|view| view.id)
        })
        .expect("view query must inspect a mounted element")
}

fn paint_is_live(list: &DisplayList) {
    assert!(
        list.commands().iter().any(|operation| matches!(
            operation,
            PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. }
            if *color == SAMPLE
        )),
        "real render output must include the colored child"
    );
}

fn host(child: impl Into<Widget>) -> Widget {
    let child = child.into();
    Builder::new(move |_| child.clone()).into()
}

fn named_box(key: impl Into<Key>) -> Widget {
    Widget::from(ColoredBox::new(SAMPLE, SizedBox::square(20.))).with_key(key)
}

#[test]
fn a_native_runtime_already_has_a_render_tree_for_a_direct_colored_root() {
    let mut runtime = Runtime::new(ColoredBox::empty(SAMPLE).into()).unwrap();
    paint_is_live(&frame(&mut runtime));
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    let render = tree.render_id(root).unwrap();
    assert!(matches!(
        tree.render_object_kind(render),
        Some(RenderKind::Colored { .. })
    ));
    assert_eq!(tree.element_layout_size(root), Some(BOUNDS));
}

#[test]
fn a_keyed_colored_render_can_leave_its_explicit_view_for_the_native_root() {
    let key = GlobalKey::new();
    let leaf = named_box(key);
    let mut runtime = Runtime::new(host(View::new(SECONDARY, leaf.clone()))).unwrap();
    paint_is_live(&frame(&mut runtime));
    let root = runtime.tree().root().unwrap();
    let element = runtime.tree().element_with_key(&key.into()).unwrap();
    let render = runtime.tree().render_id(element);
    assert_eq!(scoped(&runtime, element), Some(SECONDARY));

    runtime.schedule_update(root, host(leaf)).unwrap();
    paint_is_live(&frame(&mut runtime));
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(element));
    assert_eq!(runtime.tree().render_id(element), render);
    assert_ne!(scoped(&runtime, element), Some(SECONDARY));
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn a_view_scope_under_center_uses_the_existing_render_tree() {
    let mut runtime =
        Runtime::new(Center::new(View::new(SECONDARY, named_box("nested"))).into()).unwrap();
    paint_is_live(&frame(&mut runtime));
    let child = runtime
        .tree()
        .element_with_key(&Key::from("nested"))
        .unwrap();
    assert_eq!(scoped(&runtime, child), Some(SECONDARY));
    assert_eq!(
        runtime.tree().element_bounds(child).unwrap().size,
        Size::new(20., 20.)
    );
}

#[test]
fn the_primary_child_of_an_anchor_can_install_an_explicit_view_scope() {
    let anchor = ViewAnchor::new(View::new(SECONDARY, named_box("anchor child")));
    let controller = anchor.controller();
    let mut runtime = Runtime::new(View::primary(anchor.into_widget()).into()).unwrap();
    paint_is_live(&frame(&mut runtime));
    let child = runtime
        .tree()
        .element_with_key(&Key::from("anchor child"))
        .unwrap();
    assert_eq!(scoped(&runtime, child), Some(SECONDARY));
    assert!(!controller.data().attached);
    assert!(controller.active_handle().is_none());
}

#[test]
fn a_global_key_can_move_an_explicit_view_below_another_view_scope() {
    let key = GlobalKey::new();
    let secondary = Widget::from(View::new(SECONDARY, named_box("under secondary"))).with_key(key);
    let mut runtime = Runtime::new(host(secondary.clone())).unwrap();
    paint_is_live(&frame(&mut runtime));
    let root = runtime.tree().root().unwrap();
    let owner = runtime.tree().element_with_key(&key.into()).unwrap();
    let child_key = Key::from("under secondary");
    let child = runtime.tree().element_with_key(&child_key).unwrap();
    let render = runtime.tree().render_id(child);

    runtime
        .schedule_update(root, host(View::primary(secondary)))
        .unwrap();
    paint_is_live(&frame(&mut runtime));
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(owner));
    assert_eq!(runtime.tree().element_with_key(&child_key), Some(child));
    assert_eq!(runtime.tree().render_id(child), render);
    assert_eq!(scoped(&runtime, child), Some(SECONDARY));
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn detached_view_anchor_is_legal_at_the_top_of_a_native_runtime() {
    let anchor = ViewAnchor::new(Widget::from(SizedBox::new()).with_key("body"));
    let controller = anchor.controller();
    let mut runtime = Runtime::new(anchor.into_widget()).unwrap();
    let _ = frame(&mut runtime);
    let body = runtime.tree().element_with_key(&Key::from("body")).unwrap();
    assert_eq!(runtime.tree().element_layout_size(body), Some(BOUNDS));
    assert!(!controller.data().attached);
    assert!(controller.data().last_error.is_none());
}

#[test]
fn a_keyed_view_anchor_can_leave_an_ambient_view_without_remounting() {
    let key = GlobalKey::new();
    let anchor: Widget = ViewAnchor::new(Widget::from(SizedBox::new()).with_key("anchor body"))
        .into_widget()
        .with_key(key);
    let mut runtime = Runtime::new(host(View::new(SECONDARY, anchor.clone()))).unwrap();
    let _ = frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let owner = runtime.tree().element_with_key(&key.into()).unwrap();
    let child_key = Key::from("anchor body");
    let child = runtime.tree().element_with_key(&child_key).unwrap();
    let render = runtime.tree().render_id(child);
    assert_eq!(scoped(&runtime, child), Some(SECONDARY));

    runtime.schedule_update(root, host(anchor)).unwrap();
    let _ = frame(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(owner));
    assert_eq!(runtime.tree().element_with_key(&child_key), Some(child));
    assert_eq!(runtime.tree().render_id(child), render);
    assert_ne!(scoped(&runtime, child), Some(SECONDARY));
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn installing_a_view_at_the_top_is_also_valid() {
    let child = Widget::from(Container::new()).with_key("container");
    let mut runtime = Runtime::new(View::primary(child).into()).unwrap();
    let _ = frame(&mut runtime);
    let body = runtime
        .tree()
        .element_with_key(&Key::from("container"))
        .unwrap();
    assert_eq!(scoped(&runtime, body), Some(ViewId::PRIMARY));
    assert!(runtime.tree().element_layout_size(body).is_some());
}

fn implicit_view_owner(runtime: &Runtime, child: ElementId) -> ElementId {
    runtime
        .tree()
        .with_element_context(child, |context| {
            let mut found = None;
            context.visit_ancestor_elements(|id, ancestor| {
                if matches!(ancestor.key(), Some(Key::GlobalObject(_))) {
                    found = Some(id);
                    false
                } else {
                    true
                }
            });
            found.expect("the controller's implicit raw view key")
        })
        .unwrap()
}

fn wrap_view(view: &Widget, wrapped: bool) -> Widget {
    host(if wrapped {
        Widget::from(SizedBox::new().child(view.clone())).with_key("external view wrapper")
    } else {
        view.clone()
    })
}

#[test]
fn a_view_keeps_its_implicit_owner_and_sized_child_across_wrapper_changes() {
    let body = Widget::from(SizedBox::new()).with_key("stable view child");
    let descriptor = Widget::from(View::new(SECONDARY, body));
    let mut runtime = Runtime::new(wrap_view(&descriptor, false)).unwrap();
    let _ = frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let child = runtime
        .tree()
        .element_with_key(&Key::from("stable view child"))
        .unwrap();
    let view = implicit_view_owner(&runtime, child);
    let renders = [view, child].map(|element| runtime.tree().render_id(element).unwrap());

    for wrapped in [true, false] {
        runtime
            .schedule_update(root, wrap_view(&descriptor, wrapped))
            .unwrap();
        let _ = frame(&mut runtime);
        assert_eq!(
            runtime
                .tree()
                .element_with_key(&Key::from("stable view child")),
            Some(child)
        );
        assert_eq!(implicit_view_owner(&runtime, child), view);
        assert_eq!(
            [view, child].map(|element| runtime.tree().render_id(element).unwrap()),
            renders
        );
        assert_eq!(scoped(&runtime, child), Some(SECONDARY));
        assert_eq!(runtime.tree().element_layout_size(child), Some(BOUNDS));
        let through_wrapper = runtime
            .tree()
            .with_element_context(view, |context| {
                context
                    .find_ancestor_widget(|ancestor| {
                        ancestor.key() == Some(&Key::from("external view wrapper"))
                    })
                    .is_some()
            })
            .unwrap();
        assert_eq!(through_wrapper, wrapped);
        runtime.tree().verify_invariants().unwrap();
    }
}

#[test]
fn wrapping_a_view_keeps_the_published_semantics_node_and_its_real_action() {
    use incular_semantics::SemanticAction;
    use incular_widgets::Semantics;
    use std::{cell::Cell, rc::Rc};

    let taps = Rc::new(Cell::new(0));
    let labelled = Widget::from(
        Semantics::new(SizedBox::new())
            .container(true)
            .label("Hello")
            .on_tap({
                let taps = taps.clone();
                move || taps.set(taps.get() + 1)
            }),
    )
    .with_key("semantic greeting");
    let descriptor = Widget::from(View::primary(labelled));
    let mut runtime = Runtime::new(wrap_view(&descriptor, false)).unwrap();
    runtime.tree_mut().set_semantics_enabled(true);
    let _ = frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let element = runtime
        .tree()
        .element_with_key(&Key::from("semantic greeting"))
        .unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    let semantics = runtime.tree().semantic_node_for_element(element).unwrap();
    // Flutter also keeps the same ID, but reserves a separate root node (0).
    assert_eq!(semantics.0.index(), 0);
    assert_eq!(runtime.tree().semantics().roots(), [semantics]);

    for (index, wrapped) in [false, true, false].into_iter().enumerate() {
        if index > 0 {
            runtime
                .schedule_update(root, wrap_view(&descriptor, wrapped))
                .unwrap();
            let _ = frame(&mut runtime);
        }
        let tree = runtime.tree();
        assert_eq!(
            tree.element_with_key(&Key::from("semantic greeting")),
            Some(element)
        );
        assert_eq!(tree.render_id(element), Some(render));
        assert_eq!(tree.semantic_node_for_element(element), Some(semantics));
        assert_eq!(
            tree.semantics().node(semantics).unwrap().label.as_deref(),
            Some("Hello")
        );
        assert!(runtime.dispatch_semantic_action(semantics, SemanticAction::Activate));
        assert_eq!(taps.get(), index + 1);
    }
}
