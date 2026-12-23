//! Asking the application before macOS ends it.
//!
//! Quitting from the menu, the Dock or by logging out sends the application
//! delegate `applicationShouldTerminate:`. Winit owns the delegate and does not
//! implement the method, so AppKit would end the process unasked.

use objc2::{
    ffi::class_addMethod,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
use objc2_foundation::MainThreadMarker;
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

type Wake = Arc<dyn Fn() + Send + Sync>;

thread_local! {
    /// The application wants to be asked.
    static ASK: Cell<bool> = const { Cell::new(false) };
    static REQUESTED: Cell<bool> = const { Cell::new(false) };
    static WAKE: RefCell<Option<Wake>> = const { RefCell::new(None) };
}

/// Adds the missing method to the delegate's class.
pub(crate) fn install(wake: Wake) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let application = NSApplication::sharedApplication(mtm);
    let Some(delegate) = application.delegate() else {
        return;
    };
    WAKE.set(Some(wake));
    let object: &AnyObject = (*delegate).as_ref();
    let class: *const AnyClass = object.class();
    let method: extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply =
        should_terminate;
    // SAFETY: the class is registered and lives as long as the process. The
    // function has the signature AppKit documents for this selector, which the
    // type encoding spells out: an `NSUInteger` from self, the selector and
    // one object. A class that already has the method keeps its own.
    unsafe {
        let method = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply,
            Imp,
        >(method);
        class_addMethod(
            class.cast_mut(),
            sel!(applicationShouldTerminate:),
            method,
            c"Q@:@".as_ptr(),
        );
    }
    // AppKit may remember which methods its delegate had when it was set.
    application.setDelegate(None);
    application.setDelegate(Some(&delegate));
}

/// Whether the user asked to quit since the last call, and whether to hold the
/// next request back for the application to decide.
pub(crate) fn take_request(ask: bool) -> bool {
    ASK.set(ask);
    REQUESTED.take()
}

/// Ends the application at once unless it has a say in it. Then this attempt
/// is called off, as in Flutter, and the event loop exits after a yes.
extern "C-unwind" fn should_terminate(
    _delegate: &AnyObject,
    _selector: Sel,
    _sender: &AnyObject,
) -> NSApplicationTerminateReply {
    if !ASK.get() {
        return NSApplicationTerminateReply::TerminateNow;
    }
    REQUESTED.set(true);
    let wake = WAKE.with_borrow(Clone::clone);
    if let Some(wake) = wake {
        wake();
    }
    NSApplicationTerminateReply::TerminateCancel
}
