//! What belongs to the app's icon: shortcuts and the badge. And the App Store's
//! review prompt.

use super::with_shell;
use incular_platform::{
    CapabilitySupport,
    badge::{self, Capabilities as BadgeCapabilities},
    device::{DeviceError, post_to_ui_thread, spawn},
    icon_shortcuts::{self, Capabilities as ShortcutCapabilities, Item},
    links::Url,
    permissions::{self, Permission},
    store_review::{self, Capabilities as ReviewCapabilities},
};
use objc2::{AnyThread as _, ClassType as _, msg_send, rc::Retained};
use objc2_foundation::{MainThreadMarker, NSArray, NSString};
#[allow(deprecated, reason = "its successor is for Swift only")]
use objc2_store_kit::SKStoreReviewController;
use objc2_ui_kit::{UIApplication, UIApplicationShortcutItem};

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    icon_shortcuts::install_host(ShortcutCapabilities::new(supported), |items, reply| {
        post_to_ui_thread(move || reply.send(set_shortcuts(&items)));
    });
    badge::install_host(BadgeCapabilities::new(supported), |number, reply| {
        drop(spawn(async move {
            // iOS shows no badge, and no error, without the permission.
            let status = permissions::status(Permission::Notifications).await;
            match status.and_then(|status| status.require(Permission::Notifications)) {
                Ok(()) => post_to_ui_thread(move || reply.send(show_badge(number))),
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        }));
    });
    store_review::install_host(ReviewCapabilities::new(supported), |reply| {
        post_to_ui_thread(move || reply.send(ask_for_review()));
    });
}

fn application() -> Result<Retained<UIApplication>, DeviceError> {
    let mtm = MainThreadMarker::new().ok_or(DeviceError::Unavailable)?;
    Ok(UIApplication::sharedApplication(mtm))
}

/// The type of each is its link, as it is in `Info.plist`.
fn set_shortcuts(items: &[Item]) -> Result<(), DeviceError> {
    let items: Vec<_> = items
        .iter()
        .map(|item| {
            UIApplicationShortcutItem::initWithType_localizedTitle(
                UIApplicationShortcutItem::alloc(),
                &NSString::from_str(item.link.as_str()),
                &NSString::from_str(&item.title),
            )
        })
        .collect();
    application()?.setShortcutItems(Some(&NSArray::from_retained_slice(&items)));
    Ok(())
}

/// Follows the link of a shortcut. Says whether it has one.
pub(super) fn follow(item: &UIApplicationShortcutItem) -> bool {
    let link = Url::parse(&item.r#type().to_string());
    if let Ok(link) = link {
        with_shell(|shell| shell.engine.open_links([link]));
        true
    } else {
        false
    }
}

fn show_badge(number: u32) -> Result<(), DeviceError> {
    #[allow(
        deprecated,
        reason = "its successor needs iOS 16, and the notification center with it"
    )]
    application()?.setApplicationIconBadgeNumber(isize::try_from(number).unwrap_or(isize::MAX));
    Ok(())
}

fn ask_for_review() -> Result<(), DeviceError> {
    let scene = super::view()
        .and_then(|view| view.window())
        .and_then(|window| window.windowScene())
        .ok_or(DeviceError::Unavailable)?;
    // SAFETY: a class method that takes a `UIWindowScene`, on the main thread.
    // The bindings leave out what needs UIKit.
    #[allow(deprecated, reason = "its successor is for Swift only")]
    unsafe {
        let store = SKStoreReviewController::class();
        let () = msg_send![store, requestReviewInScene: &*scene];
    }
    Ok(())
}
