//! Hears of clipboard changes. macOS only has a counter of them, which is
//! compared when the user comes back to the app. What the app itself copies is
//! reported by `incular-desktop`.

use block2::RcBlock;
use incular_platform::{clipboard::report_change, device::DeviceError};
use objc2_app_kit::{
    NSApplicationDidBecomeActiveNotification, NSApplicationDidResignActiveNotification,
    NSPasteboard,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use std::{cell::Cell, ptr::NonNull, rc::Rc};

pub(super) fn install() {
    incular_desktop::install_device_clipboard(Some(watch));
}

/// Runs on the main thread. The observers stay until the process ends.
fn watch() -> Result<(), DeviceError> {
    let changes = || NSPasteboard::generalPasteboard().changeCount();
    let when_left = Rc::new(Cell::new(changes()));
    let left = when_left.clone();
    let on_leave = RcBlock::new(move |_: NonNull<NSNotification>| left.set(changes()));
    let on_return = RcBlock::new(move |_: NonNull<NSNotification>| {
        let now = changes();
        if when_left.replace(now) != now {
            report_change();
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: the names are constants of AppKit, which posts them on the main
    // thread, where the blocks were made; the center copies the blocks.
    unsafe {
        for (name, block) in [
            (NSApplicationDidResignActiveNotification, &on_leave),
            (NSApplicationDidBecomeActiveNotification, &on_return),
        ] {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, block);
        }
    }
    Ok(())
}
