//! The privacy settings of Windows, which hold for desktop apps too. Windows
//! asks the user itself for the location from version 24H2 on, and for all of
//! them in packaged apps.

use incular_platform::{
    device::{DeviceError, DeviceReply, post_to_ui_thread, spawn_blocking},
    permissions::{Permission, PermissionRequest, PermissionStatus, install_host},
};
use windows::{
    Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus},
    core::HSTRING,
};

pub(super) fn install() {
    install_host(|request| match request {
        PermissionRequest::Status { permission, reply } => reply.send(status(permission)),
        // Windows prompts only for the UI thread.
        PermissionRequest::Prompt { permission, reply } => {
            post_to_ui_thread(move || prompt(permission, reply));
        }
        PermissionRequest::OpenSettings { permission, reply } => {
            // Starting another program may take a while.
            drop(spawn_blocking(move || {
                reply.send(open_settings(permission));
                Ok(())
            }));
        }
    });
}

/// `None` where Windows has no prompt.
fn capability(permission: Permission) -> Result<Option<AppCapability>, DeviceError> {
    let name = match permission {
        Permission::Camera => "webcam",
        Permission::Microphone => "microphone",
        Permission::Location => "location",
        _ => return Ok(None),
    };
    AppCapability::Create(&HSTRING::from(name))
        .map(Some)
        .map_err(platform_error)
}

fn status(permission: Permission) -> Result<PermissionStatus, DeviceError> {
    let Some(capability) = capability(permission)? else {
        return Ok(PermissionStatus::NotRequired);
    };
    let access = capability.CheckAccess().map_err(platform_error)?;
    read(permission, access)
}

fn read(
    permission: Permission,
    access: AppCapabilityAccessStatus,
) -> Result<PermissionStatus, DeviceError> {
    Ok(match access {
        AppCapabilityAccessStatus::Allowed => PermissionStatus::Granted,
        AppCapabilityAccessStatus::UserPromptRequired => PermissionStatus::NotDetermined,
        AppCapabilityAccessStatus::DeniedBySystem => PermissionStatus::Restricted,
        AppCapabilityAccessStatus::NotDeclaredByApp => {
            return Err(DeviceError::NotDeclared {
                permission,
                add: "its capability to the app's package manifest",
            });
        }
        _ => PermissionStatus::Denied {
            can_ask_again: false,
        },
    })
}

fn prompt(permission: Permission, reply: DeviceReply<PermissionStatus>) {
    let status = status(permission);
    if status != Ok(PermissionStatus::NotDetermined) {
        return reply.send(status);
    }
    let asked = capability(permission).and_then(|capability| {
        capability
            .ok_or(DeviceError::Unsupported)?
            .RequestAccessAsync()
            .map_err(platform_error)
    });
    match asked {
        // Should Windows refuse the callback, the dropped reply answers.
        Ok(asked) => {
            let _ = asked.when(move |access| {
                reply.send(
                    access
                        .map_err(platform_error)
                        .and_then(|access| read(permission, access)),
                );
            });
        }
        Err(error) => reply.send(Err(error)),
    }
}

fn open_settings(permission: Permission) -> Result<(), DeviceError> {
    super::links::open(match permission {
        Permission::Camera => "ms-settings:privacy-webcam",
        Permission::Microphone => "ms-settings:privacy-microphone",
        Permission::Location => "ms-settings:privacy-location",
        Permission::Notifications => "ms-settings:notifications",
        // Where Windows Hello is set up.
        Permission::Biometrics => "ms-settings:signinoptions",
        _ => return Err(DeviceError::Unsupported),
    })
}

fn platform_error(error: windows::core::Error) -> DeviceError {
    DeviceError::Platform {
        code: i64::from(error.code().0),
        message: error.message(),
    }
}
