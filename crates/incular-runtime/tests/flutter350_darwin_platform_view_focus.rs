use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::Size;
use incular_platform::{
    PlatformEvent, PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand,
    PlatformViewFocusError, PlatformViewFocusOperation, PlatformViewHostEvent,
};
use incular_runtime::Runtime;
use incular_widgets::{AppKitView, Column, Focus, FocusNode, SizedBox, UiKitView, Widget};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn event(runtime: &mut Runtime, event: PlatformViewHostEvent) {
    let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(event));
}

fn run(platform: TargetPlatform, host_initiated: bool) {
    let sibling = FocusNode::new();
    let scene = |view: Option<Widget>| {
        let mut children: Vec<Widget> = Vec::new();
        if let Some(view) = view {
            children.push(SizedBox::new().width(200.).height(100.).child(view).into());
        }
        children.push(
            Focus::new(SizedBox::new().width(100.).height(20.))
                .node(sibling.clone())
                .into(),
        );
        Widget::from(Column::new(children))
    };
    let view = match platform {
        TargetPlatform::Ios => UiKitView::new("webview")
            .layout_direction(TextDirection::Ltr)
            .into(),
        TargetPlatform::MacOs => AppKitView::new("webview")
            .layout_direction(TextDirection::Ltr)
            .into(),
        _ => unreachable!(),
    };
    let mut runtime = Runtime::new(scene(Some(view))).unwrap();
    runtime.set_text_target_platform(platform);
    let errors = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    runtime.observe_platform_view_focus_error({
        let errors = errors.clone();
        move |reported| errors.borrow_mut().push(reported.clone())
    });
    frame(&mut runtime);
    let commands = runtime.take_platform_view_commands();
    let [
        PlatformViewCommand::Create {
            id,
            view_type,
            initial_layout: None,
            ..
        },
    ] = commands.as_slice()
    else {
        panic!("expected one layoutless Darwin creation: {commands:?}");
    };
    assert_eq!(view_type, "webview");
    let id = *id;
    assert!(
        runtime.tree().platform_view_placements()[0]
            .focus_node
            .is_none()
    );
    event(&mut runtime, PlatformViewHostEvent::Created(id));
    frame(&mut runtime);
    assert!(matches!(
        runtime.take_platform_view_commands().as_slice(),
        [PlatformViewCommand::Place { id: placed, visible: true, .. }] if *placed == id
    ));
    let focus = runtime.tree().platform_view_placements()[0]
        .focus_node
        .clone()
        .expect("Darwin view owns a focus node");
    assert!(!focus.has_focus());
    sibling.request_focus();
    frame(&mut runtime);
    assert!(sibling.has_primary_focus());
    assert!(!focus.has_focus());
    assert!(runtime.take_platform_view_commands().is_empty());

    if host_initiated {
        event(&mut runtime, PlatformViewHostEvent::Focused(id));
    } else {
        focus.request_focus();
    }
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    assert!(!sibling.has_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id }],
    );
    if platform == TargetPlatform::Ios && !host_initiated {
        let operation = PlatformViewFocusOperation::SetTextInputClient;
        let error = PlatformOperationError::with_context(
            PlatformOperationErrorKind::NativeFailure,
            "Channel failed",
        );
        event(
            &mut runtime,
            PlatformViewHostEvent::FocusFailed {
                id,
                operation,
                error: error.clone(),
            },
        );
        assert_eq!(
            *errors.borrow(),
            [PlatformViewFocusError {
                id,
                operation,
                error,
                context: "while setting the platform view client",
            }]
        );
        assert!(focus.has_primary_focus());
    }
    sibling.request_focus();
    frame(&mut runtime);
    assert!(sibling.has_primary_focus());
    assert!(!focus.has_focus());
    assert!(
        runtime.take_platform_view_commands().is_empty(),
        "Darwin does not send Android's clearFocus on a normal handoff",
    );
    focus.request_focus();
    frame(&mut runtime);
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id }],
    );

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(None)).unwrap();
    frame(&mut runtime);
    let removed = runtime.take_platform_view_commands();
    assert_eq!(
        removed
            .iter()
            .filter(|op| matches!(op, PlatformViewCommand::Dispose { .. }))
            .count(),
        1
    );
    assert!(removed.contains(&PlatformViewCommand::Dispose { id }));
    sibling.request_focus();
    frame(&mut runtime);
    assert!(sibling.has_primary_focus());
    focus.request_focus();
    event(&mut runtime, PlatformViewHostEvent::Focused(id));
    frame(&mut runtime);
    assert!(!focus.has_primary_focus());
    assert!(sibling.has_primary_focus());
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn uikit_mounted_focus_accepts_host_and_framework_requests() {
    run(TargetPlatform::Ios, true);
    run(TargetPlatform::Ios, false);
}

#[test]
fn appkit_mounted_focus_accepts_host_and_framework_requests() {
    run(TargetPlatform::MacOs, true);
    run(TargetPlatform::MacOs, false);
}

#[test]
fn replacing_the_uikit_factory_detaches_the_old_focus_node() {
    let view = |factory| -> Widget {
        UiKitView::new(factory)
            .layout_direction(TextDirection::Ltr)
            .into()
    };
    let mut runtime = Runtime::new(view("first")).unwrap();
    frame(&mut runtime);
    let first = runtime.take_platform_view_commands()[0].id();
    event(&mut runtime, PlatformViewHostEvent::Created(first));
    frame(&mut runtime);
    let original = runtime.tree().platform_view_placements()[0]
        .focus_node
        .clone()
        .unwrap();
    original.request_focus();
    frame(&mut runtime);
    assert!(original.has_primary_focus());
    let _ = runtime.take_platform_view_commands();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, view("replacement")).unwrap();
    frame(&mut runtime);
    assert!(!original.has_primary_focus());
    assert!(original.is_disposed());
    let commands = runtime.take_platform_view_commands();
    assert!(commands.contains(&PlatformViewCommand::Dispose { id: first }));
    let replacement = commands
        .iter()
        .find_map(|command| match command {
            PlatformViewCommand::Create {
                id,
                view_type,
                initial_layout: None,
                ..
            } if view_type == "replacement" => Some(*id),
            _ => None,
        })
        .unwrap();
    assert_ne!(replacement, first);
    assert!(
        runtime.tree().platform_view_placements()[0]
            .focus_node
            .is_none()
    );
    event(&mut runtime, PlatformViewHostEvent::Focused(first));
    original.request_focus();
    event(&mut runtime, PlatformViewHostEvent::Created(replacement));
    frame(&mut runtime);
    let fresh = runtime.tree().platform_view_placements()[0]
        .focus_node
        .clone()
        .unwrap();
    assert_ne!(fresh, original);
    assert!(!fresh.is_disposed());
    assert!(!fresh.has_focus());
    assert!(!original.has_focus());
}

fn disposes_owned_focus(platform: TargetPlatform) {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use std::{cell::RefCell, rc::Rc};

    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.library == "widgets" && event.class_name == "FocusNode" {
                events.borrow_mut().push((event.id, event.kind));
            }
        }
    });
    let view: Widget = match platform {
        TargetPlatform::Ios => UiKitView::new("webview")
            .layout_direction(TextDirection::Ltr)
            .into(),
        TargetPlatform::MacOs => AppKitView::new("webview")
            .layout_direction(TextDirection::Ltr)
            .into(),
        _ => unreachable!(),
    };
    let slot = |child| -> Widget { SizedBox::new().width(200.).height(100.).child(child).into() };
    let mut runtime = Runtime::new(slot(view)).unwrap();
    runtime.set_text_target_platform(platform);
    frame(&mut runtime);
    let id = runtime.take_platform_view_commands()[0].id();
    assert!(
        events.borrow().is_empty(),
        "no focus allocation before native creation"
    );
    event(&mut runtime, PlatformViewHostEvent::Created(id));
    frame(&mut runtime);
    let _ = runtime.take_platform_view_commands();
    let node = runtime.tree().platform_view_placements()[0]
        .focus_node
        .clone()
        .unwrap();
    let allocated = events.borrow().clone();
    if cfg!(debug_assertions) {
        assert!(matches!(
            allocated.as_slice(),
            [(_, ObjectEventKind::Created)]
        ));
    }
    assert!(node.can_request_focus());
    assert!(!node.is_disposed());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, slot(SizedBox::shrink().into()))
        .unwrap();
    frame(&mut runtime);

    if let [(identity, ObjectEventKind::Created)] = allocated.as_slice() {
        assert_eq!(
            events.borrow().as_slice(),
            [
                (*identity, ObjectEventKind::Created),
                (*identity, ObjectEventKind::Disposed),
            ],
            "disposal must be observable while a clone of the focus node is still held",
        );
    }
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id }]
    );
    assert!(runtime.tree().platform_view_placements().is_empty());
    assert!(node.is_disposed());
    assert!(!node.can_request_focus());
    node.set_enabled(true);
    node.request_focus();
    event(&mut runtime, PlatformViewHostEvent::Focused(id));
    frame(&mut runtime);
    assert!(!node.has_pending_focus_request() && !node.has_focus());
    assert!(runtime.take_platform_view_commands().is_empty());
    node.dispose();
    drop(node);
    if cfg!(debug_assertions) {
        assert_eq!(
            events.borrow().len(),
            2,
            "final clone drop must not dispose again"
        );
    }
}

#[test]
fn uikit_disposes_owned_focus_even_while_observed() {
    disposes_owned_focus(TargetPlatform::Ios);
}

#[test]
fn appkit_disposes_owned_focus_even_while_observed() {
    disposes_owned_focus(TargetPlatform::MacOs);
}

#[test]
fn an_application_owned_focus_node_survives_normal_widget_unmount() {
    let app_node = FocusNode::new();
    let scene = |show| -> Widget {
        let child = SizedBox::shrink();
        let child: Widget = if show {
            Focus::new(child).node(app_node.clone()).into()
        } else {
            child.into()
        };
        SizedBox::expand().child(child).into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    frame(&mut runtime);
    app_node.request_focus();
    frame(&mut runtime);
    assert!(app_node.has_primary_focus());

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(false)).unwrap();
    frame(&mut runtime);
    assert!(!app_node.has_focus());
    assert!(!app_node.is_disposed() && app_node.can_request_focus());

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    frame(&mut runtime);
    app_node.request_focus();
    frame(&mut runtime);
    assert!(app_node.has_primary_focus());
}
