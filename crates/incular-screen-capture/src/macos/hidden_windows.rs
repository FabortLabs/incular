//! Leaves the windows out of a display's pictures that the app itself hides.
//! ScreenCaptureKit shows them since macOS 15.4, unless it is told of each.

use super::{
    Receiver, Sent, platform_error,
    sck::{SCContentFilter, SCShareableContent},
};
use block2::RcBlock;
use incular_platform::{WINDOW_SHARING_CHANGED, device::DeviceError};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker,
    rc::{Retained, Weak},
};
use objc2_app_kit::{NSApplication, NSWindowSharingType};
use objc2_foundation::{NSArray, NSError, NSNotification, NSNotificationCenter, NSString};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    sync::atomic::Ordering,
};

/// A capture of a display.
struct Followed {
    display: String,
    hidden: Vec<u32>,
    receiver: Weak<Receiver>,
}

thread_local! {
    static FOLLOWED: RefCell<Vec<Followed>> = const { RefCell::new(Vec::new()) };
    static IS_OBSERVING: Cell<bool> = const { Cell::new(false) };
}

/// The app's windows that hide from captures. Main thread.
pub(super) fn list() -> Vec<u32> {
    let Some(main_thread) = MainThreadMarker::new() else {
        return Vec::new();
    };
    NSApplication::sharedApplication(main_thread)
        .windows()
        .iter()
        .filter(|window| window.sharingType() == NSWindowSharingType::None)
        // A window that never showed has no number.
        .filter_map(|window| u32::try_from(window.windowNumber()).ok())
        .collect()
}

/// Makes the filter for a display without the `hidden` windows. `done` may run
/// on any thread.
pub(super) fn filter(
    display: String,
    hidden: Vec<u32>,
    done: impl FnOnce(Result<Retained<SCContentFilter>, DeviceError>) + Send + 'static,
) {
    let waiting = Cell::new(Some(done));
    let found = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            let Some(done) = waiting.take() else {
                return;
            };
            // SAFETY: the system passes live objects or null.
            let (content, error) = unsafe { (content.as_ref(), error.as_ref()) };
            let Some(content) = content else {
                return done(Err(error.map_or(DeviceError::Unavailable, platform_error)));
            };
            // SAFETY: plain getters, and an initializer with live objects.
            let filter = unsafe {
                let windows: Vec<_> = content
                    .windows()
                    .iter()
                    .filter(|window| hidden.contains(&window.windowID()))
                    .collect();
                content
                    .displays()
                    .iter()
                    .find(|found| found.displayID().to_string() == display)
                    .map(|found| {
                        SCContentFilter::initWithDisplay_excludingWindows(
                            SCContentFilter::alloc(),
                            &found,
                            &NSArray::from_retained_slice(&windows),
                        )
                    })
            };
            done(filter.ok_or(DeviceError::Unavailable));
        },
    );
    // SAFETY: the block takes what the method says, and may run on any thread
    // because all it holds is `Send`.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&found) };
}

/// Keeps a capture in line with the app's windows while it runs. Main thread.
pub(super) fn follow(display: String, hidden: Vec<u32>, receiver: &Retained<Receiver>) {
    FOLLOWED.with_borrow_mut(|followed| {
        followed.push(Followed {
            display,
            hidden,
            receiver: Weak::from_retained(receiver),
        });
    });
    if !IS_OBSERVING.replace(true) {
        let changed = RcBlock::new(|_: NonNull<NSNotification>| update());
        // SAFETY: a name of our own, which the app posts on the main thread,
        // and a block that takes what the center hands it. The app listens for
        // as long as it runs.
        unsafe {
            let _ = NSNotificationCenter::defaultCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(&NSString::from_str(WINDOW_SHARING_CHANGED)),
                    None,
                    None,
                    &changed,
                );
        }
    }
    // A window may have changed since `hidden` was asked for.
    update();
}

/// Tells each capture of the windows that are hidden now.
fn update() {
    let hidden = list();
    FOLLOWED.with_borrow_mut(|followed| {
        followed.retain_mut(|capture| {
            let receiver = capture
                .receiver
                .load()
                .filter(|receiver| receiver.ivars().stream().is_some());
            let Some(receiver) = receiver else {
                return false;
            };
            if capture.hidden != hidden {
                capture.hidden.clone_from(&hidden);
                change(&receiver, capture.display.clone(), hidden.clone());
            }
            true
        });
    });
}

fn change(receiver: &Retained<Receiver>, display: String, hidden: Vec<u32>) {
    // No picture counts until the system has taken the change.
    let change = receiver
        .ivars()
        .filters_asked
        .fetch_add(1, Ordering::AcqRel)
        + 1;
    let receiver = Sent(receiver.clone());
    filter(display, hidden, move |filter| {
        let receiver = receiver;
        let ivars = receiver.0.ivars();
        if ivars.filters_asked.load(Ordering::Acquire) != change {
            // A later change has the list that counts.
            return;
        }
        let stream = ivars.stream().as_ref().map(|stream| stream.0.clone());
        let (Some(stream), Ok(filter)) = (stream, filter) else {
            return ivars.output.fail(DeviceError::Unavailable);
        };
        let (output, filters_taken) = (ivars.output.clone(), ivars.filters_taken.clone());
        let taken = RcBlock::new(move |error: *mut NSError| {
            if error.is_null() {
                filters_taken.store(change, Ordering::Release);
            } else {
                output.fail(DeviceError::Unavailable);
            }
        });
        // SAFETY: the block takes what the method says, and may run on any
        // thread.
        unsafe { stream.updateContentFilter_completionHandler(&filter, Some(&taken)) };
    });
}
