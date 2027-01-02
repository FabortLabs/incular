//! Android's permission flags become one status.

use incular_android::permissions::{
    APPROXIMATE, DECLARED, EXPLAIN, GRANTED, PromptQueue, REFUSED, SETTINGS_ONLY, permission_code,
    permission_from_code, permission_status,
};
use incular_platform::{
    device::{DeviceError, DeviceFuture},
    permissions::{Permission, PermissionStatus},
};

const ALL: [Permission; 6] = [
    Permission::Camera,
    Permission::Microphone,
    Permission::Location,
    Permission::Notifications,
    Permission::Bluetooth,
    Permission::Motion,
];

#[test]
fn flags_tell_whether_the_user_can_be_asked() {
    let status = |flags| permission_status(Permission::Location, DECLARED | flags).unwrap();
    let denied = |can_ask_again| PermissionStatus::Denied { can_ask_again };
    assert_eq!(status(0), PermissionStatus::NotDetermined);
    assert_eq!(status(GRANTED), PermissionStatus::Granted);
    assert_eq!(status(APPROXIMATE), PermissionStatus::Limited);
    assert_eq!(status(EXPLAIN), denied(true));
    assert_eq!(status(EXPLAIN | REFUSED), denied(true));
    assert_eq!(status(REFUSED), denied(false));
    assert_eq!(status(SETTINGS_ONLY), denied(false));
    assert_eq!(status(SETTINGS_ONLY | GRANTED), PermissionStatus::Granted);
}

#[test]
fn an_undeclared_permission_says_what_to_add() {
    for (permission, name) in ALL.into_iter().zip([
        "CAMERA",
        "RECORD_AUDIO",
        "ACCESS_COARSE_LOCATION",
        "POST_NOTIFICATIONS",
        "bluetooth",
        "motion",
    ]) {
        let error = permission_status(permission, 0).unwrap_err();
        assert!(matches!(error, DeviceError::NotDeclared { .. }));
        assert!(error.to_string().contains(name), "{error}");
    }
}

#[test]
fn codes_name_one_permission_each() {
    for permission in ALL {
        let code = permission_code(permission).unwrap();
        assert_eq!(permission_from_code(code), Some(permission));
    }
    assert_eq!(permission_from_code(ALL.len() as i32), None);
}

#[test]
fn prompts_open_one_after_another_and_share_their_answer() {
    let mut queue = PromptQueue::default();
    let mut callers = Vec::new();
    let mut ask = |queue: &mut PromptQueue, permission| {
        let (reply, future) = DeviceFuture::channel();
        queue.add(permission, reply);
        callers.push(future);
    };
    ask(&mut queue, Permission::Camera);
    ask(&mut queue, Permission::Location);
    assert_eq!(queue.open_next(), Some(Permission::Camera));
    // Asked while the prompt is open.
    ask(&mut queue, Permission::Camera);
    assert_eq!(queue.open_next(), None);
    assert!(queue.close(Permission::Location).is_empty());
    assert_eq!(queue.open_next(), None);

    assert_eq!(queue.close(Permission::Camera).len(), 2);
    assert!(queue.close(Permission::Camera).is_empty());
    assert_eq!(queue.open_next(), Some(Permission::Location));
    assert_eq!(queue.close(Permission::Location).len(), 1);
    assert_eq!(queue.open_next(), None);
}

#[test]
fn nobody_is_asked_for_a_caller_that_left() {
    let mut queue = PromptQueue::default();
    let (reply, gone) = DeviceFuture::channel();
    queue.add(Permission::Camera, reply);
    drop(gone);
    let (reply, _waiting) = DeviceFuture::channel();
    queue.add(Permission::Microphone, reply);
    assert_eq!(queue.open_next(), Some(Permission::Microphone));
}
