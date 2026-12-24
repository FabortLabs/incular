use std::collections::HashMap;

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_platform::{
    PlatformEvent, PlatformViewCommand, PlatformViewHostEvent, PlatformViewId,
    message_codecs::StringCodec,
};
use incular_runtime::Runtime;
use incular_widgets::{AppKitView, Center, SizedBox, UiKitView, Widget, internal::GlobalKey};

const VIEW_SIZE: Size = Size {
    width: 200.,
    height: 100.,
};
const ROOT_SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(target: TargetPlatform, view_type: Option<&str>, params: &[u8], key: GlobalKey) -> Widget {
    let mut child = SizedBox::from_size(VIEW_SIZE);
    if let Some(view_type) = view_type {
        let view = match target {
            TargetPlatform::Ios => Widget::from(
                UiKitView::new(view_type)
                    .layout_direction(TextDirection::Ltr)
                    .creation_params(params),
            ),
            TargetPlatform::MacOs => Widget::from(
                AppKitView::new(view_type)
                    .layout_direction(TextDirection::Ltr)
                    .creation_params(params),
            ),
            _ => unreachable!(),
        }
        .with_key(key);
        child = child.child(view);
    }
    Center::new(child).into()
}

#[derive(Debug)]
struct NativeView {
    view_type: String,
    params: Vec<u8>,
    created: bool,
}

#[derive(Default)]
struct Host {
    views: HashMap<PlatformViewId, NativeView>,
}

impl Host {
    fn frame(&mut self, runtime: &mut Runtime) -> Vec<PlatformViewCommand> {
        runtime.run_frame(Constraints::tight(ROOT_SIZE)).unwrap();
        let commands = runtime.take_platform_view_commands();
        for command in &commands {
            match command {
                PlatformViewCommand::Create {
                    id,
                    view_type,
                    creation_params,
                    layout_direction,
                    initial_layout,
                } => {
                    assert_eq!(*layout_direction, TextDirection::Ltr);
                    assert_eq!(
                        *initial_layout, None,
                        "Darwin does not wait for usable layout"
                    );
                    assert!(
                        self.views
                            .insert(
                                *id,
                                NativeView {
                                    view_type: view_type.clone(),
                                    params: creation_params.clone(),
                                    created: false,
                                }
                            )
                            .is_none()
                    );
                }
                PlatformViewCommand::Place {
                    id,
                    bounds,
                    visible_bounds,
                    visible,
                } => {
                    assert!(self.views.get(id).is_some_and(|item| item.created));
                    let expected = Rect::from_origin_size(Offset::new(300., 250.), VIEW_SIZE);
                    assert_eq!(*bounds, expected);
                    assert_eq!(*visible_bounds, expected);
                    assert!(*visible);
                }
                PlatformViewCommand::Dispose { id } => assert!(self.views.remove(id).is_some()),
                other => panic!("unexpected platform view operation: {other:?}"),
            }
        }
        commands
    }

    fn complete(&mut self, runtime: &mut Runtime, id: PlatformViewId) {
        if let Some(view) = self.views.get_mut(&id) {
            view.created = true;
        }
        let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
            PlatformViewHostEvent::Created(id),
        ));
    }

    fn only_view(&self, kind: &str) -> PlatformViewId {
        assert_eq!(self.views.len(), 1);
        let (&id, item) = self.views.iter().next().unwrap();
        assert_eq!(item.view_type, kind);
        id
    }
}

fn update(runtime: &mut Runtime, scene: Widget) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene)
        .unwrap();
}

/// platform_view_test.dart:1547, 1611, 1642, 1681, 1712, 2464, 2485, 2516,
/// 2555, 2586. Verify the platform command and retained identity, not just that
/// a widget of the same name exists in the tree.
#[test]
fn darwin_owned_view_creates_reuses_replaces_and_disposes_the_addressed_native_view() {
    for target in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let key = GlobalKey::new();
        let params = StringCodec::encode_message(Some("creation parameters")).unwrap();
        let make = |view_type, params| scene(target, view_type, params, key);
        let mut runtime = Runtime::new(make(Some("webview"), &[])).unwrap();
        runtime.set_text_target_platform(target);
        let mut host = Host::default();

        assert_eq!(host.frame(&mut runtime).len(), 1);
        let original = host.only_view("webview");
        assert!(!host.views[&original].created);
        assert!(host.views[&original].params.is_empty());
        let original_element = runtime.tree().element_with_key(&key.into()).unwrap();
        host.complete(&mut runtime, original);
        assert_eq!(host.frame(&mut runtime).len(), 1);

        update(&mut runtime, make(Some("webview"), &[]));
        assert!(host.frame(&mut runtime).is_empty());
        assert_eq!(host.only_view("webview"), original);
        assert_eq!(
            runtime.tree().element_with_key(&key.into()),
            Some(original_element)
        );

        update(&mut runtime, make(Some("maps"), params));
        let replacement = host.frame(&mut runtime);
        assert_eq!(replacement.len(), 2);
        assert!(replacement.contains(&PlatformViewCommand::Dispose { id: original }));
        let new = host.only_view("maps");
        assert_ne!(new, original);
        assert_eq!(
            StringCodec::decode_message(Some(&host.views[&new].params)).unwrap(),
            Some("creation parameters"),
        );
        host.complete(&mut runtime, new);
        assert_eq!(host.frame(&mut runtime).len(), 1);
        assert!(host.views[&new].created);

        update(&mut runtime, make(None, &[]));
        assert_eq!(
            host.frame(&mut runtime),
            [PlatformViewCommand::Dispose { id: new }]
        );
        assert!(host.views.is_empty());
    }
}

/// platform_view_test.dart:1660 and :2534.
#[test]
fn darwin_owned_removal_before_creation_rejects_the_late_host_acknowledgment() {
    for target in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let key = GlobalKey::new();
        let mut runtime = Runtime::new(scene(target, Some("webview"), &[], key)).unwrap();
        runtime.set_text_target_platform(target);
        let mut host = Host::default();
        assert_eq!(host.frame(&mut runtime).len(), 1);
        let id = host.only_view("webview");
        assert!(!host.views[&id].created);

        update(&mut runtime, scene(target, None, &[], key));
        assert_eq!(
            host.frame(&mut runtime),
            [PlatformViewCommand::Dispose { id }]
        );

        host.complete(&mut runtime, id);
        assert!(!runtime.frame_requested());
        assert!(host.frame(&mut runtime).is_empty());
        assert!(host.views.is_empty());
        assert!(runtime.tree().platform_view_placements().is_empty());
    }
}

/// platform_view_test.dart:1568: the original native error and the context
/// are observable through the framework during mounted UIKit creation.
#[test]
fn uikit_creation_failure_reports_the_original_failure_with_framework_context() {
    use incular_core::{DiagnosticLevel, FlutterError};
    use incular_platform::{
        PlatformOperationError, PlatformOperationErrorKind, PlatformViewCreationError,
    };
    use std::{cell::RefCell, rc::Rc};

    let mut runtime = Runtime::new(scene(
        TargetPlatform::Ios,
        Some("webview"),
        &[],
        GlobalKey::new(),
    ))
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    let expected = Rc::new(RefCell::new(Vec::new()));
    runtime.observe_platform_view_creation_error({
        let expected = expected.clone();
        move |error| expected.borrow_mut().push(error.clone())
    });
    let mut host = Host::default();
    assert_eq!(host.frame(&mut runtime).len(), 1);
    let id = host.only_view("webview");
    let error = PlatformViewCreationError {
        id,
        error: PlatformOperationError::with_context(
            PlatformOperationErrorKind::NativeFailure,
            "CREATION_ERROR: Failed to create view",
        ),
    };
    host.views.remove(&id);

    let framework_reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let framework_reports = framework_reports.clone();
            move |details| {
                let diagnostics = details.to_diagnostics_node();
                let heading = diagnostics.properties()[0].to_string_shallow(DiagnosticLevel::Info);
                framework_reports
                    .borrow_mut()
                    .push((details.to_string(), heading));
            }
        },
        || {
            for _ in 0..2 {
                let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
                    PlatformViewHostEvent::CreationFailed(error.clone()),
                ));
            }
        },
    );

    assert_eq!(expected.borrow().as_slice(), [error]);
    let reports = framework_reports.borrow();
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0]
            .0
            .contains("CREATION_ERROR: Failed to create view")
    );
    assert_eq!(
        reports[0].1,
        "The following PlatformOperationError was thrown while creating a Darwin platform view:"
    );
    host.complete(&mut runtime, id);
    assert!(host.frame(&mut runtime).is_empty());
}
/// platform_view_test.dart:2420 and :3296: the actual accessibility leaf
/// refers to the created host view and has the bottom-right geometry.
#[test]
fn darwin_semantic_leaves_publish_the_original_platform_id_and_local_transform() {
    use incular_config::Alignment;
    use incular_core::Transform;
    use incular_widgets::{Align, Semantics};

    for target in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let child: Widget = match target {
            TargetPlatform::Ios => UiKitView::new("webview")
                .layout_direction(TextDirection::Ltr)
                .into(),
            TargetPlatform::MacOs => AppKitView::new("webview")
                .layout_direction(TextDirection::Ltr)
                .into(),
            _ => unreachable!(),
        };
        let scene = Semantics::new(Align::new(
            Alignment::BOTTOM_RIGHT,
            SizedBox::from_size(VIEW_SIZE).child(child),
        ))
        .container(true);
        let mut runtime = Runtime::new(scene.into()).unwrap();
        runtime.set_text_target_platform(target);
        let layout = Constraints::tight(ROOT_SIZE);
        runtime.run_frame(layout).unwrap();
        let commands = runtime.take_platform_view_commands();
        let [PlatformViewCommand::Create { id, .. }] = commands.as_slice() else {
            panic!("expected exactly one creation: {commands:?}");
        };
        let id = *id;
        assert!(
            !runtime
                .tree()
                .semantics()
                .iter()
                .any(|(_, node)| node.state.platform_view_id.is_some())
        );
        let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
            PlatformViewHostEvent::Created(id),
        ));
        runtime.run_frame(layout).unwrap();

        let tree = runtime.tree();
        let mut leaves = tree
            .semantics()
            .iter()
            .filter_map(|(_, node)| (node.state.platform_view_id == Some(id.0)).then_some(node));
        let leaf = leaves
            .next()
            .expect("native view owns an accessibility leaf");
        assert!(leaves.next().is_none());
        assert!(leaf.children.is_empty());
        assert_eq!(
            leaf.bounds,
            Rect::from_origin_size(Offset::new(600., 500.), VIEW_SIZE)
        );
        let element = tree.element_for_semantic_node(leaf.id).unwrap();
        let (transform, size) = tree.element_geometry(element).unwrap();
        assert_eq!(
            (transform, size),
            (Transform::translation(Offset::new(600., 500.)), VIEW_SIZE)
        );
    }
}

/// Flutter's second explicit iOS disposal sends another request and fails
/// at the host. Incular reports `false` and sends nothing.
#[test]
fn a_second_dispose_does_not_send_a_second_ios_view_command() {
    use incular_widgets::Stack;

    let mut runtime = Runtime::new(
        Stack::new([
            scene(TargetPlatform::Ios, Some("webview"), &[], GlobalKey::new()),
            scene(TargetPlatform::Ios, Some("webview"), &[], GlobalKey::new()),
        ])
        .into(),
    )
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    let mut host = Host::default();
    let create = host.frame(&mut runtime);
    let [kept, disposed] = create
        .iter()
        .map(PlatformViewCommand::id)
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected two actual create commands")
    };
    assert_ne!(kept, disposed);
    assert!(
        create
            .iter()
            .all(|event| matches!(event, PlatformViewCommand::Create { .. }))
    );
    host.complete(&mut runtime, kept);
    host.complete(&mut runtime, disposed);
    assert_eq!(host.frame(&mut runtime).len(), 2);

    let live = runtime.tree().platform_view_placements();
    let handle = live
        .iter()
        .find(|mounted| mounted.controller.id() == disposed)
        .unwrap()
        .controller
        .clone();
    assert!(!handle.is_disposed());
    assert!(handle.dispose());
    assert_eq!(
        host.frame(&mut runtime),
        [PlatformViewCommand::Dispose { id: disposed }]
    );
    assert!(handle.is_disposed());
    assert_eq!(host.only_view("webview"), kept);
    assert!(!handle.dispose());
    assert!(host.frame(&mut runtime).is_empty());
    assert_eq!(host.only_view("webview"), kept);
    assert!(host.views[&kept].created);
}
