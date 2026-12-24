//! Independent native window ownership, metrics, paint and input routing.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_accessibility::{MobileAccessibilityProjection, SemanticActionRequest};
use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowId, WindowMetrics, WindowOptions,
};
use incular_rendering::PaintCommand;
use incular_runtime::Application;
use incular_semantics::{SemanticAction, SemanticNodeId};
use incular_widgets::{GestureDetector, Semantics, Widget};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);
const MISSING: WindowId = WindowId::from_parts(200, 1);

fn tile(color: Color) -> Widget {
    Widget::box_(Size::new(100., 100.), color)
}

fn app(first: Widget, second: Widget) -> (Application, WindowId, WindowId) {
    let mut app = Application::new(move |_| first.clone()).unwrap();
    let root = app.primary_window();
    let aux = app
        .open_window(WindowOptions::default(), second)
        .unwrap()
        .id();
    (app, root, aux)
}

fn metrics(app: &mut Application, id: WindowId, width: u32, height: u32, ratio: f64) {
    app.handle_window_event(WindowEvent::platform(
        id,
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(width, height), ratio)),
    ));
}

fn frame(app: &mut Application, id: WindowId) -> incular_rendering::DisplayList {
    let size = app.window_diagnostics(id).unwrap().logical_size;
    app.run_window_frame_at(id, Constraints::tight(size), Instant::now())
        .unwrap()
        .unwrap()
        .0
}

#[test]
fn registering_and_closing_views_changes_the_live_inventory_and_its_metrics() {
    let (mut app, first, second) = app(tile(RED), tile(BLUE));
    assert_eq!(app.active_window_ids(), [first, second]);
    metrics(&mut app, first, 400, 600, 2.5);
    let configured = app.window_diagnostics(first).unwrap();
    assert_eq!(configured.scale_factor, 2.5);
    assert_eq!(configured.logical_size, Size::new(160., 240.));

    assert!(app.close_window(second));
    assert_eq!(app.active_window_ids(), [first]);
    assert!(app.close_window(first));
    assert!(app.active_window_ids().is_empty());
}

#[test]
fn stale_or_unknown_view_ids_cannot_close_live_views() {
    let (mut app, first, second) = app(tile(RED), tile(BLUE));
    assert!(!app.close_window(MISSING));
    assert!(app.close_window(second));
    assert!(!app.close_window(second));
    let replacement = app
        .open_window(WindowOptions::default(), tile(BLUE))
        .unwrap()
        .id();
    assert_eq!(replacement.index(), second.index());
    assert_ne!(replacement.generation(), second.generation());
    assert!(!app.close_window(second));
    assert_eq!(app.active_window_ids(), [first, replacement]);
}

#[test]
fn host_metric_changes_reconfigure_only_the_target_view() {
    let (mut app, first, second) = app(tile(RED), tile(BLUE));
    metrics(&mut app, first, 400, 600, 2.5);
    metrics(&mut app, second, 420, 240, 2.);
    let original = app.window_diagnostics(first).unwrap();
    let untouched = app.window_diagnostics(second).unwrap();
    assert_eq!(original.logical_size, Size::new(160., 240.));

    metrics(&mut app, first, 300, 300, 3.);
    let updated = app.window_diagnostics(first).unwrap();
    assert_eq!(updated.scale_factor, 3.);
    assert_eq!(updated.logical_size, Size::new(100., 100.));
    assert_eq!(updated.surface_generation, original.surface_generation + 1);
    let paint = frame(&mut app, first);
    assert!(paint.expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::Rect { rect, color: RED } if rect.size == Size::new(100., 100.))
    }));
    let untouched_after = app.window_diagnostics(second).unwrap();
    assert_eq!(untouched.scale_factor, untouched_after.scale_factor);
    assert_eq!(untouched.logical_size, untouched_after.logical_size);
    assert_eq!(
        untouched.surface_generation,
        untouched_after.surface_generation
    );
}

fn first_semantic_node(app: &mut Application, view: WindowId, label: &str) -> SemanticNodeId {
    app.set_semantics_enabled(view, true);
    frame(app, view);
    app.sync_semantics_projection(view, &mut MobileAccessibilityProjection::new())
        .unwrap()
        .nodes
        .into_iter()
        .find(|node| node.semantic.label.as_deref() == Some(label))
        .expect("published semantic node")
        .semantic
        .id
}

#[test]
fn semantic_copy_and_tap_route_to_the_addressed_view_only() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let first: Widget = Semantics::new(tile(RED))
        .label("copy target")
        .container(true)
        .on_copy({
            let seen = seen.clone();
            move || seen.borrow_mut().push("copy")
        })
        .into();
    let second: Widget = Semantics::new(tile(BLUE))
        .label("tap target")
        .container(true)
        .on_tap({
            let seen = seen.clone();
            move || seen.borrow_mut().push("tap")
        })
        .into();
    let (mut app, first, second) = app(first, second);
    let copy = first_semantic_node(&mut app, first, "copy target");
    let tap = first_semantic_node(&mut app, second, "tap target");

    assert!(app.dispatch_accessibility_action(
        first,
        SemanticActionRequest {
            node: copy,
            action: SemanticAction::Copy
        }
    ));
    assert_eq!(*seen.borrow(), ["copy"]);
    assert!(app.dispatch_accessibility_action(
        second,
        SemanticActionRequest {
            node: tap,
            action: SemanticAction::Activate
        }
    ));
    assert_eq!(*seen.borrow(), ["copy", "tap"]);
    assert!(!app.dispatch_accessibility_action(
        MISSING,
        SemanticActionRequest {
            node: tap,
            action: SemanticAction::Activate
        }
    ));
    assert_eq!(*seen.borrow(), ["copy", "tap"]);
}

#[test]
fn frames_are_composited_for_live_window_roots_but_not_after_removal() {
    let (mut app, first, second) = app(tile(RED), tile(BLUE));
    assert_eq!(app.window_diagnostics(first).unwrap().presented_frames, 0);
    assert_eq!(app.window_diagnostics(second).unwrap().presented_frames, 0);
    let mut scenes = Vec::new();
    for round in 0..3 {
        for id in app.active_window_ids() {
            let paint = frame(&mut app, id);
            let expected = if id == first { RED } else { BLUE };
            assert!(paint.expanded().commands().iter().any(
                |command| matches!(command, PaintCommand::Rect { color, .. } if *color == expected)
            ));
            app.note_presented(id, true);
            scenes.push(id);
        }
        match round {
            0 => assert!(app.close_window(first)),
            1 => assert!(app.close_window(second)),
            _ => {}
        }
    }
    assert_eq!(scenes, [first, second, second]);
}

#[test]
fn identical_pointer_positions_hit_only_the_view_identified_in_the_input_packet() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let detector = |name, color| {
        let seen = seen.clone();
        Widget::from(GestureDetector::new(tile(color)).on_tap(move || seen.borrow_mut().push(name)))
    };
    let (mut app, first, second) = app(detector("first", RED), detector("second", BLUE));
    frame(&mut app, first);
    frame(&mut app, second);

    let now = Instant::now();
    for (n, (id, expected)) in [
        (first, &["first"][..]),
        (second, &["first", "second"][..]),
        (MISSING, &["first", "second"][..]),
    ]
    .into_iter()
    .enumerate()
    {
        for (offset, phase) in [PointerPhase::Down, PointerPhase::Up]
            .into_iter()
            .enumerate()
        {
            app.handle_window_event(WindowEvent::platform(
                id,
                PlatformEvent::InputAt {
                    input: InputEvent::PointerWithId {
                        pointer: 7,
                        phase,
                        position: Offset::new(20., 25.),
                    },
                    time: now + Duration::from_millis(100 * n as u64 + offset as u64),
                    embedder_id: 0,
                },
            ));
        }
        assert_eq!(&seen.borrow()[..], expected);
    }
}

#[test]
fn a_view_from_another_application_cannot_resize_or_close_the_matching_slot() {
    let (mut local, local_first, local_second) = app(tile(RED), tile(BLUE));
    let (mut foreign, foreign_first, foreign_second) = app(tile(BLUE), tile(RED));
    assert_eq!(local_first.index(), foreign_first.index());
    assert_eq!(local_second.index(), foreign_second.index());
    assert_eq!(local.active_window_ids(), [local_first, local_second]);

    let before = local.window_diagnostics(local_second).unwrap();
    metrics(&mut local, foreign_second, 1440, 900, 2.);
    let unchanged = local.window_diagnostics(local_second).unwrap();
    assert_eq!(unchanged.surface_generation, before.surface_generation);
    assert_eq!(unchanged.logical_size, before.logical_size);
    assert!(!local.close_window(foreign_second));
    assert!(!foreign.close_window(local_first));
    assert_eq!(local.active_window_ids(), [local_first, local_second]);
    assert_eq!(foreign.active_window_ids(), [foreign_first, foreign_second]);

    assert!(local.close_window(local_second));
    let replacement = local
        .open_window(WindowOptions::default(), tile(BLUE))
        .unwrap()
        .id();
    assert_eq!(replacement.index(), foreign_second.index());
    assert_ne!(replacement, foreign_second);
    assert_ne!(replacement, local_second);
    assert!(!local.close_window(foreign_second));
    assert!(!local.close_window(local_second));
    assert_eq!(local.active_window_ids(), [local_first, replacement]);
}

#[test]
fn a_tap_can_replace_the_application_root_without_reopening_the_window() {
    use incular_config::TextDirection;
    use incular_runtime::Signal;
    use incular_widgets::{Center, Directionality, Text};

    let done = Signal::new(false);
    let mut app = Application::new({
        let done = done.clone();
        move |_| {
            if done.get() {
                Center::new(Text::new("Done").text_direction(TextDirection::Ltr)).into()
            } else {
                let activate = done.clone();
                Directionality::new(
                    TextDirection::Ltr,
                    GestureDetector::new(Text::new("GO")).on_tap(move || {
                        let _ = activate.set(true);
                    }),
                )
                .into()
            }
        }
    })
    .unwrap();
    let window = app.primary_window();
    metrics(&mut app, window, 800, 600, 1.);
    app.set_semantics_enabled(window, true);
    let mut projection = MobileAccessibilityProjection::new();
    let _ = frame(&mut app, window);
    let first = app
        .sync_semantics_projection(window, &mut projection)
        .unwrap();
    let go = first
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("GO"))
        .expect("mounted trigger");
    let position = go.semantic.bounds.origin
        + Offset::new(
            go.semantic.bounds.size.width / 2.,
            go.semantic.bounds.size.height / 2.,
        );
    let _ = app.take_native_window_commands();

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        app.handle_window_event(WindowEvent::platform(
            window,
            PlatformEvent::Input(InputEvent::Pointer { position, phase }),
        ));
    }
    assert!(done.get());
    let _ = frame(&mut app, window);
    let update = app
        .sync_semantics_projection(window, &mut projection)
        .unwrap();
    assert!(update.removed.contains(&go.native_id));
    let finished = update
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("Done"))
        .expect("replacement text");
    let bounds = finished.semantic.bounds;
    assert_eq!(bounds.origin.x + bounds.size.width / 2., 400.);
    assert_eq!(bounds.origin.y + bounds.size.height / 2., 300.);
    assert_eq!(app.active_window_ids(), [window]);
    assert!(app.take_native_window_commands().is_empty());
}

#[test]
fn native_startup_mounts_immediately_but_only_paints_when_the_first_warm_up_runs() {
    use std::cell::Cell;

    use incular_config::TextDirection;
    use incular_widgets::Text;

    let root_builds = Rc::new(Cell::new(0));
    let mut app = Application::new({
        let root_builds = root_builds.clone();
        move |_| {
            root_builds.set(root_builds.get() + 1);
            Text::new("test").text_direction(TextDirection::Ltr).into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    let before = app.window_diagnostics(window).unwrap();
    assert_eq!(root_builds.get(), 1);
    assert!(before.elements > 0 && before.render_objects > 0);
    assert_eq!(before.presented_frames, 0);

    app.set_semantics_enabled(window, true);
    assert!(app.schedule_window_warm_up_frame(window));
    assert!(!app.schedule_window_warm_up_frame(window));
    let first_paint = frame(&mut app, window);
    assert!(first_paint.expanded().commands().iter().any(|paint| {
        matches!(paint, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty())
    }));
    let projection = app
        .sync_semantics_projection(window, &mut MobileAccessibilityProjection::new())
        .unwrap();
    assert!(
        projection
            .nodes
            .iter()
            .any(|node| node.semantic.label.as_deref() == Some("test"))
    );
    assert_eq!(root_builds.get(), 1);
    assert_eq!(app.window_diagnostics(window).unwrap().presented_frames, 0);
}

#[test]
fn stale_native_editing_requests_do_not_modify_an_unfocused_editor() {
    use incular_platform::WindowLifecycle;
    use incular_semantics::{Role, SemanticActionKind};
    use incular_text::TextEditingController;
    use incular_widgets::{Column, Directionality, EditableText, FocusNode, TextDirection};

    let first = TextEditingController::with_text("first");
    let second = TextEditingController::with_text("second");
    let (first_focus, second_focus) = (FocusNode::new(), FocusNode::new());
    let custom_calls = Rc::new(RefCell::new(Vec::new()));
    let scene: Widget = Directionality::new(
        TextDirection::Ltr,
        Column::new([
            Widget::from(EditableText::new(first.clone()).focus_node(first_focus.clone())),
            Widget::from(
                EditableText::new(second.clone())
                    .focus_node(second_focus.clone())
                    .read_only(true),
            ),
            Widget::from(
                Semantics::new(tile(RED))
                    .label("custom edit handler")
                    .container(true)
                    .on_set_text({
                        let custom_calls = custom_calls.clone();
                        move |text| custom_calls.borrow_mut().push(text)
                    }),
            ),
        ]),
    )
    .into();
    let mut app = Application::new(move |_| scene.clone()).unwrap();
    let view = app.primary_window();
    app.handle_window_event(WindowEvent::lifecycle(view, WindowLifecycle::Focused));
    app.set_semantics_enabled(view, true);
    frame(&mut app, view);

    let mut projection = MobileAccessibilityProjection::new();
    let nodes = app
        .sync_semantics_projection(view, &mut projection)
        .unwrap();
    let find = |value: &str| {
        let node = nodes
            .nodes
            .iter()
            .find(|node| {
                node.semantic.role == Role::TextField
                    && node.semantic.value.as_deref() == Some(value)
            })
            .unwrap();
        assert!(!node.semantic.actions.contains(&SemanticActionKind::SetText));
        assert!(
            !node
                .semantic
                .actions
                .contains(&SemanticActionKind::SetSelection)
        );
        node.semantic.id
    };
    let (first_node, second_node) = (find("first"), find("second"));
    let dispatch = |app: &mut Application, node, action| {
        app.dispatch_accessibility_action(view, SemanticActionRequest { node, action })
    };
    let change_text = || SemanticAction::SetText("changed".into());
    let select_range = || SemanticAction::SetSelection { base: 1, extent: 3 };

    assert!(!dispatch(&mut app, first_node, change_text()));
    assert!(!dispatch(&mut app, first_node, select_range()));
    assert_eq!(first.text(), "first");
    let explicit = nodes
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("custom edit handler"))
        .unwrap()
        .semantic
        .id;
    assert!(dispatch(&mut app, explicit, change_text()));
    assert_eq!(*custom_calls.borrow(), ["changed"]);
    assert!(!first_focus.has_primary_focus());
    assert!(!second_focus.has_primary_focus());

    assert!(dispatch(&mut app, first_node, SemanticAction::Focus));
    assert!(first_focus.has_primary_focus());
    frame(&mut app, view);
    assert!(dispatch(&mut app, first_node, change_text()));
    assert!(dispatch(&mut app, first_node, select_range()));
    assert_eq!(first.text(), "changed");
    assert_eq!((first.selection().base, first.selection().extent), (1, 3));

    assert!(dispatch(&mut app, second_node, SemanticAction::Focus));
    assert!(second_focus.has_primary_focus());
    assert!(!first_focus.has_primary_focus());
    let blurred = first.value();
    // A host can act on the old announcement before another frame publishes.
    assert!(!dispatch(
        &mut app,
        first_node,
        SemanticAction::SetText("stale".into())
    ));
    assert!(!dispatch(
        &mut app,
        first_node,
        SemanticAction::SetSelection { base: 0, extent: 2 }
    ));
    assert_eq!(first.value(), blurred);

    frame(&mut app, view);
    assert!(!dispatch(&mut app, second_node, change_text()));
    assert!(dispatch(&mut app, second_node, select_range()));
    assert_eq!(second.text(), "second");
    assert_eq!((second.selection().base, second.selection().extent), (1, 3));
}

#[test]
fn merged_live_editor_publishes_its_field_role_value_and_native_editing_actions() {
    use incular_platform::WindowLifecycle;
    use incular_semantics::{Role, SemanticActionKind};
    use incular_text::TextEditingController;
    use incular_widgets::{
        Column, Directionality, EditableText, Focus, FocusNode, MergeSemantics, SizedBox,
        TextDirection,
    };

    let controller = TextEditingController::with_text("hello");
    let (editor_focus, outside_focus) = (FocusNode::new(), FocusNode::new());
    let scene: Widget = Directionality::new(
        TextDirection::Ltr,
        Column::new([
            Widget::from(MergeSemantics::new(Column::new([
                Widget::from(Semantics::new(SizedBox::new().height(20.)).label("quantity")),
                Widget::from(
                    EditableText::new(controller.clone())
                        .focus_node(editor_focus.clone())
                        .autofocus(true),
                ),
            ]))),
            Widget::from(Focus::new(SizedBox::new().height(20.)).node(outside_focus.clone())),
        ]),
    )
    .into();
    let mut app = Application::new(move |_| scene.clone()).unwrap();
    let view = app.primary_window();
    app.handle_window_event(WindowEvent::lifecycle(view, WindowLifecycle::Focused));

    let group = first_semantic_node(&mut app, view, "quantity");
    let snapshot = |app: &mut Application| {
        let mut projection = MobileAccessibilityProjection::new();
        app.sync_semantics_projection(view, &mut projection)
            .unwrap()
            .nodes
            .into_iter()
            .find(|node| node.semantic.id == group)
            .unwrap()
            .semantic
    };
    let data = snapshot(&mut app);
    assert!(editor_focus.has_primary_focus());
    assert_eq!(data.role, Role::TextField);
    assert!(data.state.focused && data.state.editable);
    assert_eq!(data.value.as_deref(), Some("hello"));
    assert!(data.actions.contains(&SemanticActionKind::SetText));
    assert!(data.actions.contains(&SemanticActionKind::SetSelection));

    let dispatch = |app: &mut Application, action| {
        app.dispatch_accessibility_action(
            view,
            SemanticActionRequest {
                node: group,
                action,
            },
        )
    };
    assert!(dispatch(
        &mut app,
        SemanticAction::SetText("changed".into())
    ));
    assert!(dispatch(
        &mut app,
        SemanticAction::SetSelection { base: 1, extent: 4 }
    ));
    assert_eq!(controller.text(), "changed");
    frame(&mut app, view);
    let updated = snapshot(&mut app);
    assert_eq!(updated.value.as_deref(), Some("changed"));
    assert_eq!(
        updated
            .state
            .selection
            .map(|selection| (selection.base, selection.extent)),
        Some((1, 4))
    );
    assert_eq!(controller.text(), "changed");

    assert!(dispatch(
        &mut app,
        SemanticAction::MoveCursorForwardByCharacter {
            extend_selection: true
        }
    ));
    frame(&mut app, view);
    assert_eq!(
        snapshot(&mut app)
            .state
            .selection
            .map(|selection| (selection.base, selection.extent)),
        Some((1, 5))
    );

    outside_focus.request_focus();
    frame(&mut app, view);
    assert!(outside_focus.has_primary_focus());
    let blurred = snapshot(&mut app);
    assert!(!blurred.actions.contains(&SemanticActionKind::SetText));
    assert!(!dispatch(&mut app, SemanticAction::SetText("stale".into())));
    assert_eq!(controller.text(), "changed");
    controller.set_text("model update");
    frame(&mut app, view);
    assert_eq!(snapshot(&mut app).value.as_deref(), Some("model update"));
}

#[test]
fn read_only_hit_tests_use_the_requested_view_and_reject_stale_owners() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let interactive = |size: Size, color, tag| {
        Widget::from(GestureDetector::new(Widget::box_(size, color)).on_tap({
            let seen = seen.clone();
            move || seen.borrow_mut().push(tag)
        }))
    };
    let first_widget = interactive(Size::new(100., 100.), RED, "first");
    let second_widget = interactive(Size::new(200., 100.), BLUE, "second");
    let (mut app, first, second) = app(first_widget, second_widget.clone());
    metrics(&mut app, first, 100, 100, 1.);
    metrics(&mut app, second, 200, 100, 1.);
    frame(&mut app, first);
    frame(&mut app, second);
    for window in [first, second] {
        assert!(
            app.hit_test_in_view(window, Offset::ZERO)
                .unwrap()
                .target()
                .is_some()
        );
    }
    let overlap_control = Offset::new(130., 40.);
    assert!(
        app.hit_test_in_view(first, overlap_control)
            .unwrap()
            .target()
            .is_none()
    );
    assert!(
        app.hit_test_in_view(second, overlap_control)
            .unwrap()
            .target()
            .is_some()
    );
    assert!(app.hit_test_in_view(MISSING, Offset::ZERO).is_none());
    let foreign = Application::new(|_| tile(RED)).unwrap();
    assert!(
        app.hit_test_in_view(foreign.primary_window(), Offset::ZERO)
            .is_none()
    );
    assert!(app.close_window(second));
    let replacement = app
        .open_window(WindowOptions::default(), second_widget)
        .unwrap()
        .id();
    assert_eq!(replacement.index(), second.index());
    assert_ne!(replacement, second);
    metrics(&mut app, replacement, 200, 100, 1.);
    frame(&mut app, replacement);
    assert!(app.hit_test_in_view(second, overlap_control).is_none());
    assert!(
        app.hit_test_in_view(replacement, overlap_control)
            .unwrap()
            .target()
            .is_some()
    );
    assert!(
        seen.borrow().is_empty(),
        "a hit query must not deliver a tap"
    );
}
