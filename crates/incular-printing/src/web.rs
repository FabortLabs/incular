//! Browsers print what they show: the PDF goes into a hidden frame, whose
//! print window opens once it has loaded. Browsers that show no PDF in a frame
//! open it in a tab, where the user prints it.

use crate::{PrintCapabilities, PrintJob, PrintOutcome, PrintRequest, outcome::platform};
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    device::{DeviceError, DeviceReply},
};
use js_sys::{Array, Reflect, Uint8Array};
use std::cell::{Cell, RefCell};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::{Blob, BlobPropertyBag, HtmlIFrameElement, Url, Window};

pub(crate) const CAPABILITIES: PrintCapabilities = PrintCapabilities {
    print: Supported,
    reports_outcome: Unsupported,
};

/// How long a document stays after its print window opened. Nothing tells when
/// the window closed.
const KEPT_FOR_MS: i32 = 10 * 60 * 1000;

/// In the page and laid out, since some browsers print nothing otherwise, but
/// neither seen nor touched.
const HIDDEN: &str =
    "position:fixed;right:0;bottom:0;width:1px;height:1px;border:0;opacity:0;pointer-events:none";

thread_local! {
    /// The last document. The next one takes its place, so that no more than
    /// one stays in memory.
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// A document the browser shows. Dropping this frees it.
struct Shown {
    id: u64,
    url: String,
    frame: Option<HtmlIFrameElement>,
    /// Waits for the frame to load.
    reply: Option<DeviceReply<PrintOutcome>>,
}

impl Drop for Shown {
    fn drop(&mut self) {
        if let Some(frame) = &self.frame {
            frame.remove();
        }
        // Its frame will not load any more.
        if let Some(reply) = self.reply.take() {
            reply.send(Err(DeviceError::Busy));
        }
        // Never fails for a string.
        let _ = Url::revoke_object_url(&self.url);
    }
}

/// Runs inside the call of the app: a tab opens only during a click.
pub(crate) fn answer(request: PrintRequest) {
    let PrintRequest::Print { job, reply } = request;
    let Some(window) = web_sys::window() else {
        return reply.send(Err(DeviceError::Unsupported));
    };
    let url = match object_url(&job) {
        Ok(url) => url,
        Err(error) => return reply.send(Err(read(&error))),
    };
    let id = NEXT.replace(NEXT.get() + 1);
    keep(&window, id, url.clone());

    if !can_print_frames(&window) {
        return reply.send(open_tab(&window, id, &url));
    }
    SHOWN.with_borrow_mut(|shown| {
        if let Some(shown) = shown {
            shown.reply = Some(reply);
        }
    });
    let loaded = Closure::once_into_js({
        let window = window.clone();
        let url = url.clone();
        move || {
            let Some(reply) = take_reply(id) else {
                return;
            };
            // Firefox does not let a page print its PDF viewer. A tab may
            // still open for a few seconds after the click.
            let is_printed = print_frame(id);
            reply.send(if is_printed {
                Ok(PrintOutcome::Unknown)
            } else {
                open_tab(&window, id, &url)
            });
        }
    });
    if add_frame(&window, id, &url, &loaded).is_err() {
        // The page takes no frame. Without one, the closure opens the tab.
        let _ = loaded
            .unchecked_ref::<js_sys::Function>()
            .call0(&JsValue::NULL);
    }
}

fn object_url(job: &PrintJob) -> Result<String, JsValue> {
    let options = BlobPropertyBag::new();
    options.set_type("application/pdf");
    // The array is a copy: the memory of the app may move.
    let parts = Array::of1(&Uint8Array::from(job.pdf()));
    Url::create_object_url_with_blob(&Blob::new_with_u8_array_sequence_and_options(
        &parts, &options,
    )?)
}

/// Whether the browser shows PDFs inside a page. Chrome on Android does not
/// and would download the file. Browsers on iPhones and iPads say yes, but a
/// frame there holds a picture of the first page.
fn can_print_frames(window: &Window) -> bool {
    let navigator = window.navigator();
    // Undefined in browsers from before 2022, which mostly do show PDFs.
    let has_viewer = Reflect::get(&navigator, &"pdfViewerEnabled".into())
        .ok()
        .and_then(|enabled| enabled.as_bool())
        .unwrap_or(true);
    let platform = navigator.platform().unwrap_or_default();
    // An iPad calls itself a Mac, but no Mac has a touch screen.
    let is_ios = platform.starts_with("iP")
        || (platform.starts_with("Mac") && navigator.max_touch_points() > 1);
    has_viewer && !is_ios
}

fn keep(window: &Window, id: u64, url: String) {
    let shown = Shown {
        id,
        url,
        frame: None,
        reply: None,
    };
    drop(SHOWN.replace(Some(shown)));
    let free = Closure::once_into_js(move || free(id));
    // Should it fail, the next document frees this one.
    let _ = window
        .set_timeout_with_callback_and_timeout_and_arguments_0(free.unchecked_ref(), KEPT_FOR_MS);
}

/// Unless a later document has already taken its place.
fn free(id: u64) {
    let shown = SHOWN.with_borrow_mut(|shown| shown.take_if(|shown| shown.id == id));
    drop(shown);
}

fn take_reply(id: u64) -> Option<DeviceReply<PrintOutcome>> {
    SHOWN.with_borrow_mut(|shown| {
        let shown = shown.as_mut().filter(|shown| shown.id == id)?;
        shown.reply.take()
    })
}

fn add_frame(window: &Window, id: u64, url: &str, loaded: &JsValue) -> Result<(), JsValue> {
    let document = window.document().ok_or(JsValue::NULL)?;
    let body = document.body().ok_or(JsValue::NULL)?;
    let frame: HtmlIFrameElement = document.create_element("iframe")?.unchecked_into();
    frame.style().set_css_text(HIDDEN);
    frame.set_attribute("aria-hidden", "true")?;
    frame.set_tab_index(-1);
    frame.set_src(url);
    frame.set_onload(Some(loaded.unchecked_ref()));
    SHOWN.with_borrow_mut(|shown| {
        if let Some(shown) = shown.as_mut().filter(|shown| shown.id == id) {
            shown.frame = Some(frame.clone());
        }
    });
    body.append_child(&frame)?;
    Ok(())
}

fn print_frame(id: u64) -> bool {
    let frame = SHOWN.with_borrow(|shown| {
        shown
            .as_ref()
            .filter(|shown| shown.id == id)
            .and_then(|shown| shown.frame.clone())
    });
    let Some(frame) = frame else {
        return false;
    };
    // A frame loads once, but a viewer may report it again.
    frame.set_onload(None);
    // Some browsers return only when their print window closes, so nothing is
    // borrowed here.
    frame
        .content_window()
        .is_some_and(|window| window.print().is_ok())
}

fn open_tab(window: &Window, id: u64, url: &str) -> Result<PrintOutcome, DeviceError> {
    match window.open_with_url_and_target(url, "_blank") {
        Ok(Some(_)) => {
            // The tab has the document now, and only its frame is in the way.
            SHOWN.with_borrow_mut(|shown| {
                if let Some(shown) = shown.as_mut().filter(|shown| shown.id == id)
                    && let Some(frame) = shown.frame.take()
                {
                    frame.remove();
                }
            });
            Ok(PrintOutcome::Unknown)
        }
        // The browser blocked it.
        Ok(None) | Err(_) => {
            free(id);
            Err(DeviceError::NeedsUserGesture)
        }
    }
}

fn read(error: &JsValue) -> DeviceError {
    let message = Reflect::get(error, &"message".into())
        .ok()
        .and_then(|message| message.as_string())
        .unwrap_or_else(|| "the browser refused the document".into());
    platform(0, message)
}
