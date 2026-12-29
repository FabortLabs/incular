//! Keep DWM's unbounded wait off the thread delivering WM_SIZE.
use incular_core::time::{Duration, Instant};
use raw_window_handle::RawWindowHandle;
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender, SyncSender};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetWindowRect, IsIconic, IsWindowVisible, SWP_HIDEWINDOW, SWP_NOSIZE, WINDOWPOS,
            WM_NCDESTROY, WM_WINDOWPOSCHANGING,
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
/// Several frames of a busy compositor, but too short for a stalled one to
/// make the window seem frozen.
const ALIGN_LIMIT: Duration = Duration::from_millis(100);

/// Holds back each size change of `window` until DWM has just composed. The
/// new rectangle and the frame drawn for it then have a whole interval to
/// reach the next composition together. Without this, a composition that
/// falls between the two shows the old picture in the new rectangle.
pub(crate) fn align(flush: &Rc<ResizeFlush>, window: &winit::window::Window) {
    let RawWindowHandle::Win32(handle) =
        incular_desktop::winit_adapter::raw_window_handles(window).window
    else {
        return;
    };
    if !rz('a') {
        return;
    }
    let flush = Rc::into_raw(Rc::clone(flush));
    // SAFETY: the window is alive on this thread. Its procedure owns the
    // count behind `flush` and releases it when the window is destroyed.
    unsafe {
        if SetWindowSubclass(
            handle.hwnd.get(),
            Some(align_procedure),
            RESIZE_SUBCLASS,
            flush as usize,
        ) == 0
        {
            drop(Rc::from_raw(flush));
        }
    }
}

unsafe extern "system" fn align_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    flush: usize,
) -> LRESULT {
    let flush = flush as *const ResizeFlush;
    // SAFETY: forwards this very message along the subclass chain.
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        // Last, because the rest of the chain may still change the size.
        WM_WINDOWPOSCHANGING => {
            // SAFETY: Windows passes a WINDOWPOS that lives for the length of
            // this message, and `flush` lives as long as the window.
            unsafe {
                if changes_visible_size(window, &*(lparam as *const WINDOWPOS)) {
                    let start = Instant::now();
                    (*flush).wait_until(start + ALIGN_LIMIT);
                    if rz('b') {
                        let end = Instant::now() + Duration::from_millis(4);
                        while Instant::now() < end {}
                    }
                    if rz('t') {
                        eprintln!("RZ align {:?}", start.elapsed());
                    }
                }
            }
        }
        WM_NCDESTROY => {
            // SAFETY: removes exactly the subclass this procedure serves, and
            // with it the only copy of the pointer `align` gave away.
            unsafe {
                RemoveWindowSubclass(window, Some(align_procedure), RESIZE_SUBCLASS);
                drop(Rc::from_raw(flush));
            }
        }
        _ => {}
    }
    result
}

fn changes_visible_size(window: HWND, next: &WINDOWPOS) -> bool {
    if next.flags & (SWP_NOSIZE | SWP_HIDEWINDOW) != 0 {
        return false;
    }
    let mut now = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: the window is alive on this thread and `now` is writable.
    unsafe {
        IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            && GetWindowRect(window, &mut now) != 0
            && (now.right - now.left, now.bottom - now.top) != (next.cx, next.cy)
    }
}

// TEMPORARY: experiment switches, removed before review.
fn rz(c: char) -> bool {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| std::env::var("INCULAR_RZ").unwrap_or_default())
        .contains(c)
}

#[cfg(test)]
#[path = "../tests/unit/resize.rs"]
mod tests;
