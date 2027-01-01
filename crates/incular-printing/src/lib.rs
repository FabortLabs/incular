//! Prints a finished PDF through the system's own print window, with the same
//! call on every platform.
//!
//! [`print()`] opens the window, where the user picks the printer, the pages and
//! the copies. A closed window is [`PrintOutcome::Cancelled`], not an error.
//!
//! ```
//! use incular_platform::device::DeviceError;
//! use incular_printing::{self as printing, PrintJob, PrintOutcome};
//!
//! async fn print_invoice(pdf: Vec<u8>) -> Result<(), DeviceError> {
//!     if printing::print(PrintJob::new("Invoice 7", pdf)).await? == PrintOutcome::Cancelled {
//!         println!("not printed");
//!     }
//!     Ok(())
//! }
//! ```
//!
//! The functions need no context and may be called from any thread. No system
//! asks for a permission.

mod job;
mod layout;
mod outcome;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "ios", path = "ios.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "windows", path = "windows/mod.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;

#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod tests;

pub use job::PrintJob;

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::sync::Once;

/// How the print window closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PrintOutcome {
    /// The system took the job. The printer may still run out of paper.
    Sent,
    /// The user closed the window without printing.
    Cancelled,
    /// The system doesn't say which of the two it was.
    Unknown,
}

/// What the system can do, whether or not there is a printer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PrintCapabilities {
    /// [`print()`] works.
    pub print: CapabilitySupport,
    /// [`print()`] tells a sent job from a cancelled one. Browsers don't: they
    /// always answer [`PrintOutcome::Unknown`], perhaps while the window is
    /// still open.
    pub reports_outcome: CapabilitySupport,
}

/// What this platform can do. Asks neither the device nor the user.
#[must_use]
pub const fn capabilities() -> PrintCapabilities {
    system::CAPABILITIES
}

/// Opens the system's print window for `job`.
///
/// Answers [`DeviceError::Platform`] at once if the job is no PDF, and
/// [`DeviceError::Unavailable`] where the device or its system cannot print.
/// Dropping the future gives up the answer, but the window stays.
///
/// Browsers want the call in a click handler.
pub fn print(job: impl Into<PrintJob>) -> DeviceFuture<PrintOutcome> {
    let job = job.into();
    // Print windows show an empty page for other data, or none at all.
    if !job.is_pdf() {
        return DeviceFuture::ready(Err(DeviceError::Platform {
            code: 0,
            message: format!(
                "\"{}\" is not a PDF: the data does not start with %PDF-",
                job.name()
            ),
        }));
    }
    host().ask(|reply| PrintRequest::Print { job, reply })
}

/// What an application asks of the system, or of a [`fake`].
#[derive(Debug)]
#[non_exhaustive]
pub enum PrintRequest {
    Print {
        job: PrintJob,
        reply: DeviceReply<PrintOutcome>,
    },
}

impl PrintRequest {
    pub fn answer(self, result: Result<PrintOutcome, DeviceError>) {
        match self {
            Self::Print { reply, .. } => reply.send(result),
        }
    }
}

static HOST: DeviceHost<PrintRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<PrintRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(system::answer));
    &HOST
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_printing::{self as printing, PrintOutcome};
///
/// let _closed = printing::fake(|request| request.answer(Ok(PrintOutcome::Cancelled)));
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(PrintRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
