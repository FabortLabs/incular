//! Mounted Flutter 3.50.0 SensitiveContent cases and native request timing.
use std::time::Instant;

use incular_config::{Constraints, ContentSensitivity};
use incular_core::Size;
use incular_platform::{
    CapabilitySupport, ContentSensitivityBackend, MemoryContentSensitivityBackend,
    NativeOperationCompletion, PlatformCapabilities, PlatformOperationError, WindowCommand,
    WindowOperation,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{
    Application, NativeOperationCompletionStatus, NativeWindowCommand, Runtime, Signal,
};
use incular_widgets::{
    Builder, Center, Placeholder, SensitiveContent, Text, TextDirection, Widget,
};

fn child() -> Widget {
    Text::new("protected widget")
        .text_direction(TextDirection::Ltr)
        .into()
}

fn pump(app: &mut Application) -> DisplayList {
    app.run_window_frame_at(
        app.primary_window(),
        Constraints::tight(Size::new(200., 120.)),
        Instant::now(),
    )
    .unwrap()
    .expect("window frame")
    .0
}

fn display_list_paints_text(list: &DisplayList) -> bool {
    list.commands()
        .iter()
        .any(|command| matches!(command, PaintCommand::GlyphRun { .. }))
}

fn native_requests(app: &mut Application) -> Vec<WindowCommand> {
    app.take_native_window_commands()
        .into_iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if matches!(command.operation, WindowOperation::SetContentSensitivity(_)) =>
            {
                Some(command)
            }
            _ => None,
        })
        .collect()
}

fn one_request(app: &mut Application, expected: ContentSensitivity) -> WindowCommand {
    let [command]: [WindowCommand; 1] = native_requests(app)
        .try_into()
        .expect("exactly one native request");
    assert_eq!(
        command.operation,
        WindowOperation::SetContentSensitivity(expected)
    );
    assert!(command.request_id.is_some());
    command
}

fn acknowledge(
    app: &mut Application,
    command: &WindowCommand,
    result: Result<(), PlatformOperationError>,
) -> NativeOperationCompletionStatus {
    app.complete_native_operation(NativeOperationCompletion::new(
        command.window_id,
        command.request_id.unwrap(),
        result,
    ))
}

/// sensitive_content_test.dart:23.
#[test]
fn sensitive_content_mounts_and_paints_without_a_platform_handler() {
    let mut app = Application::new(|_| SensitiveContent::new(child()).into()).unwrap();
    let frame = pump(&mut app);
    assert!(display_list_paints_text(&frame));
    assert_eq!(
        app.window_diagnostics(app.primary_window())
            .unwrap()
            .content_sensitivity,
        ContentSensitivity::Sensitive
    );
}

/// sensitive_content_test.dart:138.
#[test]
fn sensitive_content_under_center_can_lay_out_and_paint_at_zero_area() {
    let mut runtime =
        Runtime::new(Center::new(SensitiveContent::new(Placeholder::default())).into()).unwrap();
    let (_frame, _) = runtime.run_frame(Constraints::tight(Size::ZERO)).unwrap();
    let tree = runtime.tree();
    let center = tree.root().unwrap();
    let [scope] = tree.children(center).unwrap() else {
        panic!("center owns the mounted sensitivity scope");
    };
    assert_eq!(tree.element_layout_size(*scope), Some(Size::ZERO));
    assert_eq!(
        tree.calculated_content_sensitivity(),
        Some(ContentSensitivity::Sensitive)
    );
}

fn supported_policy_window(
    policy: Signal<ContentSensitivity>,
) -> (Application, MemoryContentSensitivityBackend) {
    let app = Application::new(move |_| {
        Builder::new({
            let policy = policy.clone();
            move |_| SensitiveContent::with_sensitivity(policy.get(), child()).into()
        })
        .into()
    })
    .unwrap();
    configure_supported_policy_window(app)
}

fn configure_supported_policy_window(
    mut app: Application,
) -> (Application, MemoryContentSensitivityBackend) {
    let window = app.primary_window();
    let mut caps = PlatformCapabilities::default();
    caps.window.content_sensitivity = CapabilitySupport::Supported;
    assert!(app.set_window_capabilities(window, caps));
    let mut backend = MemoryContentSensitivityBackend::supported();
    backend.apply(ContentSensitivity::AutoSensitive);
    assert!(app.record_native_content_sensitivity(window, backend.current()));
    (app, backend)
}

/// sensitive_content_test.dart:33. The child cannot enter the presentable
/// display list until the supporting host applies the initial policy.
#[test]
fn initial_child_waits_for_the_exact_native_sensitivity_acknowledgement() {
    use ContentSensitivity::{AutoSensitive, Sensitive};
    let (mut app, mut backend) = supported_policy_window(Signal::new(Sensitive));
    assert!(!display_list_paints_text(&pump(&mut app)));
    let first = one_request(&mut app, Sensitive);
    assert_eq!(
        backend.current(),
        AutoSensitive,
        "backend has not completed"
    );
    let stale = WindowCommand::with_request(
        first.window_id,
        incular_platform::NativeRequestId::new(first.request_id.unwrap().get() + 1),
        first.operation.clone(),
    );
    assert_eq!(
        acknowledge(&mut app, &stale, Ok(())),
        NativeOperationCompletionStatus::UnknownRequest
    );
    assert!(!display_list_paints_text(&pump(&mut app)));
    assert!(native_requests(&mut app).is_empty());
    backend.apply(Sensitive);
    assert_eq!(
        acknowledge(&mut app, &first, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));
    assert!(native_requests(&mut app).is_empty());
    assert_eq!(
        acknowledge(&mut app, &first, Ok(())),
        NativeOperationCompletionStatus::UnknownRequest
    );
}

/// sensitive_content_test.dart:74.
#[test]
fn policy_change_hides_the_child_until_the_second_request_applies() {
    use ContentSensitivity::{AutoSensitive, Sensitive};
    let signal = Signal::new(Sensitive);
    let (mut app, mut backend) = supported_policy_window(signal.clone());
    assert!(!display_list_paints_text(&pump(&mut app)));
    let initial = one_request(&mut app, Sensitive);
    backend.apply(Sensitive);
    assert_eq!(
        acknowledge(&mut app, &initial, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));

    signal.set(AutoSensitive);
    assert!(!display_list_paints_text(&pump(&mut app)));
    let update = one_request(&mut app, AutoSensitive);
    assert_eq!(backend.current(), Sensitive);
    assert!(!display_list_paints_text(&pump(&mut app)));
    assert!(
        native_requests(&mut app).is_empty(),
        "no duplicate settings"
    );
    backend.apply(AutoSensitive);
    assert_eq!(
        acknowledge(&mut app, &update, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));
    assert!(native_requests(&mut app).is_empty());
}

#[test]
fn rejection_keeps_the_child_hidden_without_retrying_forever() {
    use ContentSensitivity::Sensitive;
    let (mut app, _backend) = supported_policy_window(Signal::new(Sensitive));
    assert!(!display_list_paints_text(&pump(&mut app)));
    let request = one_request(&mut app, Sensitive);
    assert_eq!(
        acknowledge(
            &mut app,
            &request,
            Err(PlatformOperationError::unavailable())
        ),
        NativeOperationCompletionStatus::Completed
    );
    assert!(!display_list_paints_text(&pump(&mut app)));
    assert!(native_requests(&mut app).is_empty());
}

#[test]
fn an_inflight_downgrade_cannot_release_a_newly_sensitive_child() {
    use ContentSensitivity::{AutoSensitive, Sensitive};
    let signal = Signal::new(Sensitive);
    let (mut app, mut backend) = supported_policy_window(signal.clone());
    assert!(!display_list_paints_text(&pump(&mut app)));
    let initial = one_request(&mut app, Sensitive);
    backend.apply(Sensitive);
    assert_eq!(
        acknowledge(&mut app, &initial, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));

    signal.set(AutoSensitive);
    assert!(!display_list_paints_text(&pump(&mut app)));
    let downgrade = one_request(&mut app, AutoSensitive);
    signal.set(Sensitive);
    assert!(!display_list_paints_text(&pump(&mut app)));
    assert!(
        native_requests(&mut app).is_empty(),
        "one request at a time"
    );

    backend.apply(AutoSensitive);
    assert_eq!(
        acknowledge(&mut app, &downgrade, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(!display_list_paints_text(&pump(&mut app)));
    let restore = one_request(&mut app, Sensitive);
    backend.apply(Sensitive);
    assert_eq!(
        acknowledge(&mut app, &restore, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));
    assert!(native_requests(&mut app).is_empty());
}

#[test]
fn pending_registration_mounts_a_zero_size_placeholder_and_not_the_child() {
    use ContentSensitivity::{AutoSensitive, Sensitive};
    use incular_widgets::internal::{ContentSensitivityDelivery, Key};

    let child_key = Key::Value(17);
    let mut runtime = Runtime::new(
        Center::new(SensitiveContent::new(child().with_key(child_key.clone()))).into(),
    )
    .unwrap();
    let constraints = Constraints::tight(Size::new(200., 120.));
    runtime
        .tree_mut()
        .set_content_sensitivity_delivery(ContentSensitivityDelivery::Managed {
            applied: Some(AutoSensitive),
            pending: None,
        });
    let (pending, _) = runtime.run_frame(constraints).unwrap();
    assert!(!display_list_paints_text(&pending));
    let tree = runtime.tree();
    let [scope] = tree.children(tree.root().unwrap()).unwrap() else {
        panic!("center owns the scope")
    };
    let [placeholder] = tree.children(*scope).unwrap() else {
        panic!("sensitivity scope owns a placeholder while pending")
    };
    assert_eq!(tree.element_layout_size(*placeholder), Some(Size::ZERO));
    assert!(tree.element_with_key(&child_key).is_none());

    runtime
        .tree_mut()
        .set_content_sensitivity_delivery(ContentSensitivityDelivery::Managed {
            applied: Some(Sensitive),
            pending: None,
        });
    let (ready, _) = runtime.run_frame(constraints).unwrap();
    assert!(display_list_paints_text(&ready));
    assert!(runtime.tree().element_with_key(&child_key).is_some());
}

#[test]
fn acknowledgement_is_bound_to_the_original_window_generation() {
    use ContentSensitivity::Sensitive;
    use incular_platform::WindowOptions;

    let (mut app, _) = supported_policy_window(Signal::new(Sensitive));
    let original = app.primary_window();
    let other = app
        .open_window(WindowOptions::default(), child())
        .unwrap()
        .id();
    assert!(!display_list_paints_text(&pump(&mut app)));
    let request = one_request(&mut app, Sensitive);
    assert_eq!(request.window_id, original);
    let wrong_window = WindowCommand::with_request(
        other,
        request.request_id.unwrap(),
        request.operation.clone(),
    );
    assert_eq!(
        acknowledge(&mut app, &wrong_window, Ok(())),
        NativeOperationCompletionStatus::TargetMismatch,
    );
    assert!(!display_list_paints_text(&pump(&mut app)));

    assert!(app.close_window(original));
    let replacement = app
        .open_window(WindowOptions::default(), child())
        .unwrap()
        .id();
    assert_eq!(replacement.index(), original.index());
    assert_ne!(replacement.generation(), original.generation());
    assert_eq!(
        acknowledge(&mut app, &request, Ok(())),
        NativeOperationCompletionStatus::UnknownRequest,
    );
}

/// sensitive_content_host_test.dart:2123 and :2146. The weaker outer
/// scope registers first, but its protected inner child is not shown until
/// the inner scope's own (more protective) operation is acknowledged.
#[test]
fn nested_sensitive_scopes_register_in_order_without_early_text() {
    use ContentSensitivity::{AutoSensitive, NotSensitive, Sensitive};
    for inner in [Sensitive, AutoSensitive] {
        let app = Application::new(move |_| {
            SensitiveContent::with_sensitivity(
                NotSensitive,
                SensitiveContent::with_sensitivity(inner, child()),
            )
            .into()
        })
        .unwrap();
        let (mut app, mut backend) = configure_supported_policy_window(app);
        let window = app.primary_window();

        assert!(!display_list_paints_text(&pump(&mut app)));
        let outer = one_request(&mut app, NotSensitive);
        assert_eq!(backend.current(), AutoSensitive);
        backend.apply(NotSensitive);
        assert_eq!(
            acknowledge(&mut app, &outer, Ok(())),
            NativeOperationCompletionStatus::Completed
        );

        assert!(!display_list_paints_text(&pump(&mut app)));
        let child_request = one_request(&mut app, inner);
        assert_eq!(backend.current(), NotSensitive);
        assert_eq!(
            app.window_diagnostics(window).unwrap().content_sensitivity,
            inner
        );
        assert!(!display_list_paints_text(&pump(&mut app)));
        assert!(native_requests(&mut app).is_empty());

        backend.apply(inner);
        assert_eq!(
            acknowledge(&mut app, &child_request, Ok(())),
            NativeOperationCompletionStatus::Completed
        );
        assert!(display_list_paints_text(&pump(&mut app)));
        assert_eq!(backend.current(), inner);
        assert!(native_requests(&mut app).is_empty());
    }
}

#[test]
fn a_manual_request_cannot_override_a_mounted_capture_scope() {
    use ContentSensitivity::{NotSensitive, Sensitive};
    use incular_platform::PlatformOperationErrorKind;

    let (mut app, mut backend) = supported_policy_window(Signal::new(Sensitive));
    assert!(!display_list_paints_text(&pump(&mut app)));
    let initial = one_request(&mut app, Sensitive);
    backend.apply(Sensitive);
    assert_eq!(
        acknowledge(&mut app, &initial, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));

    let handle = app.window_handle(app.primary_window()).unwrap();
    let mut manual = handle.set_content_sensitivity(NotSensitive).unwrap();
    assert!(native_requests(&mut app).is_empty());
    assert_eq!(
        manual.try_result().unwrap().unwrap_err().kind(),
        PlatformOperationErrorKind::InvalidState
    );
    assert!(display_list_paints_text(&pump(&mut app)));
    assert_eq!(backend.current(), Sensitive);
}

#[test]
fn abandoned_manual_reply_is_still_ordered_before_a_new_scope_request() {
    use ContentSensitivity::{NotSensitive, Sensitive};
    let visible = Signal::new(false);
    let app = Application::new({
        let visible = visible.clone();
        move |_| {
            Builder::new({
                let visible = visible.clone();
                move |_| {
                    if visible.get() {
                        SensitiveContent::new(child()).into()
                    } else {
                        incular_widgets::SizedBox::shrink().into()
                    }
                }
            })
            .into()
        }
    })
    .unwrap();
    let (mut app, mut backend) = configure_supported_policy_window(app);
    let _ = pump(&mut app);
    let handle = app.window_handle(app.primary_window()).unwrap();
    let manual = handle.set_content_sensitivity(NotSensitive).unwrap();
    let id = manual.id();
    drop(manual);
    let fallback = one_request(&mut app, NotSensitive);
    assert_eq!(fallback.request_id, Some(id));

    visible.set(true);
    assert!(!display_list_paints_text(&pump(&mut app)));
    assert!(native_requests(&mut app).is_empty());

    backend.apply(NotSensitive);
    assert_eq!(
        acknowledge(&mut app, &fallback, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(!display_list_paints_text(&pump(&mut app)));
    let protect = one_request(&mut app, Sensitive);
    backend.apply(Sensitive);
    assert_eq!(
        acknowledge(&mut app, &protect, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));

    visible.set(false);
    assert!(!display_list_paints_text(&pump(&mut app)));
    let restore = one_request(&mut app, NotSensitive);
    backend.apply(NotSensitive);
    assert_eq!(
        acknowledge(&mut app, &restore, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(native_requests(&mut app).is_empty());
}

#[test]
fn replacement_native_baseline_withdraws_queued_and_dispatched_replies() {
    use ContentSensitivity::{AutoSensitive, Sensitive};
    let (mut app, mut backend) = supported_policy_window(Signal::new(Sensitive));
    let window = app.primary_window();

    assert!(!display_list_paints_text(&pump(&mut app)));
    assert_eq!(app.diagnostics().pending_native_requests, 1);
    assert!(app.record_native_content_sensitivity(window, AutoSensitive));
    assert_eq!(app.diagnostics().pending_native_requests, 0);
    assert!(native_requests(&mut app).is_empty());

    assert!(!display_list_paints_text(&pump(&mut app)));
    let first = one_request(&mut app, Sensitive);
    assert!(app.record_native_content_sensitivity(window, AutoSensitive));
    assert_eq!(
        acknowledge(&mut app, &first, Ok(())),
        NativeOperationCompletionStatus::UnknownRequest
    );
    assert!(!display_list_paints_text(&pump(&mut app)));
    let replacement = one_request(&mut app, Sensitive);
    assert_ne!(first.request_id, replacement.request_id);
    backend.apply(Sensitive);
    assert_eq!(
        acknowledge(&mut app, &replacement, Ok(())),
        NativeOperationCompletionStatus::Completed
    );
    assert!(display_list_paints_text(&pump(&mut app)));
}
