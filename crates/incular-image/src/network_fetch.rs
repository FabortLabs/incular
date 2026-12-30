//! Network images in a browser: `fetch`, whose HTTP cache keeps the
//! downloaded pictures between visits.

use incular_animation::scheduler::{Priority, schedule_async_task};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{AbortController, ReadableStreamDefaultReader, Request, RequestInit, Response};

use crate::{
    ImageChunkEvent, ImageError, ImageHandle, ImageResizeOptions, ImageStream, NetworkImageRequest,
    network_image::{Limits, decode},
};

/// Ends a download that nobody waits for any more. `None` in a browser
/// without `AbortController`.
#[derive(Clone)]
pub(crate) struct Cancel(Option<AbortController>);

impl Cancel {
    pub(crate) fn cancel(&self) {
        if let Some(controller) = &self.0 {
            controller.abort();
        }
    }
}

/// Starts the request on a later turn of the page. The page's thread decodes
/// the picture, as it does every other image.
pub(crate) fn start(
    request: NetworkImageRequest,
    resize: Option<ImageResizeOptions>,
    limits: Limits,
) -> (ImageStream, Cancel) {
    let (stream, completion) = ImageStream::loading();
    let stream = stream.with_debug_label(request.uri());
    let cancel = Cancel(AbortController::new().ok());
    let abort = CancelOnDrop(cancel.clone());
    drop(schedule_async_task(
        move || async move {
            let loaded = load(&request, resize, limits, &abort.0, |event| {
                completion.report_chunk(event);
            });
            match loaded.await {
                Ok(image) => completion.complete(image),
                Err(error) => completion.fail(error),
            };
        },
        Priority::ANIMATION,
    ));
    (stream, cancel)
}

/// Ends the download when the rest of it is no longer wanted.
struct CancelOnDrop(Cancel);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

async fn load(
    request: &NetworkImageRequest,
    resize: Option<ImageResizeOptions>,
    limits: Limits,
    cancel: &Cancel,
    mut progress: impl FnMut(ImageChunkEvent),
) -> Result<ImageHandle, ImageError> {
    let uri = request.uri();
    let failed = |problem: &str| ImageError::Io(format!("could not load {uri}: {problem}"));
    let rejected = |error: JsValue| failed(&message(&error));
    let window = web_sys::window().ok_or_else(|| failed("this page has no window"))?;

    let init = RequestInit::new();
    if let Some(controller) = &cancel.0 {
        init.set_signal(Some(&controller.signal()));
    }
    let fetch = Request::new_with_str_and_init(uri, &init).map_err(rejected)?;
    for (name, value) in request.headers().into_iter().flatten() {
        fetch.headers().append(name, value).map_err(rejected)?;
    }
    // A browser hides why it refused, so name the usual reason.
    let response = JsFuture::from(window.fetch_with_request(&fetch))
        .await
        .map_err(|error| {
            failed(&format!(
                "{}. The server cannot be reached, or it is on another origin and does not \
                 allow this page with an Access-Control-Allow-Origin header",
                message(&error)
            ))
        })?;
    let response: Response = response
        .dyn_into()
        .map_err(|_| failed("the browser gave no response"))?;
    if response.status() != 200 {
        return Err(ImageError::NetworkStatus {
            status: response.status(),
            uri: uri.to_owned(),
        });
    }

    let header = |name: &str| response.headers().get(name).ok().flatten();
    // The length counts the bytes on the wire, not the ones read here.
    let expected = match header("content-encoding") {
        None => header("content-length").and_then(|length| length.parse().ok()),
        Some(_) => None,
    };
    let too_large = || ImageError::NetworkBodyTooLarge {
        limit: limits.encoded_bytes,
    };
    if expected.is_some_and(|expected: u64| expected > limits.encoded_bytes) {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    if let Some(body) = response.body() {
        let reader: ReadableStreamDefaultReader = body.get_reader().unchecked_into();
        loop {
            let part = JsFuture::from(reader.read()).await.map_err(rejected)?;
            let field = |name: &str| js_sys::Reflect::get(&part, &JsValue::from_str(name));
            if field("done").is_ok_and(|done| done.is_truthy()) {
                break;
            }
            let chunk: js_sys::Uint8Array = field("value")
                .map_err(rejected)?
                .dyn_into()
                .map_err(|_| failed("the browser gave no bytes"))?;
            let start = bytes.len();
            let received = start as u64 + u64::from(chunk.length());
            if received > limits.encoded_bytes {
                return Err(too_large());
            }
            bytes.resize(received as usize, 0);
            chunk.copy_to(&mut bytes[start..]);
            progress(ImageChunkEvent::new(received, expected));
        }
    }
    if bytes.is_empty() {
        return Err(ImageError::EmptyNetworkImage {
            uri: uri.to_owned(),
        });
    }
    decode(&bytes, request, resize, limits)
}

fn message(error: &JsValue) -> String {
    match error.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()),
        None => format!("{error:?}"),
    }
}
