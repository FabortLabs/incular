//! `UIPrintInteractionController`, the print sheet of iPhones and iPads. It
//! takes the PDF as it is.

use crate::{PrintCapabilities, PrintJob, PrintOutcome, PrintRequest, outcome::platform};
use block2::RcBlock;
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, DeviceReply, post_to_ui_thread},
};
use objc2::{MainThreadMarker, runtime::Bool};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSData, NSError, NSString};
use objc2_ui_kit::{
    UIDevice, UIPrintInfo, UIPrintInfoOutputType, UIPrintInteractionController,
    UIUserInterfaceIdiom,
};
use std::{cell::Cell, ptr::NonNull, rc::Rc};

pub(crate) const CAPABILITIES: PrintCapabilities = PrintCapabilities {
    print: Supported,
    reports_outcome: Supported,
};

thread_local! {
    /// The app has one print controller, whose job must not change while its
    /// sheet is open.
    static IS_OPEN: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn answer(request: PrintRequest) {
    let PrintRequest::Print { job, reply } = request;
    post_to_ui_thread(move || {
        let main_thread = MainThreadMarker::new().expect("UI work runs on the main thread");
        open(&job, reply, main_thread);
    });
}

fn open(job: &PrintJob, reply: DeviceReply<PrintOutcome>, main_thread: MainThreadMarker) {
    if !UIPrintInteractionController::isPrintingAvailable(main_thread) {
        return reply.send(Err(DeviceError::Unavailable));
    }
    if IS_OPEN.get() {
        return reply.send(Err(DeviceError::Busy));
    }
    let pdf = NSData::with_bytes(job.pdf());
    // Also false for a PDF with a password.
    if !UIPrintInteractionController::canPrintData(&pdf, main_thread) {
        return reply.send(Err(platform(0, "iOS cannot print this PDF".into())));
    }
    let Some(view) =
        incular_ios::native::view_controller(main_thread).and_then(|controller| controller.view())
    else {
        return reply.send(Err(DeviceError::Unavailable));
    };

    let info = UIPrintInfo::printInfo(main_thread);
    info.setJobName(&NSString::from_str(job.name()));
    info.setOutputType(UIPrintInfoOutputType::General);
    let controller = UIPrintInteractionController::sharedPrintController(main_thread);
    controller.setPrintInfo(Some(&info));
    // SAFETY: data is one of the types it takes.
    unsafe { controller.setPrintingItem(Some(&pdf)) };

    // Called once, on the main thread, unless the sheet does not open.
    let reply = Rc::new(Cell::new(Some(reply)));
    let unopened = reply.clone();
    let done = RcBlock::new(
        move |controller: NonNull<UIPrintInteractionController>,
              is_sent: Bool,
              error: *mut NSError| {
            IS_OPEN.set(false);
            // SAFETY: the controller that calls this is alive, and it takes
            // no item too. Otherwise it would keep the PDF.
            unsafe { controller.as_ref().setPrintingItem(None) };
            // SAFETY: null, or an error that lives through this call.
            let error = unsafe { error.as_ref() };
            if let Some(reply) = reply.take() {
                reply.send(match error {
                    Some(error) => Err(platform(
                        error.code() as i64,
                        error.localizedDescription().to_string(),
                    )),
                    None if is_sent.as_bool() => Ok(PrintOutcome::Sent),
                    None => Ok(PrintOutcome::Cancelled),
                });
            }
        },
    );
    IS_OPEN.set(true);
    let done = RcBlock::as_ptr(&done);
    let is_ipad =
        UIDevice::currentDevice(main_thread).userInterfaceIdiom() == UIUserInterfaceIdiom::Pad;
    let is_open = if is_ipad {
        // It opens a bubble beside a place, here the middle of the app.
        let bounds = view.bounds();
        let middle = CGRect::new(
            CGPoint::new(
                bounds.origin.x + bounds.size.width / 2.0,
                bounds.origin.y + bounds.size.height / 2.0,
            ),
            CGSize::new(1.0, 1.0),
        );
        // SAFETY: a block of the right type, which the controller copies.
        unsafe {
            controller.presentFromRect_inView_animated_completionHandler(middle, &view, true, done)
        }
    } else {
        // SAFETY: a block of the right type, which the controller copies.
        unsafe { controller.presentAnimated_completionHandler(true, done) }
    };
    if !is_open {
        IS_OPEN.set(false);
        if let Some(reply) = unopened.take() {
            reply.send(Err(DeviceError::Unavailable));
        }
    }
}
