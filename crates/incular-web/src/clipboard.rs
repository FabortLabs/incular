//! Page clipboard for Incular windows.
//!
//! The synchronous transfer API uses a page buffer holding plain text,
//! HTML and RGBA images. A direct editor-toolbar paste instead asks the
//! browser for fresh plain text through its asynchronous clipboard API.
//!
//! - Writes update the buffer and are mirrored to the system clipboard with
//!   `navigator.clipboard` (copying happens inside the key event that
//!   requested it, which the browser requires). Images are encoded as PNG.
//! - Ctrl/Cmd+V on an Incular canvas is held back from Winit, which would
//!   cancel the key press and with it the browser's `paste` event. The
//!   `paste` event's text, HTML and image refresh the buffer and the chord is
//!   then replayed to Winit, so the application reads the system clipboard.
//!   A pasted image is decoded first, which delays the replay until it is.
//!
//! `incular_platform::clipboard` has no use for the buffer: its reads and
//! writes are futures, so they go to the browser's own. Only a read made by
//! the application's own handler of Ctrl/Cmd+V is answered with what the
//! `paste` event carried, for which no browser asks the user.
//!
//! URI lists, files and custom formats are reported unsupported.

use std::cell::{Cell, RefCell};
use std::future::Future;

use incular_platform::{
    CapabilitySupport, Clipboard, ClipboardCapabilities, ClipboardError,
    ClipboardTextReadCompletion, ClipboardWriteReport, DataTransfer, TransferData, TransferFormat,
    TransferFormatCapabilities, TransferImage, TransferItem, TransferReadRequest,
    TransferRepresentation,
    clipboard::{Capabilities, ClipboardRequest, add_listener, install_host, report_change},
    device::DeviceError,
    permissions::Permission,
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};

/// How long a held-back paste chord waits for the browser's `paste` event
/// before it is replayed with the current buffer.
const PASTE_FALLBACK_MS: i32 = 100;

/// The formats the page clipboard keeps and mirrors.
const SUPPORT: TransferFormatCapabilities = TransferFormatCapabilities {
    plain_text: CapabilitySupport::Supported,
    html: CapabilitySupport::Supported,
    rgba8_image: CapabilitySupport::Supported,
    ..TransferFormatCapabilities::all(CapabilitySupport::Unsupported)
};
const FORMATS: [TransferFormat; 3] = [
    TransferFormat::PlainText,
    TransferFormat::Html,
    TransferFormat::Rgba8Image,
];

thread_local! {
    static BUFFER: RefCell<Option<DataTransfer>> = const { RefCell::new(None) };
    static PENDING_PASTE: RefCell<Option<Chord>> = const { RefCell::new(None) };
    /// What the `paste` event carried, while its chord is being handled.
    static PASTED: RefCell<Option<DataTransfer>> = const { RefCell::new(None) };
    /// Keeps refused system writes out of the console as unhandled rejections.
    static IGNORE_REJECTION: Closure<dyn FnMut(JsValue)> = Closure::new(|_| {});
}

/// A held-back Ctrl/Cmd+V key press and the canvas it was aimed at.
struct Chord {
    target: web_sys::EventTarget,
    key: String,
    code: String,
    ctrl: bool,
    meta: bool,
    shift: bool,
}

pub(crate) struct PageClipboard;

impl Clipboard for PageClipboard {
    fn capabilities(&self) -> ClipboardCapabilities {
        ClipboardCapabilities {
            read: SUPPORT,
            write: SUPPORT,
            lazy_write: CapabilitySupport::Unsupported,
        }
    }

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
        let filtered = BUFFER
            .with_borrow(|buffer| buffer.as_ref().map(|buffer| buffer.filtered(&request)))
            .ok_or(ClipboardError::Unavailable)?;
        if filtered.is_empty() {
            Err(ClipboardError::Unavailable)
        } else {
            Ok(filtered)
        }
    }

    fn start_text_read(&mut self, complete: ClipboardTextReadCompletion) -> bool {
        let Some(clipboard) = browser_clipboard() else {
            complete(Err(paste_read_error(
                "Clipboard is not available in the context.",
            )));
            return true;
        };
        let read = clipboard.read_text();
        spawn_local(async move {
            let result = JsFuture::from(read)
                .await
                .ok()
                .and_then(|value| value.as_string())
                .map(Some)
                .ok_or_else(|| paste_read_error("Clipboard.getData failed."));
            complete(result);
        });
        true
    }

    fn can_offer_semantic_paste(&mut self) -> bool {
        // The browser must not request clipboard permission merely to build
        // an accessible editor. An explicit Paste performs the real read.
        true
    }

    fn uses_async_text_presence(&self) -> bool {
        true
    }

    fn query_text_presence(&mut self, complete: Box<dyn FnOnce(bool) + Send>) {
        self.start_text_read(Box::new(move |result| {
            complete(result.ok().flatten().is_some_and(|text| !text.is_empty()));
        }));
    }

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
        let contents = Contents::from_transfer(&transfer)?;
        // A no-op when the contents are empty, so it runs before they move.
        contents.write_system();
        let Some(kept) = contents.into_transfer() else {
            return Err(transfer.formats().into_iter().next().map_or(
                ClipboardError::Unavailable,
                ClipboardError::UnsupportedFormat,
            ));
        };
        let written = kept.formats();
        BUFFER.set(Some(kept));
        let mut report = ClipboardWriteReport::all_written(written.clone());
        report.skipped = transfer
            .formats()
            .into_iter()
            .filter(|format| !written.contains(format))
            .collect();
        Ok(report)
    }
}

fn browser_clipboard() -> Option<web_sys::Clipboard> {
    web_sys::window().and_then(|window| {
        js_sys::Reflect::get(&window.navigator(), &JsValue::from_str("clipboard"))
            .ok()?
            .dyn_into()
            .ok()
    })
}

fn paste_read_error(message: &str) -> ClipboardError {
    ClipboardError::Platform {
        code: "paste_fail".into(),
        message: Some(message.into()),
        details: Box::new(serde_json::Value::Null),
        stacktrace: None,
    }
}

/// The representations the page clipboard keeps.
#[derive(Default)]
struct Contents {
    text: Option<String>,
    html: Option<String>,
    image: Option<TransferImage>,
}

impl Contents {
    fn from_transfer(transfer: &DataTransfer) -> Result<Self, ClipboardError> {
        let mut contents = Self::default();
        for format in FORMATS {
            match transfer.materialize(&format)? {
                Some(TransferData::Text(text)) if format == TransferFormat::PlainText => {
                    contents.text = Some(text.to_string());
                }
                Some(TransferData::Text(html)) => contents.html = Some(html.to_string()),
                Some(TransferData::Rgba8Image(image)) => contents.image = Some(image),
                _ => {}
            }
        }
        Ok(contents)
    }

    fn into_transfer(self) -> Option<DataTransfer> {
        let representations = self
            .text
            .map(TransferRepresentation::plain_text)
            .into_iter()
            .chain(self.html.map(TransferRepresentation::html))
            .chain(self.image.map(TransferRepresentation::rgba8_image))
            .collect::<Vec<_>>();
        if representations.is_empty() {
            return None;
        }
        TransferItem::new(representations)
            .ok()
            .map(DataTransfer::single)
    }

    /// Mirrors the contents to the system clipboard. Insecure origins have no
    /// `navigator.clipboard`, and the browser may refuse the write; the page
    /// buffer still holds the contents either way.
    fn write_system(&self) {
        let promise = browser_clipboard().and_then(|clipboard| self.write_to(&clipboard));
        if let Some((promise, _)) = promise {
            IGNORE_REJECTION.with(|ignore| {
                let _ = promise.catch(ignore);
            });
        }
    }

    /// Starts the write, which browsers allow only in the handler of a click
    /// or key press. Returns whether it is only the text. `None` when the
    /// browser can write nothing of the contents.
    fn write_to(&self, clipboard: &web_sys::Clipboard) -> Option<(js_sys::Promise, bool)> {
        if (self.html.is_some() || self.image.is_some())
            && let Some(item) = self.clipboard_item(&web_sys::window()?)
        {
            return Some((clipboard.write(&js_sys::Array::of1(&item)), false));
        }
        // Browsers without `ClipboardItem` still take the text.
        let text = self.text.as_ref()?;
        Some((clipboard.write_text(text), true))
    }

    fn clipboard_item(&self, window: &web_sys::Window) -> Option<JsValue> {
        let constructor = js_sys::Reflect::get(window, &JsValue::from_str("ClipboardItem"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        let record = js_sys::Object::new();
        for (media_type, value) in [("text/plain", &self.text), ("text/html", &self.html)] {
            if let Some(value) = value {
                js_sys::Reflect::set(
                    &record,
                    &JsValue::from_str(media_type),
                    &text_blob(value, media_type)?,
                )
                .ok()?;
            }
        }
        if let Some(image) = &self.image {
            js_sys::Reflect::set(&record, &JsValue::from_str("image/png"), &png_blob(image)?)
                .ok()?;
        }
        js_sys::Reflect::construct(&constructor, &js_sys::Array::of1(&record)).ok()
    }
}

fn text_blob(text: &str, media_type: &str) -> Option<JsValue> {
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(media_type);
    web_sys::Blob::new_with_str_sequence_and_options(
        &js_sys::Array::of1(&JsValue::from_str(text)),
        &options,
    )
    .ok()
    .map(Into::into)
}

/// A promise of `image` encoded as a PNG blob, which `ClipboardItem` takes in
/// place of the blob.
fn png_blob(image: &TransferImage) -> Option<JsValue> {
    let canvas = scratch_canvas(image.width(), image.height())?;
    let context = context_2d(&canvas)?;
    let data = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
        wasm_bindgen::Clamped(image.rgba()),
        image.width(),
        image.height(),
    )
    .ok()?;
    context.put_image_data(&data, 0.0, 0.0).ok()?;
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let _ = canvas.to_blob_with_type(&resolve, "image/png");
    });
    Some(promise.into())
}

fn scratch_canvas(width: u32, height: u32) -> Option<web_sys::HtmlCanvasElement> {
    let canvas = web_sys::window()?
        .document()?
        .create_element("canvas")
        .ok()?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .ok()?;
    canvas.set_width(width);
    canvas.set_height(height);
    Some(canvas)
}

fn context_2d(canvas: &web_sys::HtmlCanvasElement) -> Option<web_sys::CanvasRenderingContext2d> {
    canvas
        .get_context("2d")
        .ok()??
        .dyn_into::<web_sys::CanvasRenderingContext2d>()
        .ok()
}

/// Decodes an image file to unpremultiplied RGBA.
async fn decode_image(file: web_sys::Blob) -> Option<TransferImage> {
    let window = web_sys::window()?;
    let bitmap = JsFuture::from(window.create_image_bitmap_with_blob(&file).ok()?)
        .await
        .ok()?
        .dyn_into::<web_sys::ImageBitmap>()
        .ok()?;
    let (width, height) = (bitmap.width(), bitmap.height());
    let canvas = scratch_canvas(width, height)?;
    let context = context_2d(&canvas)?;
    context
        .draw_image_with_image_bitmap(&bitmap, 0.0, 0.0)
        .ok()?;
    bitmap.close();
    let data = context
        .get_image_data(0.0, 0.0, f64::from(width), f64::from(height))
        .ok()?;
    TransferImage::new(width, height, data.data().0).ok()
}

/// Answers `incular_platform::clipboard`. What needs the user's click starts
/// before this returns.
pub(crate) fn install_device_clipboard() {
    install_host(|request| match request {
        ClipboardRequest::Capabilities { reply } => reply.send(Ok(device_capabilities())),
        ClipboardRequest::ReadText { reply } => {
            if let Some(pasted) = PASTED.with_borrow(Clone::clone) {
                let text = pasted.plain_text_value().map_err(ClipboardError::from);
                return reply.send(
                    text.map(|text| text.map(|text| text.to_string()))
                        .map_err(DeviceError::from),
                );
            }
            let attempt = Attempt::start("clipboard-read", |clipboard| Some(clipboard.read_text()));
            spawn_local(async move {
                let text = attempt.finish().await.map(|text| text.as_string());
                // Browsers say "" when there is no text.
                reply.send(text.map(|text| text.filter(|text| !text.is_empty())));
            });
        }
        ClipboardRequest::WriteText { text, reply } => {
            let contents = Contents {
                text: Some(text),
                ..Contents::default()
            };
            let written = write_device(contents);
            spawn_local(async move { reply.send(written.await.map(drop)) });
        }
        ClipboardRequest::Read { request, reply } => {
            let formats: Vec<_> = FORMATS
                .into_iter()
                .filter(|format| request.includes(format))
                .collect();
            if formats.is_empty() {
                return reply.send(Err(DeviceError::Unsupported));
            }
            if let Some(pasted) = PASTED.with_borrow(Clone::clone) {
                return reply.send(Ok(pasted.filtered(&request)));
            }
            let attempt = Attempt::start("clipboard-read", |clipboard| {
                has(clipboard, "read").then(|| clipboard.read())
            });
            spawn_local(async move {
                reply.send(match attempt.finish().await {
                    Ok(items) => read_items(&items, &formats).await,
                    Err(error) => Err(error),
                });
            });
        }
        ClipboardRequest::Write { transfer, reply } => {
            let contents = match Contents::from_transfer(&transfer) {
                Ok(contents) if transfer.items().len() == 1 => contents,
                Ok(_) => return reply.send(Err(DeviceError::Unsupported)),
                Err(error) => return reply.send(Err(error.into())),
            };
            let written = write_device(contents);
            spawn_local(async move {
                reply.send(written.await.map(|written| {
                    let (written, skipped) = transfer
                        .formats()
                        .into_iter()
                        .partition(|format| written.contains(format));
                    ClipboardWriteReport { written, skipped }
                }));
            });
        }
        ClipboardRequest::Changes { sender } => {
            if watch_changes() {
                add_listener(sender);
            } else {
                sender.fail(DeviceError::Unsupported);
            }
        }
    });
}

fn device_capabilities() -> Capabilities {
    let none = TransferFormatCapabilities::all(CapabilitySupport::Unsupported);
    let text = TransferFormatCapabilities {
        plain_text: CapabilitySupport::Supported,
        ..none
    };
    let mut capabilities = Capabilities::new(none);
    if let Some(clipboard) = browser_clipboard() {
        let support = |method| {
            if has(&clipboard, method) {
                SUPPORT
            } else {
                text
            }
        };
        capabilities.read = support("read");
        capabilities.write = support("write");
        if has(&clipboard, CHANGE_HANDLER) {
            capabilities.changes = CapabilitySupport::Supported;
        }
    }
    capabilities
}

/// Only Chromium has it so far.
const CHANGE_HANDLER: &str = "onclipboardchange";

fn has(object: &JsValue, key: &str) -> bool {
    js_sys::Reflect::has(object, &JsValue::from_str(key)).unwrap_or(false)
}

/// Returns whether the browser reports changes. It does once the user has
/// clicked somewhere in the page.
fn watch_changes() -> bool {
    thread_local! {
        static WATCHES: Cell<bool> = const { Cell::new(false) };
    }
    if WATCHES.get() {
        return true;
    }
    let Some(clipboard) = browser_clipboard().filter(|clipboard| has(clipboard, CHANGE_HANDLER))
    else {
        return false;
    };
    // The listener lives as long as the page.
    let changed = Closure::<dyn FnMut()>::new(report_change).into_js_value();
    let added = clipboard
        .add_event_listener_with_callback("clipboardchange", changed.unchecked_ref())
        .is_ok();
    WATCHES.set(added);
    added
}

/// A call of the browser's clipboard, started in the user's click, and what is
/// needed to explain a refusal.
struct Attempt {
    promise: Result<js_sys::Promise, DeviceError>,
    permission: &'static str,
    in_gesture: bool,
}

impl Attempt {
    fn start(
        permission: &'static str,
        call: impl FnOnce(&web_sys::Clipboard) -> Option<js_sys::Promise>,
    ) -> Self {
        let promise = browser_clipboard()
            .ok_or_else(|| DeviceError::Platform {
                code: 0,
                message: "browsers offer the clipboard only to pages served over HTTPS".into(),
            })
            .and_then(|clipboard| call(&clipboard).ok_or(DeviceError::Unsupported));
        Self {
            promise,
            permission,
            in_gesture: crate::permissions::is_in_gesture(),
        }
    }

    async fn finish(self) -> Result<JsValue, DeviceError> {
        let error = match JsFuture::from(self.promise?).await {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        let name = js_sys::Reflect::get(&error, &JsValue::from_str("name"));
        if name.ok().and_then(|name| name.as_string()).as_deref() != Some("NotAllowedError") {
            return Err(crate::permissions::js_error(&error));
        }
        let refused = |can_ask_again| DeviceError::PermissionDenied {
            permission: Permission::Clipboard,
            can_ask_again,
        };
        let is_blocked = crate::permissions::is_blocked(self.permission).await;
        let document = web_sys::window().and_then(|window| window.document());
        Err(if is_blocked {
            refused(false)
        } else if !self.in_gesture {
            DeviceError::NeedsUserGesture
        } else if document.is_some_and(|document| !document.has_focus().unwrap_or(true)) {
            // Another window, such as the browser's tools, has it.
            DeviceError::Unavailable
        } else {
            refused(true)
        })
    }
}

/// Starts the write at once. Returns the formats written.
fn write_device(
    contents: Contents,
) -> impl Future<Output = Result<Vec<TransferFormat>, DeviceError>> {
    let mut only_text = false;
    let attempt = Attempt::start("clipboard-write", |clipboard| {
        let (promise, is_text) = contents.write_to(clipboard)?;
        only_text = is_text;
        Some(promise)
    });
    async move {
        attempt.finish().await?;
        let mut contents = contents;
        if only_text {
            contents.html = None;
            contents.image = None;
        }
        // Paste in a text field without the browser's `paste` event finds it.
        let kept = contents.into_transfer();
        let written = kept.as_ref().map(DataTransfer::formats).unwrap_or_default();
        BUFFER.set(kept);
        Ok(written)
    }
}

/// Reads the first of each of `formats` from an array of `ClipboardItem`s.
async fn read_items(
    items: &JsValue,
    formats: &[TransferFormat],
) -> Result<DataTransfer, DeviceError> {
    let items: Vec<web_sys::ClipboardItem> = js_sys::Array::from(items)
        .iter()
        .map(JsCast::unchecked_into)
        .collect();
    let mut found = Contents::default();
    for format in formats {
        let media_type = match format {
            TransferFormat::Rgba8Image => "image/png",
            text => text.media_type(),
        };
        let Some(item) = items
            .iter()
            .find(|item| item.types().includes(&JsValue::from_str(media_type), 0))
        else {
            continue;
        };
        let blob = JsFuture::from(item.get_type(media_type))
            .await
            .map_err(|error| crate::permissions::js_error(&error))?
            .unchecked_into::<web_sys::Blob>();
        if *format == TransferFormat::Rgba8Image {
            found.image = decode_image(blob).await;
            continue;
        }
        let text = JsFuture::from(blob.text())
            .await
            .map_err(|error| crate::permissions::js_error(&error))?
            .as_string();
        if *format == TransferFormat::Html {
            found.html = text;
        } else {
            found.text = text;
        }
    }
    Ok(found.into_transfer().unwrap_or_default())
}

/// Installs the page-level `paste` listener once per page.
pub(crate) fn install() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let paste = Closure::<dyn FnMut(web_sys::ClipboardEvent)>::new(take_paste);
    let _ = window.add_event_listener_with_callback_and_bool(
        "paste",
        paste.as_ref().unchecked_ref(),
        true,
    );
    // The listener lives as long as the page.
    paste.forget();
}

/// Holds a trusted Ctrl/Cmd+V aimed at a canvas back from Winit until the
/// browser's `paste` event has refreshed the buffer. Returns whether the
/// event was held.
pub(crate) fn hold_paste_chord(
    event: &web_sys::KeyboardEvent,
    target: web_sys::EventTarget,
) -> bool {
    if event.alt_key()
        || !(event.ctrl_key() || event.meta_key())
        || !event.key().eq_ignore_ascii_case("v")
    {
        return false;
    }
    // Not `preventDefault`: the default action is the `paste` event.
    event.stop_immediate_propagation();
    PENDING_PASTE.set(Some(Chord {
        target,
        key: event.key(),
        code: event.code(),
        ctrl: event.ctrl_key(),
        meta: event.meta_key(),
        shift: event.shift_key(),
    }));
    if let Some(window) = web_sys::window() {
        let fallback = Closure::once_into_js(|| {
            if let Some(chord) = PENDING_PASTE.take() {
                chord.replay();
            }
        });
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            fallback.unchecked_ref(),
            PASTE_FALLBACK_MS,
        );
    }
    true
}

fn take_paste(event: web_sys::ClipboardEvent) {
    // Taking the chord also disarms the fallback replay.
    let Some(chord) = PENDING_PASTE.take() else {
        return;
    };
    event.prevent_default();
    let Some(data) = event.clipboard_data() else {
        chord.replay();
        return;
    };
    let read = |media_type: &str| {
        data.get_data(media_type)
            .ok()
            .filter(|text| !text.is_empty())
    };
    let mut contents = Contents {
        text: read("text/plain"),
        html: read("text/html"),
        image: None,
    };
    let items = data.items();
    let image = (0..items.length())
        .filter_map(|index| items.get(index))
        .find(|item| item.kind() == "file" && item.type_().starts_with("image/"))
        .and_then(|item| item.get_as_file().ok().flatten());
    let Some(image) = image else {
        chord.replay_paste(contents);
        return;
    };
    spawn_local(async move {
        contents.image = decode_image(image.into()).await;
        chord.replay_paste(contents);
    });
}

impl Chord {
    /// Replays the chord with `contents` as the clipboard. An empty paste
    /// keeps the buffer.
    fn replay_paste(self, contents: Contents) {
        let pasted = contents.into_transfer();
        if pasted.is_some() {
            BUFFER.set(pasted.clone());
        }
        PASTED.set(Some(pasted.unwrap_or_default()));
        self.replay();
        // Futures that the application starts in its handler run as
        // microtasks, which all come before a timer.
        let done = Closure::once_into_js(|| PASTED.set(None));
        let timer = web_sys::window().map(|window| {
            window.set_timeout_with_callback_and_timeout_and_arguments_0(done.unchecked_ref(), 0)
        });
        if !matches!(timer, Some(Ok(_))) {
            PASTED.set(None);
        }
    }

    fn replay(self) {
        for kind in ["keydown", "keyup"] {
            let init = web_sys::KeyboardEventInit::new();
            init.set_key(&self.key);
            init.set_code(&self.code);
            init.set_ctrl_key(self.ctrl);
            init.set_meta_key(self.meta);
            init.set_shift_key(self.shift);
            init.set_bubbles(true);
            init.set_cancelable(true);
            if let Ok(event) =
                web_sys::KeyboardEvent::new_with_keyboard_event_init_dict(kind, &init)
            {
                let _ = self.target.dispatch_event(&event);
            }
        }
    }
}
