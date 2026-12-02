//! Mounted Flutter 3.50.0 SensitiveContent cases and native request timing.
use std::time::Instant;

use incular_config::{Constraints, ContentSensitivity};
use incular_core::Size;
use incular_platform::{
    CapabilitySupport, ContentSensitivityBackend, MemoryContentSensitivityBackend,
    PlatformCapabilities, WindowOperation,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Application, NativeWindowCommand, Runtime, Signal};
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

fn native_requests(app: &mut Application) -> Vec<ContentSensitivity> {
    app.take_native_window_commands()
        .into_iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command) => match command.operation {
                WindowOperation::SetContentSensitivity(policy) => Some(policy),
                _ => None,
            },
            _ => None,
        })
        .collect()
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
    let mut app = Application::new(move |_| {
        Builder::new({
            let policy = policy.clone();
            move |_| SensitiveContent::with_sensitivity(policy.get(), child()).into()
        })
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    let mut caps = PlatformCapabilities::default();
    caps.window.content_sensitivity = CapabilitySupport::Supported;
    assert!(app.set_window_capabilities(window, caps));
    let mut backend = MemoryContentSensitivityBackend::supported();
    backend.apply(ContentSensitivity::AutoSensitive);
    assert!(app.record_native_content_sensitivity(window, backend.current()));
    (app, backend)
}

/// sensitive_content_test.dart:33. Records the current mismatch: an Incular
/// frame includes the child before the supported backend applies the policy.
#[test]
fn initial_presentable_frame_precedes_native_sensitivity_acknowledgement() {
    use ContentSensitivity::{AutoSensitive, Sensitive};
    let (mut app, mut backend) = supported_policy_window(Signal::new(Sensitive));
    let first = pump(&mut app);
    let requests = native_requests(&mut app);
    assert_eq!(requests, [Sensitive]);
    assert_eq!(
        backend.current(),
        AutoSensitive,
        "backend has not completed"
    );
    assert!(
        display_list_paints_text(&first),
        "upstream still shows a shrink box here"
    );
    backend.apply(requests[0]);
    assert_eq!(backend.current(), Sensitive);
}

/// sensitive_content_test.dart:74. Delay the second native request; the
/// presentable frame still carries child pixels while Flutter shrinks it.
#[test]
fn sensitivity_change_paints_the_child_before_the_second_native_request_completes() {
    use ContentSensitivity::{AutoSensitive, Sensitive};
    let signal = Signal::new(Sensitive);
    let (mut app, mut backend) = supported_policy_window(signal.clone());
    assert!(display_list_paints_text(&pump(&mut app)));
    assert_eq!(native_requests(&mut app), [Sensitive]);
    backend.apply(Sensitive);

    signal.set(AutoSensitive);
    let updated = pump(&mut app);
    let requests = native_requests(&mut app);
    assert_eq!(requests, [AutoSensitive], "only one updated policy request");
    assert_eq!(
        backend.current(),
        Sensitive,
        "the second native request is pending"
    );
    assert!(
        display_list_paints_text(&updated),
        "upstream still shows a shrink box here"
    );
    backend.apply(requests[0]);
    assert_eq!(backend.current(), AutoSensitive);
}
