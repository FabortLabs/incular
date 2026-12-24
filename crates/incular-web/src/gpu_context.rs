//! Notices that a browser took the WebGL context of a canvas away, for
//! example after a driver reset or with too many contexts open. WebGPU tells
//! the renderer itself.

use std::cell::Cell;

use incular_desktop::GpuContextChange;
use wasm_bindgen::{JsCast as _, closure::Closure};

type Listener = Closure<dyn FnMut(web_sys::Event)>;

thread_local! {
    static CHANGE: Cell<Option<GpuContextChange>> = const { Cell::new(None) };
    static LOST: Listener = Closure::new(|event: web_sys::Event| {
        // The browser gives a context back only to pages that ask for it.
        event.prevent_default();
        note(GpuContextChange::Lost);
    });
    static RESTORED: Listener = Closure::new(|_| note(GpuContextChange::Restored));
}

fn note(change: GpuContextChange) {
    CHANGE.set(Some(change));
    crate::wake_host();
}

pub(crate) fn watch(canvas: &web_sys::HtmlCanvasElement) {
    for (name, listener) in [
        ("webglcontextlost", &LOST),
        ("webglcontextrestored", &RESTORED),
    ] {
        listener.with(|listener| {
            let _ =
                canvas.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        });
    }
}

pub(crate) fn take_change() -> Option<GpuContextChange> {
    CHANGE.take()
}
