//! What belongs to the app's icon in the Dock: the menu with its shortcuts and
//! the badge. And the App Store's review prompt.

use incular_platform::{
    CapabilitySupport,
    badge::{self, Capabilities as BadgeCapabilities},
    device::{DeviceError, post_to_ui_thread},
    icon_shortcuts::{self, Capabilities as ShortcutCapabilities, Item},
    store_review::{self, Capabilities as ReviewCapabilities},
};
use objc2::{rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSString};
#[allow(deprecated, reason = "its successor is for Swift only")]
use objc2_store_kit::SKStoreReviewController;
use std::cell::RefCell;
use url::Url;

#[derive(Default)]
struct Shortcuts {
    declared: Vec<Item>,
    set: Vec<Item>,
}

thread_local! {
    static SHORTCUTS: RefCell<Shortcuts> = RefCell::default();
}

/// On the main thread.
pub(super) fn install(declared: &[Item]) {
    let supported = CapabilitySupport::Supported;
    SHORTCUTS.with_borrow_mut(|shortcuts| shortcuts.declared = declared.to_vec());
    icon_shortcuts::install_host(ShortcutCapabilities::new(supported), |items, reply| {
        post_to_ui_thread(move || {
            SHORTCUTS.with_borrow_mut(|shortcuts| shortcuts.set = items);
            reply.send(Ok(()));
        });
    });
    badge::install_host(BadgeCapabilities::new(supported), |number, reply| {
        post_to_ui_thread(move || reply.send(show_badge(number)));
    });
    store_review::install_host(ReviewCapabilities::new(supported), |reply| {
        post_to_ui_thread(move || {
            // SAFETY: on the main thread, and it takes no arguments.
            #[allow(deprecated, reason = "its successor is for Swift only")]
            unsafe {
                SKStoreReviewController::requestReview();
            }
            reply.send(Ok(()));
        });
    });
}

fn show_badge(number: u32) -> Result<(), DeviceError> {
    let mtm = MainThreadMarker::new().ok_or(DeviceError::Unavailable)?;
    let label = (number > 0).then(|| NSString::from_str(&number.to_string()));
    NSApplication::sharedApplication(mtm)
        .dockTile()
        .setBadgeLabel(label.as_deref());
    Ok(())
}

/// The menu that the Dock shows above its own entries, or `None` without
/// shortcuts. `delegate` opens them with its `incularOpenShortcut:`.
pub(super) fn dock_menu(delegate: &AnyObject) -> Option<Retained<NSMenu>> {
    let mtm = MainThreadMarker::new()?;
    SHORTCUTS.with_borrow(|shortcuts| {
        let items = shortcuts.declared.iter().chain(&shortcuts.set);
        let mut items = items.peekable();
        items.peek()?;
        let menu = NSMenu::new(mtm);
        for item in items {
            let entry = NSMenuItem::new(mtm);
            entry.setTitle(&NSString::from_str(&item.title));
            // SAFETY: the delegate has this method, which takes the entry, and
            // lives as long as the application. The entry keeps the link.
            unsafe {
                entry.setTarget(Some(delegate));
                entry.setAction(Some(sel!(incularOpenShortcut:)));
                entry.setRepresentedObject(Some(&NSString::from_str(item.link.as_str())));
            }
            menu.addItem(&entry);
        }
        Some(menu)
    })
}

/// The link of an entry of [`dock_menu`].
pub(super) fn link_of(entry: &NSMenuItem) -> Option<Url> {
    let link = entry.representedObject()?.downcast::<NSString>().ok()?;
    Url::parse(&link.to_string()).ok()
}
