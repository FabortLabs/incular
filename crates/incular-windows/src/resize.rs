//! Keep DWM's unbounded wait off the thread delivering WM_SIZE.
use incular_core::time::Instant;
use std::cell::OnceCell;
use std::sync::mpsc::{self, Sender, SyncSender};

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

#[cfg(test)]
#[path = "../tests/unit/resize.rs"]
mod tests;
