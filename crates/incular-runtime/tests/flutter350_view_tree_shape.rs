//! Pinned Flutter tree_shape_test.dart: explicit views versus a native tree host.

use incular_config::Constraints;
use std::{cell::RefCell, rc::Rc};

use incular_core::{Color, FlutterError, Size};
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
        list.expanded().commands().iter().any(|operation| matches!(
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

/// Runs `body` and returns the framework errors it reported.
fn reported(body: impl FnOnce()) -> Vec<String> {
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        body,
    );
    reports.take()
}

fn assert_nested_view_rejected(reports: &[String]) {
    let [report] = reports else {
        panic!("expected one framework error, got {reports:?}");
    };
    assert!(report.contains("cannot maintain an independent render tree at its current location."));
}

#[test]
fn a_view_cannot_be_a_child_of_a_render_widget_or_of_an_anchor() {
    let nested = || View::new(SECONDARY, named_box("nested"));
    for child in [
        Widget::from(Center::new(nested())),
        ViewAnchor::new(nested()).into_widget(),
    ] {
        let reports = reported(|| {
            let mut runtime = Runtime::new(View::primary(child).into()).unwrap();
            let _ = frame(&mut runtime);
            assert_eq!(
                runtime.tree().element_with_key(&Key::from("nested")),
                None,
                "the rejected view mounts none of its content"
            );
        });
        assert_nested_view_rejected(&reports);
    }
}

#[test]
fn a_global_key_cannot_move_a_view_below_another_view() {
    let key = GlobalKey::new();
    let secondary = Widget::from(View::new(SECONDARY, named_box("content"))).with_key(key);
    let mut runtime = Runtime::new(host(secondary.clone())).unwrap();
    let before = reported(|| paint_is_live(&frame(&mut runtime)));
    assert!(before.is_empty(), "{before:?}");
    let root = runtime.tree().root().unwrap();
    let content = Key::from("content");

    let moved = host(View::primary(secondary.clone()));
    let reports = reported(|| {
        runtime.schedule_update(root, moved).unwrap();
        let _ = frame(&mut runtime);
    });
    assert_nested_view_rejected(&reports);
    assert_eq!(runtime.tree().element_with_key(&content), None);

    // The same view is valid again at the root.
    let after = reported(|| {
        runtime.schedule_update(root, host(secondary)).unwrap();
        paint_is_live(&frame(&mut runtime));
    });
    assert!(after.is_empty(), "{after:?}");
    let content = runtime.tree().element_with_key(&content).unwrap();
    assert_eq!(scoped(&runtime, content), Some(SECONDARY));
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

#[test]
fn moving_the_anchored_view_to_the_root_keeps_its_content_visible_once() {
    use incular_core::time::Instant;
    use incular_platform::WindowOperation;
    use incular_runtime::{Application, NativeWindowCommand, Signal};

    let root_is_view = Signal::new(false);
    let view = View::new(SECONDARY, named_box("promoted view"));
    let mut app = Application::new({
        let root_is_view = root_is_view.clone();
        let view = view.clone();
        move |_| -> Widget {
            if root_is_view.get() {
                view.clone().into()
            } else {
                View::primary(ViewAnchor::with_view(
                    view.clone(),
                    Widget::from(ColoredBox::empty(Color::BLACK)).with_key("old body"),
                ))
                .into()
            }
        }
    })
    .unwrap();
    let root = app.primary_window();
    let layout = Constraints::tight(BOUNDS);
    let _ = app.take_native_window_commands();
    let (initial, _) = app
        .run_window_frame_at(root, layout, Instant::now())
        .unwrap()
        .unwrap();
    assert!(!initial.expanded().commands().iter().any(|operation| matches!(
        operation, PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. }
        if *color == SAMPLE
    )));
    let side_windows = app.auxiliary_window_ids(root);
    let [auxiliary] = side_windows.as_slice() else {
        panic!("the view starts as the anchor's single auxiliary surface");
    };
    let auxiliary = *auxiliary;
    let (side, _) = app
        .run_window_frame_at(auxiliary, layout, Instant::now())
        .unwrap()
        .unwrap();
    paint_is_live(&side);
    let _ = app.take_native_window_commands();

    root_is_view.set(true);
    let (promoted, _) = app
        .run_window_frame_at(root, layout, Instant::now())
        .unwrap()
        .unwrap();
    paint_is_live(&promoted);
    assert_eq!(promoted.expanded().commands().iter().filter(|operation| matches!(
        operation, PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. }
        if *color == SAMPLE
    )).count(), 1);
    assert!(!promoted.expanded().commands().iter().any(|operation| matches!(
        operation, PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. }
        if *color == Color::BLACK
    )));
    let commands = app.take_native_window_commands();
    assert_eq!(app.active_window_ids(), [root]);
    assert!(app.auxiliary_window_ids(root).is_empty());
    assert_eq!(
        commands.iter().filter(|event| matches!(
            event, NativeWindowCommand::Operate(command)
            if command.window_id == auxiliary && matches!(command.operation, WindowOperation::Close)
        )).count(),
        1
    );
    assert!(
        !commands
            .iter()
            .any(|event| matches!(event, NativeWindowCommand::Create { .. }))
    );
}

fn move_anchor_and_leaf_in_one_update(leaf_before_anchors: bool) {
    use incular_core::time::Instant;
    use incular_runtime::{Application, NativeWindowCommand, Signal};
    use incular_widgets::Column;
    use std::{cell::Cell, rc::Rc};

    let moved = Signal::new(false);
    let identity = View::new(SECONDARY, SizedBox::new()).controller();
    let leaf_mounts = Rc::new(Cell::new(0));
    let leaf = Widget::with_mounted_value(
        {
            let leaf_mounts = leaf_mounts.clone();
            move || leaf_mounts.set(leaf_mounts.get() + 1)
        },
        |_, _| named_box("transferring leaf"),
    )
    .with_key(GlobalKey::new());
    let mut app = Application::new({
        let moved = moved.clone();
        move |_| {
            let moved = moved.get();
            let slot = |key, content| Widget::from(SizedBox::new().child(content)).with_key(key);
            let anchor = |key, present, show_leaf| {
                let body = SizedBox::new();
                let anchor = if present {
                    let content = if show_leaf {
                        leaf.clone()
                    } else {
                        SizedBox::new().into()
                    };
                    ViewAnchor::with_view(View::with_controller(identity.clone(), content), body)
                } else {
                    ViewAnchor::new(body)
                };
                Widget::from(anchor).with_key(key)
            };
            let body_slot = |before| {
                if moved && before == leaf_before_anchors {
                    leaf.clone()
                } else {
                    SizedBox::new().into()
                }
            };
            Column::new([
                slot("before", body_slot(true)),
                anchor("source anchor", !moved, true),
                anchor("destination anchor", moved, false),
                slot("after", body_slot(false)),
            ])
            .into()
        }
    })
    .unwrap();
    let parent = app.primary_window();
    let layout = Constraints::tight(BOUNDS);
    let painted = |app: &mut Application, window| {
        app.run_window_frame_at(window, layout, Instant::now())
            .unwrap().unwrap().0
            .expanded().commands().iter().any(|op| {
                matches!(op, PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. }
                    if *color == SAMPLE)
            })
    };
    let _ = app.take_native_window_commands();
    assert!(!painted(&mut app, parent));
    let side = app.auxiliary_window_ids(parent)[0];
    assert!(painted(&mut app, side));
    let _ = app.take_native_window_commands();
    assert_eq!(leaf_mounts.get(), 1);

    for (value, expected_mounts) in [(true, 2), (false, 3)] {
        moved.set(value);
        assert_eq!(painted(&mut app, parent), value);
        let commands = app.take_native_window_commands();
        assert_eq!(
            app.auxiliary_window_ids(parent),
            [side],
            "moving the anchor must not lose its view"
        );
        assert!(!commands.iter().any(|command| {
            matches!(command, NativeWindowCommand::Create { .. })
                || matches!(command, NativeWindowCommand::Operate(operation)
                    if matches!(operation.operation, incular_platform::WindowOperation::Close))
        }));
        assert_eq!(painted(&mut app, side), !value);
        assert_eq!(
            leaf_mounts.get(),
            expected_mounts,
            "separate window trees still remount the leaf"
        );
    }
}

#[test]
fn moving_an_anchor_and_reparenting_its_leaf_before_the_views() {
    move_anchor_and_leaf_in_one_update(true);
}

#[test]
fn moving_an_anchor_and_reparenting_its_leaf_after_the_views() {
    move_anchor_and_leaf_in_one_update(false);
}

#[test]
fn a_global_key_from_a_closing_side_view_remounts_in_the_parent_tree() {
    use incular_core::time::Instant;
    use incular_runtime::{Application, Signal};
    use std::{cell::Cell, rc::Rc};

    struct Live(Rc<Cell<usize>>);
    impl Drop for Live {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    let inline = Signal::new(false);
    let starts = Rc::new(Cell::new(0));
    let live = Rc::new(Cell::new(0));
    let leaf = Widget::with_mounted_value(
        {
            let starts = starts.clone();
            let live = live.clone();
            move || {
                starts.set(starts.get() + 1);
                live.set(live.get() + 1);
                Live(live.clone())
            }
        },
        |_, _| named_box("keyed paint"),
    )
    .with_key(GlobalKey::new());
    let view = View::new(SECONDARY, leaf.clone());
    let mut app = Application::new({
        let inline = inline.clone();
        move |_| {
            let anchor = if inline.get() {
                ViewAnchor::new(ColoredBox::new(Color::BLACK, leaf.clone()))
            } else {
                ViewAnchor::with_view(view.clone(), ColoredBox::empty(Color::BLACK))
            };
            ColoredBox::new(Color::WHITE, anchor).into()
        }
    })
    .unwrap();
    let parent = app.primary_window();
    let layout = Constraints::tight(BOUNDS);
    let _ = app.take_native_window_commands();
    let _ = app
        .run_window_frame_at(parent, layout, Instant::now())
        .unwrap()
        .unwrap();
    let side = app.auxiliary_window_ids(parent)[0];
    let _ = app.take_native_window_commands();
    let (original, _) = app
        .run_window_frame_at(side, layout, Instant::now())
        .unwrap()
        .unwrap();
    paint_is_live(&original);
    assert_eq!((starts.get(), live.get()), (1, 1));

    inline.set(true);
    let (destination, _) = app
        .run_window_frame_at(parent, layout, Instant::now())
        .unwrap()
        .unwrap();
    paint_is_live(&destination);
    let _ = app.take_native_window_commands();
    assert!(
        app.run_window_frame_at(side, layout, Instant::now())
            .unwrap()
            .is_none()
    );
    assert_eq!(app.active_window_ids(), [parent]);
    assert_eq!(
        (starts.get(), live.get()),
        (2, 1),
        "the source dropped and its destination mounted once"
    );
}

#[test]
fn one_application_entry_point_presents_bare_and_explicit_view_roots() {
    use incular_core::time::Instant;
    use incular_runtime::Application;

    for explicit in [false, true] {
        let color = Widget::from(ColoredBox::empty(SAMPLE)).with_key("owned paint");
        let root = if explicit {
            View::new(SECONDARY, color).into()
        } else {
            color
        };
        let mut app = Application::new(move |_| root.clone()).unwrap();
        let primary = app.primary_window();
        assert_eq!(app.active_window_ids(), [primary]);
        let (list, _) = app
            .run_window_frame_at(primary, Constraints::tight(BOUNDS), Instant::now())
            .unwrap()
            .unwrap();
        paint_is_live(&list);

        let runtime = app.into_runtime();
        let tree = runtime.tree();
        let child = tree.element_with_key(&"owned paint".into()).unwrap();
        let mut ancestor = child;
        while let Some(parent) = tree.parent(ancestor) {
            ancestor = parent;
        }
        assert_eq!(Some(ancestor), tree.root());
        assert_eq!(tree.element_layout_size(child), Some(BOUNDS));
        if explicit {
            assert_eq!(scoped(&runtime, child), Some(SECONDARY));
        }
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn manually_adopting_the_attached_native_root_does_not_remount_its_child() {
    use incular_core::time::Instant;
    use incular_runtime::Application;
    use std::{cell::Cell, rc::Rc};

    let mounted = Rc::new(Cell::new(0));
    let observed = Widget::with_mounted_value(
        {
            let mounted = mounted.clone();
            move || mounted.set(mounted.get() + 1)
        },
        |_, _| Widget::from(ColoredBox::empty(SAMPLE)).with_key("adopted paint"),
    );
    let mut runtime = Runtime::new(View::new(SECONDARY, observed).into()).unwrap();
    paint_is_live(&frame(&mut runtime));
    let key = "adopted paint".into();
    let root = runtime.tree().root();
    let child = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(child);
    assert_eq!(mounted.get(), 1);

    let mut app = Application::from_runtime(runtime, |_| {});
    let primary = app.primary_window();
    let (list, _) = app
        .run_window_frame_at(primary, Constraints::tight(BOUNDS), Instant::now())
        .unwrap()
        .unwrap();
    paint_is_live(&list);
    let runtime = app.into_runtime();
    assert_eq!(mounted.get(), 1);
    assert_eq!(runtime.tree().root(), root);
    assert_eq!(runtime.tree().element_with_key(&key), Some(child));
    assert_eq!(runtime.tree().render_id(child), render);
    assert_eq!(scoped(&runtime, child), Some(SECONDARY));
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn a_bare_offscreen_root_paints_without_an_implicit_view_then_accepts_an_explicit_one() {
    let key = GlobalKey::new();
    let leaf = named_box(key);
    let mut runtime = Runtime::new(host(leaf.clone())).unwrap();
    paint_is_live(&frame(&mut runtime));
    let root = runtime.tree().root().unwrap();
    let element = runtime.tree().element_with_key(&key.into()).unwrap();
    let render = runtime.tree().render_id(element);
    assert_eq!(scoped(&runtime, element), None);
    assert_eq!(runtime.tree().element_layout_size(element), Some(BOUNDS));

    runtime
        .schedule_update(root, host(View::new(SECONDARY, leaf)))
        .unwrap();
    paint_is_live(&frame(&mut runtime));
    assert_eq!(scoped(&runtime, element), Some(SECONDARY));
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(element));
    assert_eq!(runtime.tree().render_id(element), render);
    runtime.tree().verify_invariants().unwrap();
}
