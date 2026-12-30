use incular_platform::{
    ApplicationBadge, ApplicationShellError, ApplicationShellFeature, PlatformCapabilities, TaskbarDockState,
    TaskbarProgress, TrayItemPresentation,
};
use incular_runtime::{
    ApplicationShellService, MemoryApplicationShellAdapter, NativeApplicationShellEvent,
    NativeApplicationShellOperation,
};
use incular_widgets::{MenuItemId, PlatformMenu, PlatformMenuEvent, PlatformMenuItem};
use std::sync::{Arc, Mutex, RwLock};

fn service() -> ApplicationShellService {
    ApplicationShellService::new_for_test(Arc::new(RwLock::new(PlatformCapabilities::default())))
}

#[test]
fn dropping_unpresented_resources_cancels_creation_without_native_cleanup() {
    let shell = service();
    let tray = shell
        .create_tray_item(TrayItemPresentation::new(), &[])
        .unwrap();
    drop(tray);
    assert!(shell.take_native_requests_for_test().is_empty());
    let completions = shell.take_completions();
    assert_eq!(completions.len(), 1);
    assert!(
        completions
            .iter()
            .all(|completion| completion.result == Err(ApplicationShellError::StaleResource))
    );
}

#[test]
fn failed_creation_cancels_queued_resource_teardown() {
    let shell = service();
    let tray = shell
        .create_tray_item(TrayItemPresentation::new(), &[])
        .unwrap();
    let create = shell.take_native_requests_for_test().pop().unwrap();
    drop(tray);
    shell.complete_for_test(incular_runtime::NativeApplicationShellCompletion {
        request_id: create.request_id,
        result: Err(ApplicationShellError::NativeFailure("injected".into())),
    });
    assert!(shell.take_native_requests_for_test().is_empty());
}

#[test]
fn failed_resource_creation_rejects_updates_and_needs_no_cleanup() {
    let shell = service();
    let tray = shell
        .create_tray_item(TrayItemPresentation::new(), &[])
        .unwrap();
    for request in shell.take_native_requests_for_test() {
        shell.complete_for_test(incular_runtime::NativeApplicationShellCompletion {
            request_id: request.request_id,
            result: Err(ApplicationShellError::NativeFailure("injected".into())),
        });
    }
    assert_eq!(
        tray.update(TrayItemPresentation::new(), &[]),
        Err(ApplicationShellError::StaleResource)
    );
    drop(tray);
    assert!(shell.take_native_requests_for_test().is_empty());
}

#[test]
fn unsupported_shell_operations_fail_before_native_queueing() {
    let shell = ApplicationShellService::new_for_test(Arc::new(RwLock::new(
        PlatformCapabilities::unsupported(),
    )));
    assert_eq!(
        shell
            .create_tray_item(TrayItemPresentation::new(), &[])
            .err(),
        Some(ApplicationShellError::Unsupported(
            ApplicationShellFeature::TrayOrStatusItem
        ))
    );
    assert_eq!(
        shell
            .set_taskbar_dock_state(
                TaskbarDockState::default().progress(TaskbarProgress::normal(0.5).unwrap())
            )
            .unwrap_err(),
        ApplicationShellError::Unsupported(ApplicationShellFeature::TaskbarProgress)
    );
    assert!(shell.take_native_requests_for_test().is_empty());
}

#[test]
fn tray_lifecycle_reuses_slots_with_new_generation_and_rejects_stale_events() {
    let shell = service();
    let selected = Arc::new(Mutex::new(Vec::new()));
    let selected_copy = selected.clone();
    let menu = PlatformMenu::new(
        "App",
        vec![
            PlatformMenuItem::new("Open")
                .id("open")
                .on_selected(move || selected_copy.lock().unwrap().push("open"))
                .into(),
        ],
    );
    let first = shell
        .create_tray_item(
            TrayItemPresentation::new().tooltip("first"),
            std::slice::from_ref(&menu),
        )
        .unwrap();
    let stale_id = first.id();
    first.remove().unwrap();
    let second = shell
        .create_tray_item(TrayItemPresentation::new().tooltip("second"), &[menu])
        .unwrap();
    let activated = Arc::new(Mutex::new(0_u32));
    let activated_copy = activated.clone();
    second
        .on_activated(move || *activated_copy.lock().unwrap() += 1)
        .unwrap();
    assert_eq!(stale_id.index(), second.id().index());
    assert_ne!(stale_id.generation(), second.id().generation());

    assert!(
        !shell.handle_native_event_for_test(NativeApplicationShellEvent::TrayMenu {
            id: stale_id,
            event: PlatformMenuEvent::Selected(MenuItemId::new("open")),
        })
    );
    assert!(
        shell.handle_native_event_for_test(NativeApplicationShellEvent::TrayMenu {
            id: second.id(),
            event: PlatformMenuEvent::Selected(MenuItemId::new("open")),
        })
    );
    assert_eq!(*selected.lock().unwrap(), vec!["open"]);
    assert!(
        shell.handle_native_event_for_test(NativeApplicationShellEvent::TrayActivated {
            id: second.id(),
        })
    );
    assert_eq!(*activated.lock().unwrap(), 1);
}

#[test]
fn taskbar_progress_transitions_are_queued_in_order() {
    let shell = service();
    let states = [
        TaskbarProgress::None,
        TaskbarProgress::Indeterminate,
        TaskbarProgress::normal(0.25).unwrap(),
        TaskbarProgress::paused(0.5).unwrap(),
        TaskbarProgress::error(0.75).unwrap(),
        TaskbarProgress::None,
    ];
    for progress in states {
        shell
            .set_taskbar_dock_state(TaskbarDockState::default().progress(progress))
            .unwrap();
    }
    let queued: Vec<_> = shell
        .take_native_requests_for_test()
        .into_iter()
        .map(|request| match request.operation {
            NativeApplicationShellOperation::SetTaskbarDockState(state) => state.progress,
            other => panic!("unexpected shell operation: {other:?}"),
        })
        .collect();
    assert_eq!(queued, states);
}

#[test]
fn memory_adapter_records_shell_operations_in_order() {
    let shell = service();
    let adapter = MemoryApplicationShellAdapter::default();
    let tray = shell
        .create_tray_item(TrayItemPresentation::new(), &[])
        .unwrap();
    shell
        .set_taskbar_dock_state(
            TaskbarDockState::default()
                .progress(TaskbarProgress::normal(0.5).unwrap())
                .badge(ApplicationBadge::Count(3)),
        )
        .unwrap();
    for request in shell.take_native_requests_for_test() {
        shell.complete_for_test(adapter.apply(request));
    }
    drop(tray);
    for request in shell.take_native_requests_for_test() {
        shell.complete_for_test(adapter.apply(request));
    }
    let operations = adapter.operations();
    assert!(matches!(
        operations[0],
        NativeApplicationShellOperation::CreateTray { .. }
    ));
    assert!(matches!(
        operations[1],
        NativeApplicationShellOperation::SetTaskbarDockState(_)
    ));
    assert!(matches!(
        operations[2],
        NativeApplicationShellOperation::RemoveTray { .. }
    ));
    assert_eq!(shell.take_completions().len(), 3);
}
