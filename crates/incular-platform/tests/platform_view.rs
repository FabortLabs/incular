//! Portable platform view identities and commands (support-001).

use incular_config::TextDirection;
use incular_platform::{
    PlatformOperationErrorKind, PlatformViewCommand, PlatformViewCompositing,
    PlatformViewHostEvent, PlatformViewId, next_platform_view_id,
};

#[test]
fn view_ids_are_unique_and_commands_name_their_view() {
    let first = next_platform_view_id();
    let second = next_platform_view_id();
    assert!(second > first);
    let id = PlatformViewId(7);
    assert_eq!(PlatformViewCommand::Dispose { id }.id(), id);
    assert_eq!(PlatformViewCommand::ClearFocus { id }.id(), id);
    // No host composites native views until one says it does.
    assert_eq!(
        PlatformViewCompositing::default(),
        PlatformViewCompositing::Unsupported
    );
}

/// Windows and Linux used to drop the command, and the app waited forever.
#[test]
fn a_host_without_native_views_refuses_each_creation_and_nothing_else() {
    let id = PlatformViewId(7);
    let create = PlatformViewCommand::Create {
        id,
        view_type: "map".into(),
        creation_params: Vec::new(),
        layout_direction: TextDirection::Ltr,
        initial_layout: None,
    };
    let Some(PlatformViewHostEvent::CreationFailed(report)) = create.unsupported_on("Linux") else {
        panic!("the creation was not refused");
    };
    assert_eq!(report.id, id);
    assert_eq!(report.error.kind(), PlatformOperationErrorKind::Unsupported);
    let context = report.error.context().unwrap();
    assert!(context.contains("Linux"), "{context}");
    assert!(context.contains("\"map\""), "{context}");

    for later in [
        PlatformViewCommand::SetTextInputClient { id },
        PlatformViewCommand::ClearFocus { id },
        PlatformViewCommand::Dispose { id },
    ] {
        assert_eq!(later.unsupported_on("Linux"), None);
    }
}
