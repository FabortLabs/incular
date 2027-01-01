//! AppKit's print panel, over a page view of PDFKit. It prints text and shapes
//! as they are in the PDF.

use crate::{PrintCapabilities, PrintJob, PrintOutcome, PrintRequest, outcome::platform};
use block2::RcBlock;
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, DeviceReply, post_to_ui_thread},
};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::Bool, sel,
};
use objc2_app_kit::{NSApplication, NSPrintInfo, NSPrintOperation, NSWindow};
use objc2_foundation::{NSCopying as _, NSData, NSObject, NSOperationQueue, NSString};
use objc2_pdf_kit::{PDFDocument, PDFPrintScalingMode};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr,
};

pub(crate) const CAPABILITIES: PrintCapabilities = PrintCapabilities {
    print: Supported,
    reports_outcome: Supported,
};

thread_local! {
    /// Who waits for the open sheets, which do not keep them.
    static OPEN: RefCell<Vec<Retained<Listener>>> = const { RefCell::new(Vec::new()) };
}

struct ListenerIvars {
    reply: Cell<Option<DeviceReply<PrintOutcome>>>,
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this one does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularPrintListener"]
    #[ivars = ListenerIvars]
    struct Listener;

    impl Listener {
        #[unsafe(method(printOperationDidRun:success:contextInfo:))]
        fn did_run(&self, _operation: &NSPrintOperation, success: Bool, _context: *mut c_void) {
            if let Some(reply) = self.ivars().reply.take() {
                reply.send(Ok(outcome(success.as_bool())));
            }
            // AppKit still uses it until it returns to its loop.
            let this: *const Self = self;
            let finished = OPEN.with_borrow_mut(|open| {
                let index = open.iter().position(|open| ptr::eq(&raw const **open, this))?;
                Some(open.swap_remove(index))
            });
            if let Some(finished) = finished {
                let _ = Retained::autorelease_ptr(finished);
            }
        }
    }
);

impl Listener {
    fn new(reply: DeviceReply<PrintOutcome>, main_thread: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(ListenerIvars {
            reply: Cell::new(Some(reply)),
        });
        // SAFETY: the initializer of `NSObject`.
        unsafe { msg_send![super(this), init] }
    }
}

/// AppKit says false for a cancelled job, and also for the rare one that
/// failed after it told the user why.
const fn outcome(success: bool) -> PrintOutcome {
    if success {
        PrintOutcome::Sent
    } else {
        PrintOutcome::Cancelled
    }
}

pub(crate) fn answer(request: PrintRequest) {
    let PrintRequest::Print { job, reply } = request;
    post_to_ui_thread(move || {
        // UI work runs inside winit's handler. The panel changes the focus, and
        // without a window it runs a loop of its own, so it has to wait for
        // the next turn of the main loop: winit can then handle events as
        // usual while it is open.
        let work = Cell::new(Some((job, reply)));
        let open = RcBlock::new(move || {
            if let Some((job, reply)) = work.take() {
                let main_thread = MainThreadMarker::new().expect("the main queue");
                open(&job, reply, main_thread);
            }
        });
        // SAFETY: the job and the reply may move between threads, and the queue
        // runs the block once, on this thread.
        unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&open) };
    });
}

fn open(job: &PrintJob, reply: DeviceReply<PrintOutcome>, main_thread: MainThreadMarker) {
    let operation = match operation(job, main_thread) {
        Ok(operation) => operation,
        Err(error) => return reply.send(Err(error)),
    };
    let Some(window) = window(main_thread) else {
        // Blocks this call, but not the main loop, which the panel runs.
        return reply.send(Ok(outcome(operation.runOperation())));
    };
    // A sheet: it belongs to one window, the others stay usable, and the call
    // returns at once.
    let listener = Listener::new(reply, main_thread);
    OPEN.with_borrow_mut(|open| open.push(listener.clone()));
    // SAFETY: the listener has the method, with the arguments AppKit documents
    // for it, and stays in `OPEN` until it was called. There is no context.
    unsafe {
        operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            &window,
            Some(&listener),
            Some(sel!(printOperationDidRun:success:contextInfo:)),
            ptr::null_mut(),
        );
    }
}

fn operation(
    job: &PrintJob,
    main_thread: MainThreadMarker,
) -> Result<Retained<NSPrintOperation>, DeviceError> {
    let refused = |message: &str| platform(0, message.into());
    let data = NSData::with_bytes(job.pdf());
    // SAFETY: a plain initializer.
    let document = unsafe { PDFDocument::initWithData(PDFDocument::alloc(), &data) }
        .ok_or_else(|| refused("macOS cannot read this PDF"))?;
    // SAFETY: plain getters.
    if unsafe { document.isLocked() || !document.allowsPrinting() } {
        return Err(refused("this PDF is protected against printing"));
    }

    // A copy, so that the app's own settings stay as they are.
    let info = NSPrintInfo::sharedPrintInfo().copy();
    // The pages have their own margins.
    info.setTopMargin(0.0);
    info.setBottomMargin(0.0);
    info.setLeftMargin(0.0);
    info.setRightMargin(0.0);
    // SAFETY: a plain call on the main thread. The operation keeps the
    // document.
    let operation = unsafe {
        document.printOperationForPrintInfo_scalingMode_autoRotate(
            Some(&info),
            PDFPrintScalingMode::PageScaleDownToFit,
            true,
            main_thread,
        )
    }
    .ok_or_else(|| refused("macOS cannot print this PDF"))?;
    operation.setJobTitle(Some(&NSString::from_str(job.name())));
    Ok(operation)
}

/// The window the user works in, or any other of the app.
fn window(main_thread: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let application = NSApplication::sharedApplication(main_thread);
    application
        .keyWindow()
        .or_else(|| application.mainWindow())
        .or_else(|| {
            application
                .orderedWindows()
                .iter()
                .find(|window| window.isVisible() && !window.isMiniaturized())
        })
}
