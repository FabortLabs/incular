//! Keep DWM's unbounded wait off the thread delivering WM_SIZE.
use incular_core::time::{Duration, Instant};
use incular_desktop::PresentGate;
use raw_window_handle::RawWindowHandle;
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender, SyncSender};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, SIZE_MAXIMIZED,
            SIZE_RESTORED, SWP_HIDEWINDOW, SWP_NOSIZE, WINDOWPOS, WM_NCDESTROY, WM_SIZE,
            WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING,
        },
    },
};

type Flush = (Instant, Sender<()>);

/// A single lazy worker per event loop. If DWM stalls, neither queued
/// requests nor threads accumulate. Dropping the last sender ends the loop.
#[derive(Default)]
pub(crate) struct ResizeFlush(OnceCell<Option<SyncSender<Flush>>>);

impl ResizeFlush {
    pub(crate) fn wait_until(&self, deadline: Instant) {
        if Instant::now() >= deadline {
            return;
        }
        let Some(worker) = self.0.get_or_init(start) else {
            return;
        };
        // A late response can only satisfy its own request.
        let (done, response) = mpsc::channel();
        if worker.try_send((deadline, done)).is_ok()
            && let Some(left) = deadline.checked_duration_since(Instant::now())
        {
            let _ = response.recv_timeout(left);
        }
    }
}

fn start() -> Option<SyncSender<Flush>> {
    let (worker, requests) = mpsc::sync_channel::<Flush>(1);
    std::thread::Builder::new()
        .name("incular-dwm".into())
        .spawn(move || {
            for (deadline, done) in requests {
                if Instant::now() < deadline {
                    // SAFETY: DwmFlush has no arguments or thread affinity.
                    // Composition can be unavailable, so this is best effort.
                    let _ = unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
                }
                let _ = done.send(());
            }
        })
        .ok()?;
    Some(worker)
}

const RESIZE_SUBCLASS: usize = 0x494E_4352;
/// Everything a size change waits for before it applies: a frame of the new
/// size, then DWM.
const RESIZE_LIMIT: Duration = Duration::from_millis(100);

struct Aligner {
    flush: Rc<ResizeFlush>,
    gate: Option<Arc<PresentGate>>,
}

/// Makes each size change of `window` reach the screen with its picture.
///
/// DWM composes the window's rectangle and its swapchain as it finds them. If
/// it does so between the two changing, the old picture shows in the new
/// rectangle. So Winit hears of a new size before it applies, the host draws
/// it and holds the frame at `gate`, and the size waits here until DWM has
/// just composed. Then both change at once, with an interval to spare.
pub(crate) fn align(
    flush: &Rc<ResizeFlush>,
    window: &winit::window::Window,
    gate: Option<&Arc<PresentGate>>,
) {
    let RawWindowHandle::Win32(handle) =
        incular_desktop::winit_adapter::raw_window_handles(window).window
    else {
        return;
    };
    let aligner = Rc::into_raw(Rc::new(Aligner {
        flush: Rc::clone(flush),
        gate: gate.cloned(),
    }));
    // SAFETY: the window is alive on this thread. Its procedure owns the
    // count behind `aligner` and releases it when the window is destroyed.
    unsafe {
        if SetWindowSubclass(
            handle.hwnd.get(),
            Some(align_procedure),
            RESIZE_SUBCLASS,
            aligner as usize,
        ) == 0
        {
            drop(Rc::from_raw(aligner));
        }
    }
}

unsafe extern "system" fn align_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let data = data as *const Aligner;
    // SAFETY: forwards this very message along the subclass chain.
    let forward = || unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        WM_WINDOWPOSCHANGING => {
            // First, because the rest of the chain may still change the size.
            let result = forward();
            // SAFETY: Windows passes a WINDOWPOS that lives for the length of
            // this message.
            if let Some(size) = next_client_size(window, unsafe { &*(lparam as *const WINDOWPOS) })
            {
                // SAFETY: `data` lives until WM_NCDESTROY. The count taken
                // here outlives a window destroyed while it is drawn.
                let aligner = unsafe {
                    Rc::increment_strong_count(data);
                    Rc::from_raw(data)
                };
                let deadline = Instant::now() + RESIZE_LIMIT;
                if let Some(gate) = &aligner.gate {
                    gate.announce(|| report_size(window, size));
                }
                aligner.flush.wait_until(deadline);
            }
            result
        }
        WM_WINDOWPOSCHANGED => {
            // SAFETY: `data` lives until WM_NCDESTROY.
            let held = unsafe { &(*data).gate }
                .as_ref()
                .filter(|gate| gate.is_holding());
            let Some(gate) = held else {
                return forward();
            };
            gate.open();
            let result = forward();
            // Windows reports only a size that changed. If this one did not
            // after all, the frame drawn for it has to be replaced.
            if let Some(client) = client_size(window) {
                report_size(window, client);
            }
            result
        }
        WM_NCDESTROY => {
            // SAFETY: removes exactly the subclass this procedure serves, and
            // with it the count that `align` gave away.
            unsafe {
                RemoveWindowSubclass(window, Some(align_procedure), RESIZE_SUBCLASS);
                drop(Rc::from_raw(data));
            }
            forward()
        }
        _ => forward(),
    }
}

/// Sends the rest of the chain, which ends at Winit, the message Windows
/// sends for a new client size.
fn report_size(window: HWND, (width, height): (i32, i32)) {
    let size = (height as u32) << 16 | (width as u32 & 0xFFFF);
    // SAFETY: the window is alive on this thread and WM_SIZE has no pointers.
    unsafe {
        let kind = if IsZoomed(window) != 0 {
            SIZE_MAXIMIZED
        } else {
            SIZE_RESTORED
        };
        DefSubclassProc(window, WM_SIZE, kind as WPARAM, size as LPARAM);
    }
}

fn client_size(window: HWND) -> Option<(i32, i32)> {
    let mut client = EMPTY;
    // SAFETY: the window is alive on this thread and `client` is writable.
    (unsafe { GetClientRect(window, &mut client) } != 0).then_some((client.right, client.bottom))
}

/// The client size a visible window is about to get, if it changes. This
/// assumes that the frame around it stays the same. Where it does not, as in
/// maximizing, Windows reports the right size afterwards.
fn next_client_size(window: HWND, next: &WINDOWPOS) -> Option<(i32, i32)> {
    if next.flags & (SWP_NOSIZE | SWP_HIDEWINDOW) != 0 {
        return None;
    }
    let mut outer = EMPTY;
    // SAFETY: the window is alive on this thread and `outer` is writable.
    let visible = unsafe {
        IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            && GetWindowRect(window, &mut outer) != 0
    };
    if !visible {
        return None;
    }
    let (width, height) = client_size(window)?;
    let grown = (
        next.cx - (outer.right - outer.left),
        next.cy - (outer.bottom - outer.top),
    );
    let size = (width + grown.0, height + grown.1);
    (grown != (0, 0) && size.0 > 0 && size.1 > 0).then_some(size)
}

const EMPTY: RECT = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

#[cfg(test)]
#[path = "../tests/unit/resize.rs"]
mod tests;
