//! What Android's permission flags mean. `dev.incular.Permissions` reads the
//! flags; they are interpreted here, on every host, where tests reach.

use incular_platform::{
    device::{DeviceError, DeviceReply},
    permissions::{Permission, PermissionStatus},
};
use std::collections::VecDeque;

/// The manifest names the permission.
pub const DECLARED: i32 = 1;
pub const GRANTED: i32 = 1 << 1;
/// Only the approximate location is granted.
pub const APPROXIMATE: i32 = 1 << 2;
/// Android suggests to explain the permission: the user denied it once.
pub const EXPLAIN: i32 = 1 << 3;
/// The user's last answer was final: Android suggested an explanation before
/// the prompt, but no longer after it.
pub const REFUSED: i32 = 1 << 4;
/// No prompt exists, only the system settings: notifications before
/// Android 13.
pub const SETTINGS_ONLY: i32 = 1 << 5;

/// The number `dev.incular.Permissions` knows a permission by, or `None` for
/// one it does not know.
#[must_use]
pub const fn permission_code(permission: Permission) -> Option<i32> {
    match permission {
        Permission::Camera => Some(0),
        Permission::Microphone => Some(1),
        Permission::Location => Some(2),
        Permission::Notifications => Some(3),
        Permission::Bluetooth => Some(4),
        Permission::Motion => Some(5),
        _ => None,
    }
}

/// The permission of a [`permission_code`].
#[must_use]
pub const fn permission_from_code(code: i32) -> Option<Permission> {
    match code {
        0 => Some(Permission::Camera),
        1 => Some(Permission::Microphone),
        2 => Some(Permission::Location),
        3 => Some(Permission::Notifications),
        4 => Some(Permission::Bluetooth),
        5 => Some(Permission::Motion),
        _ => None,
    }
}

/// Reads the flags Kotlin reports for `permission`.
///
/// Android never says that it will not ask again. It stops suggesting an
/// explanation then, as it does before the first prompt, so Kotlin remembers
/// which answer ended the suggestion. That is a guess: Android does not tell
/// when the user has it ask again, in the settings.
///
/// # Errors
///
/// [`DeviceError::NotDeclared`] without [`DECLARED`].
pub fn permission_status(
    permission: Permission,
    flags: i32,
) -> Result<PermissionStatus, DeviceError> {
    let has = |flag| flags & flag != 0;
    if !has(DECLARED) {
        return Err(DeviceError::NotDeclared {
            permission,
            add: declaration(permission),
        });
    }
    Ok(if has(GRANTED) {
        PermissionStatus::Granted
    } else if has(APPROXIMATE) {
        PermissionStatus::Limited
    } else if has(EXPLAIN) {
        PermissionStatus::Denied {
            can_ask_again: true,
        }
    } else if has(REFUSED | SETTINGS_ONLY) {
        PermissionStatus::Denied {
            can_ask_again: false,
        }
    } else {
        PermissionStatus::NotDetermined
    })
}

const fn declaration(permission: Permission) -> &'static str {
    match permission {
        Permission::Camera => {
            "\"android.permission.CAMERA\" to `permissions` under [android] in Incular.toml"
        }
        Permission::Microphone => {
            "\"android.permission.RECORD_AUDIO\" to `permissions` under [android] in Incular.toml"
        }
        // Android 12 ignores a request for the precise location alone.
        Permission::Location => {
            "\"android.permission.ACCESS_COARSE_LOCATION\" to `permissions` under [android] in \
             Incular.toml, and \"android.permission.ACCESS_FINE_LOCATION\" for the precise location"
        }
        Permission::Notifications => {
            "\"android.permission.POST_NOTIFICATIONS\" to `permissions` under [android] in \
             Incular.toml"
        }
        // The names differ by Android version.
        Permission::Bluetooth => {
            "`bluetooth`, with the reason to show the user, to [permissions] in Incular.toml"
        }
        Permission::Motion => {
            "`motion`, with the reason to show the user, to [permissions] in Incular.toml"
        }
        _ => "its permission to `permissions` under [android] in Incular.toml",
    }
}

/// Prompts that callers wait for, one at a time: Android refuses a second
/// request while a prompt is open. Callers who ask for the same permission
/// share its answer.
#[derive(Debug, Default)]
pub struct PromptQueue {
    waiting: VecDeque<(Permission, Vec<DeviceReply<PermissionStatus>>)>,
    /// The first of `waiting` is on screen.
    open: bool,
}

impl PromptQueue {
    pub fn add(&mut self, permission: Permission, reply: DeviceReply<PermissionStatus>) {
        match self
            .waiting
            .iter_mut()
            .find(|(waiting, _)| *waiting == permission)
        {
            Some((_, replies)) => replies.push(reply),
            None => self.waiting.push_back((permission, vec![reply])),
        }
    }

    /// The next prompt to open, unless one is open. Skips those that nobody
    /// waits for any more.
    pub fn open_next(&mut self) -> Option<Permission> {
        if self.open {
            return None;
        }
        while let Some((permission, replies)) = self.waiting.front() {
            if !replies.iter().all(DeviceReply::is_abandoned) {
                self.open = true;
                return Some(*permission);
            }
            self.waiting.pop_front();
        }
        None
    }

    /// The open prompt closed. Returns who waits for its answer, which is
    /// nobody when another prompt is open.
    #[must_use]
    pub fn close(&mut self, permission: Permission) -> Vec<DeviceReply<PermissionStatus>> {
        let is_open = self.open
            && self
                .waiting
                .front()
                .is_some_and(|(open, _)| *open == permission);
        if !is_open {
            return Vec::new();
        }
        self.open = false;
        self.waiting
            .pop_front()
            .map_or_else(Vec::new, |(_, replies)| replies)
    }
}
