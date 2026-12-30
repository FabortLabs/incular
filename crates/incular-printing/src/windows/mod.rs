//! The print window of Windows. Windows prints no PDF by itself, so its own
//! PDF reader draws the pages for the printer, as text and shapes.
//!
//! One thread does all of it and may wait, except for the window, which has a
//! thread of its own: it wants another kind of COM apartment, and on the UI
//! thread its message loop would hold up the app's frames.

mod dialog;
mod draw;
mod job;

#[cfg(test)]
pub(crate) use draw::Printer;

use crate::{PrintCapabilities, PrintJob, PrintOutcome, PrintRequest, outcome::platform};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, post_to_ui_thread, spawn_blocking},
};
use std::thread;
use windows::{
    Data::Pdf::PdfDocument,
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{HWND, LPARAM},
        System::{
            Com::{
                COINIT, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx,
                CoUninitialize,
            },
            Threading::GetCurrentThreadId,
        },
        UI::{
            Input::KeyboardAndMouse::GetActiveWindow,
            WindowsAndMessaging::{EnumThreadWindows, IsWindowVisible},
        },
    },
    core::{BOOL, HSTRING},
};

pub(crate) const CAPABILITIES: PrintCapabilities = PrintCapabilities {
    print: Supported,
    reports_outcome: Supported,
};

pub(crate) fn answer(request: PrintRequest) {
    let PrintRequest::Print { job, reply } = request;
    post_to_ui_thread(move || {
        let Some(owner) = window() else {
            return reply.send(Err(DeviceError::Unavailable));
        };
        // The future of `spawn_blocking` only says when the work ended.
        drop(spawn_blocking(move || {
            reply.send(print(&job, owner));
            Ok(())
        }));
    });
}

/// The app's window, to open the print window over. It may go to another
/// thread, where Windows checks whether it still exists.
#[derive(Clone, Copy)]
pub(crate) struct Owner(isize);

fn print(job: &PrintJob, owner: Owner) -> Result<PrintOutcome, DeviceError> {
    let _apartment = Apartment::enter(COINIT_MULTITHREADED).map_err(platform_error)?;
    let document = open(job.pdf()).map_err(platform_error)?;
    let count = document.PageCount().map_err(platform_error)?;
    let choice = thread::scope(|scope| {
        thread::Builder::new()
            .name("incular-print".into())
            .spawn_scoped(scope, || {
                let _apartment = Apartment::enter(COINIT_APARTMENTTHREADED)?;
                dialog::ask(owner, count)
            })
            .map_err(|error| platform(0, error.to_string()))?
            .join()
            // It panicked.
            .map_err(|_| DeviceError::Stopped)?
            .map_err(platform_error)
    })?;
    match choice {
        Some(choice) => job::send(&document, &HSTRING::from(job.name()), &choice),
        None => Ok(PrintOutcome::Cancelled),
    }
}

/// Fails for a broken PDF, and for one with a password.
pub(crate) fn open(pdf: &[u8]) -> windows::core::Result<PdfDocument> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(pdf)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    PdfDocument::LoadFromStreamAsync(&stream)?.join()
}

/// COM on this thread, until dropped.
pub(crate) struct Apartment;

impl Apartment {
    pub(crate) fn enter(kind: COINIT) -> windows::core::Result<Self> {
        // SAFETY: `drop` makes the other half of the call, on this thread: the
        // callers keep the result in a local that outlives their COM objects.
        unsafe { CoInitializeEx(None, kind) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: see `enter`.
        unsafe { CoUninitialize() };
    }
}

/// The window the user works in, or any other of the app. On the UI thread.
fn window() -> Option<Owner> {
    unsafe extern "system" fn take_visible(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: Windows passes a live window.
        if !unsafe { IsWindowVisible(window) }.as_bool() {
            return true.into();
        }
        // SAFETY: `found` is the pointer below, valid during the enumeration.
        unsafe { *(found.0 as *mut Option<HWND>) = Some(window) };
        false.into()
    }

    // SAFETY: no arguments.
    let active = unsafe { GetActiveWindow() };
    if !active.is_invalid() {
        return Some(Owner(active.0 as isize));
    }
    let mut found: Option<HWND> = None;
    // SAFETY: the callback only runs during the call and writes a live local.
    // The result only tells whether it stopped early.
    let _ = unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(take_visible),
            LPARAM(&raw mut found as isize),
        )
    };
    found.map(|window| Owner(window.0 as isize))
}

fn platform_error(error: windows::core::Error) -> DeviceError {
    platform(error.code().0.into(), error.message())
}
