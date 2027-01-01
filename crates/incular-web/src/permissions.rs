//! Browser permissions. A page asks for a device by using it, so a prompt
//! opens the camera or microphone for a moment, or asks for a position.

use incular_platform::{
    device::DeviceError,
    permissions::{Permission, PermissionRequest, PermissionStatus, install_host},
};
use js_sys::{Object, Promise, Reflect};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    MediaStream, MediaStreamConstraints, MediaStreamTrack, Navigator, Notification,
    NotificationPermission, PermissionState, PositionError, PositionOptions,
};

type StatusResult = Result<PermissionStatus, DeviceError>;

pub(crate) fn install() {
    install_host(|request| match request {
        PermissionRequest::Status { permission, reply } => {
            spawn_local(async move { reply.send(status(permission).await) });
        }
        PermissionRequest::Prompt { permission, reply } => {
            spawn_local(async move { reply.send(prompt(permission).await) });
        }
        PermissionRequest::OpenSettings { reply, .. } => {
            reply.send(Err(DeviceError::Unsupported));
        }
    });
}

/// For a service worker, which cannot ask. It may show notifications if the
/// user allowed the page to.
pub(crate) fn install_in_worker() {
    install_host(|request| match request {
        PermissionRequest::Status { permission, reply }
        | PermissionRequest::Prompt { permission, reply } => {
            reply.send(match permission {
                Permission::Notifications => notification_status().map(|status| match status {
                    PermissionStatus::NotDetermined => denied(true),
                    status => status,
                }),
                _ => Err(DeviceError::Unavailable),
            });
        }
        PermissionRequest::OpenSettings { reply, .. } => {
            reply.send(Err(DeviceError::Unsupported));
        }
    });
}

async fn status(permission: Permission) -> StatusResult {
    let name = match permission {
        Permission::Camera => "camera",
        Permission::Microphone => "microphone",
        Permission::Location => "geolocation",
        Permission::Notifications => return notification_status(),
        Permission::Clipboard => "clipboard-read",
        // The browser's own dialogs ask each time.
        Permission::Biometrics | Permission::ScreenCapture => {
            return Ok(PermissionStatus::NotRequired);
        }
        // The dialog where the user picks a device is the permission.
        Permission::Bluetooth => {
            return get(&secure_navigator()?.into(), "bluetooth")
                .map(|_| PermissionStatus::NotRequired)
                .ok_or(DeviceError::Unsupported);
        }
        _ => return Err(DeviceError::Unsupported),
    };
    let navigator = secure_navigator()?;
    // Some browsers do not tell. They show the prompt when asked, which for
    // the clipboard is at every read.
    let untold = if permission == Permission::Clipboard {
        PermissionStatus::NotRequired
    } else {
        PermissionStatus::NotDetermined
    };
    Ok(query(&navigator, name)
        .await
        .map_or(untold, |status| match status.state() {
            PermissionState::Granted => PermissionStatus::Granted,
            PermissionState::Denied => denied(false),
            _ => PermissionStatus::NotDetermined,
        }))
}

async fn prompt(permission: Permission) -> StatusResult {
    let before = status(permission).await?;
    if before != PermissionStatus::NotDetermined {
        return Ok(before);
    }
    let allowed = match permission {
        Permission::Camera => open_media(true).await?,
        Permission::Microphone => open_media(false).await?,
        Permission::Location => ask_for_position().await?,
        Permission::Notifications => return ask_for_notifications().await,
        Permission::Clipboard => match incular_platform::clipboard::read_text().await {
            Ok(_) => true,
            Err(DeviceError::PermissionDenied { .. }) => false,
            Err(error) => return Err(error),
        },
        _ => return Err(DeviceError::Unsupported),
    };
    if allowed {
        return Ok(PermissionStatus::Granted);
    }
    // A prompt that was only closed may open again.
    let after = status(permission).await?;
    Ok(denied(after == PermissionStatus::NotDetermined))
}

const fn denied(can_ask_again: bool) -> PermissionStatus {
    PermissionStatus::Denied { can_ask_again }
}

/// Browsers hide these features from pages that are not served securely.
fn secure_navigator() -> Result<Navigator, DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unavailable)?;
    if window.is_secure_context() {
        Ok(window.navigator())
    } else {
        Err(DeviceError::Platform {
            code: 0,
            message: "browsers offer this only to pages served over HTTPS".into(),
        })
    }
}

async fn query(navigator: &Navigator, name: &str) -> Option<web_sys::PermissionStatus> {
    let descriptor = Object::new();
    Reflect::set(&descriptor, &"name".into(), &name.into()).ok()?;
    let answer = navigator.permissions().ok()?.query(&descriptor).ok()?;
    JsFuture::from(answer).await.ok()?.dyn_into().ok()
}

/// Returns whether the user allowed it.
async fn open_media(camera: bool) -> Result<bool, DeviceError> {
    let constraints = MediaStreamConstraints::new();
    if camera {
        constraints.set_video(&JsValue::TRUE);
    } else {
        constraints.set_audio(&JsValue::TRUE);
    }
    let opened = secure_navigator()?
        .media_devices()
        .and_then(|devices| devices.get_user_media_with_constraints(&constraints))
        .map_err(|error| js_error(&error))?;
    match JsFuture::from(opened).await {
        Ok(stream) => {
            for track in stream.unchecked_into::<MediaStream>().get_tracks() {
                track.unchecked_into::<MediaStreamTrack>().stop();
            }
            Ok(true)
        }
        Err(error) => match text(&error, "name").as_deref() {
            Some("NotAllowedError") => Ok(false),
            // No such device, or another app holds it.
            Some("NotFoundError" | "NotReadableError") => Err(DeviceError::Unavailable),
            _ => Err(js_error(&error)),
        },
    }
}

/// Returns whether the user allowed it.
async fn ask_for_position() -> Result<bool, DeviceError> {
    let navigator = secure_navigator()?;
    let geolocation = navigator.geolocation().map_err(|error| js_error(&error))?;
    let decision = query(&navigator, "geolocation").await;
    let options = PositionOptions::new();
    // Any earlier position will do. A short timeout would not: Chromium lets
    // it run out before it asks the user.
    options.set_maximum_age(u32::MAX);
    let mut asked = Ok(());
    let answer = Promise::new(&mut |allowed, refused| {
        // Finding the position can take long after the user's answer.
        if let Some(decision) = &decision {
            decision.set_onchange(Some(&allowed));
        }
        asked = geolocation.get_current_position_with_error_callback_and_options(
            &allowed,
            Some(&refused),
            &options,
        );
    });
    asked.map_err(|error| js_error(&error))?;
    let answer = JsFuture::from(answer).await;
    if let Some(decision) = decision {
        decision.set_onchange(None);
        match decision.state() {
            PermissionState::Granted => return Ok(true),
            PermissionState::Denied => return Ok(false),
            _ => {}
        }
    }
    Ok(match answer {
        Ok(_) => true,
        // The others say that there is no position, after the user allowed it.
        Err(error) => {
            error.unchecked_into::<PositionError>().code() != PositionError::PERMISSION_DENIED
        }
    })
}

fn notification_status() -> StatusResult {
    // iPhones have notifications only for pages on the home screen.
    let offered = Reflect::has(&js_sys::global(), &"Notification".into()).unwrap_or(false);
    if !offered {
        return Err(DeviceError::Unsupported);
    }
    Ok(match Notification::permission() {
        NotificationPermission::Granted => PermissionStatus::Granted,
        NotificationPermission::Denied => denied(false),
        _ => PermissionStatus::NotDetermined,
    })
}

async fn ask_for_notifications() -> StatusResult {
    // Without the user's click, browsers refuse in silence.
    if !is_in_gesture() {
        return Err(DeviceError::NeedsUserGesture);
    }
    let answer = Notification::request_permission().map_err(|error| js_error(&error))?;
    JsFuture::from(answer)
        .await
        .map_err(|error| js_error(&error))?;
    Ok(match notification_status()? {
        PermissionStatus::NotDetermined => denied(true),
        status => status,
    })
}

/// Whether the browser counts what the page does now as the user's doing. True
/// if it does not tell.
pub(crate) fn is_in_gesture() -> bool {
    web_sys::window()
        .and_then(|window| get(&window.navigator(), "userActivation"))
        .is_none_or(|state| get(&state, "isActive") != Some(JsValue::FALSE))
}

/// Whether the browser says that the user refused the permission `name` for
/// good.
pub(crate) async fn is_blocked(name: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    query(&window.navigator(), name)
        .await
        .is_some_and(|status| status.state() == PermissionState::Denied)
}

pub(crate) fn get(object: &JsValue, key: &str) -> Option<JsValue> {
    Reflect::get(object, &key.into())
        .ok()
        .filter(|value| !value.is_undefined())
}

pub(crate) fn text(object: &JsValue, key: &str) -> Option<String> {
    get(object, key)?.as_string()
}

pub(crate) fn js_error(error: &JsValue) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: text(error, "message").unwrap_or_else(|| format!("{error:?}")),
    }
}
