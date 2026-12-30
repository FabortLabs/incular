//! Windows.Graphics.Capture. A thread for each capture copies what changed
//! into textures that the renderer opens, all on the GPU.

#[path = "windows/displays.rs"]
mod displays;
#[path = "windows/gpu.rs"]
mod gpu;
#[path = "windows/recorder.rs"]
mod recorder;

use crate::{
    CaptureOptions, ScreenCapture, ScreenCaptureCapabilities, ScreenCaptureRequest, output::Output,
};
use incular_platform::{
    CapabilitySupport::{self, Supported},
    device::{DeviceError, DeviceReply, on_ui_thread, spawn, spawn_blocking},
};
use recorder::{Recorder, Signal};
use std::{
    sync::{Arc, Once},
    thread,
};
use windows::{
    Foundation::Metadata::ApiInformation,
    Graphics::Capture::{GraphicsCaptureItem, GraphicsCapturePicker, GraphicsCaptureSession},
    Win32::{
        Foundation::{E_ACCESSDENIED, HWND, LPARAM},
        System::{
            Com::CoIncrementMTAUsage,
            Threading::{GetCurrentProcessId, GetCurrentThreadId},
        },
        UI::{
            Shell::IInitializeWithWindow,
            WindowsAndMessaging::{
                EnumThreadWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
            },
        },
    },
    core::{BOOL, Error, HSTRING, Interface as _},
};
use windows_future::IAsyncOperation;

pub(crate) fn capabilities() -> ScreenCaptureCapabilities {
    let support = CapabilitySupport::from_supported(is_supported());
    ScreenCaptureCapabilities {
        start: support,
        other_apps: support,
        system_dialog: support,
        choose_display: support,
        hide_pointer: if support == Supported {
            CapabilitySupport::from_supported(can_hide_pointer())
        } else {
            support
        },
    }
}

fn is_supported() -> bool {
    start_com();
    // Windows 10 before 1903 does not know the class at all.
    GraphicsCaptureSession::IsSupported().unwrap_or(false)
}

/// Windows 10 2004 and later.
fn can_hide_pointer() -> bool {
    ApiInformation::IsPropertyPresent(
        &HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession"),
        &HSTRING::from("IsCursorCaptureEnabled"),
    )
    .unwrap_or(false)
}

/// Lets every thread call COM, for as long as the app runs.
fn start_com() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // SAFETY: has no requirements. What fails here fails again in the
        // calls that need it, with an error of their own.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

fn platform_error(error: &Error) -> DeviceError {
    DeviceError::Platform {
        code: error.code().0.into(),
        message: if error.code() == E_ACCESSDENIED {
            "Windows does not let this app capture the screen".into()
        } else {
            error.message()
        },
    }
}

pub(crate) fn answer(request: ScreenCaptureRequest) {
    // The futures of both only say when the work ended.
    match request {
        ScreenCaptureRequest::Displays { reply } => drop(spawn_blocking(move || {
            reply.send(if is_supported() {
                Ok(displays::displays())
            } else {
                Err(DeviceError::Unsupported)
            });
            Ok(())
        })),
        ScreenCaptureRequest::Start { options, reply } => {
            if !is_supported() || (!options.has_pointer && !can_hide_pointer()) {
                return reply.send(Err(DeviceError::Unsupported));
            }
            drop(spawn(async move {
                let chosen = match &options.display {
                    Some(id) => displays::item(id).map(Some),
                    None => choose().await,
                };
                match chosen {
                    Ok(Some(item)) => capture(item, options, reply),
                    Ok(None) => reply.send(Ok(None)),
                    Err(error) => reply.send(Err(error)),
                }
                Ok(())
            }));
        }
    }
}

/// Opens the system's dialog. `None` means that the user closed it.
async fn choose() -> Result<Option<GraphicsCaptureItem>, DeviceError> {
    let picked = on_ui_thread(open_dialog).await?.await;
    match picked {
        Ok(item) => Ok(Some(item)),
        // No item is a success without a result.
        Err(error) if error.code().is_ok() => Ok(None),
        Err(error) => Err(platform_error(&error)),
    }
}

fn open_dialog() -> Result<IAsyncOperation<GraphicsCaptureItem>, DeviceError> {
    let window = window().ok_or(DeviceError::Unavailable)?;
    let open = || {
        let picker = GraphicsCapturePicker::new()?;
        // SAFETY: a window of this thread.
        unsafe { picker.cast::<IInitializeWithWindow>()?.Initialize(window)? };
        picker.PickSingleItemAsync()
    };
    open().map_err(|error| platform_error(&error))
}

/// The window that the dialog belongs to: the one in use, or any of this
/// thread's.
fn window() -> Option<HWND> {
    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` leads to the value below, which outlives the
        // enumeration.
        unsafe {
            if !IsWindowVisible(window).as_bool() {
                return true.into();
            }
            *(found.0 as *mut Option<HWND>) = Some(window);
        }
        // Ends the enumeration.
        false.into()
    }
    // SAFETY: plain queries, with pointers to values that outlive them.
    unsafe {
        let front = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(front, Some(&raw mut process));
        if !front.is_invalid() && process == GetCurrentProcessId() {
            return Some(front);
        }
        let mut found = None::<HWND>;
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(visit),
            LPARAM((&raw mut found) as isize),
        );
        found
    }
}

/// Captures `item` on a thread of its own.
fn capture(
    item: GraphicsCaptureItem,
    options: CaptureOptions,
    reply: DeviceReply<Option<ScreenCapture>>,
) {
    // Without a thread, the dropped reply answers.
    drop(
        thread::Builder::new()
            .name("incular-screen-capture".into())
            .spawn(move || run(item, &options, reply)),
    );
}

/// Ends the thread when the app drops the capture.
struct Stop(Arc<Signal>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.stop();
    }
}

fn run(
    item: GraphicsCaptureItem,
    options: &CaptureOptions,
    reply: DeviceReply<Option<ScreenCapture>>,
) {
    let (output, signal) = (Output::new(), Arc::new(Signal::default()));
    let mut recorder = match Recorder::new(item, options, &output, &signal) {
        Ok(recorder) => recorder,
        Err(error) => return reply.send(Err(platform_error(&error))),
    };
    let stop = Stop(signal.clone());
    reply.send(Ok(Some(ScreenCapture::new(output.clone(), stop))));
    if let Err(error) = recorder.record() {
        output.fail(platform_error(&error));
    }
}
