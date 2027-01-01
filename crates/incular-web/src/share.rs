//! The browser's share sheet.

use crate::permissions::{get, is_in_gesture, js_error, text};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply},
    files::FileHandle,
    share::{Capabilities, Content, Outcome, install_host},
};
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{File, FilePropertyBag, Navigator};

pub(crate) fn install() {
    let navigator = web_sys::window().map(|window| window.navigator());
    let has_sheet = navigator
        .as_ref()
        .is_some_and(|navigator| get(navigator, "share").is_some());
    let takes_files = navigator.is_some_and(|navigator| {
        // The one way to find out is to ask about a file.
        has_sheet
            && file("a.png", &[])
                .and_then(|file| data(None, None, None, &[file]))
                .is_ok_and(|data| can_share(&navigator, &data))
    });
    install_host(
        Capabilities::new(
            CapabilitySupport::from_supported(has_sheet),
            CapabilitySupport::from_supported(takes_files),
        ),
        move |content, reply| {
            if has_sheet {
                send(content, reply);
            } else {
                reply.send(Err(DeviceError::Unsupported));
            }
        },
    );
}

fn send(content: Content, reply: DeviceReply<Outcome>) {
    if !is_in_gesture() {
        return reply.send(Err(DeviceError::NeedsUserGesture));
    }
    // What is at hand opens the sheet within the click. For the rest browsers
    // wait a few seconds.
    let ready: Option<Vec<_>> = content
        .files
        .iter()
        .map(|handle| Some(file(handle.name(), handle.bytes()?)))
        .collect();
    if let Some(files) = ready {
        let opened = files
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .and_then(|files| open(&content, &files));
        return match opened {
            Ok(opened) => spawn_local(async move { reply.send(finish(opened).await) }),
            Err(error) => reply.send(Err(error)),
        };
    }
    spawn_local(async move {
        let shared = async {
            let files = read_all(&content.files).await?;
            finish(open(&content, &files)?).await
        };
        reply.send(shared.await);
    });
}

async fn read_all(handles: &[FileHandle]) -> Result<Vec<File>, DeviceError> {
    let mut files = Vec::with_capacity(handles.len());
    for handle in handles {
        files.push(file(handle.name(), &handle.read().await?)?);
    }
    Ok(files)
}

fn open(content: &Content, files: &[File]) -> Result<Promise, DeviceError> {
    let navigator = web_sys::window()
        .ok_or(DeviceError::Unavailable)?
        .navigator();
    let data = data(
        content.title.as_deref(),
        content.text.as_deref(),
        content.link.as_ref().map(|link| link.as_str()),
        files,
    )?;
    if !files.is_empty() && !can_share(&navigator, &data) {
        return Err(DeviceError::Unsupported);
    }
    call(&navigator, "share", &data)
        .map(|opened| opened.unchecked_into())
        .ok_or(DeviceError::Unsupported)
}

async fn finish(opened: Promise) -> Result<Outcome, DeviceError> {
    match JsFuture::from(opened).await {
        Ok(_) => Ok(Outcome::Shared),
        Err(error) => match text(&error, "name").as_deref() {
            Some("AbortError") => Ok(Outcome::Cancelled),
            Some("NotAllowedError") => Err(DeviceError::NeedsUserGesture),
            // Another sheet is still open.
            Some("InvalidStateError") => Err(DeviceError::Busy),
            _ => Err(js_error(&error)),
        },
    }
}

fn can_share(navigator: &Navigator, data: &Object) -> bool {
    call(navigator, "canShare", data).is_some_and(|answer| answer.is_truthy())
}

fn call(navigator: &Navigator, method: &str, data: &Object) -> Option<JsValue> {
    let method = get(navigator, method)?.dyn_into::<Function>().ok()?;
    method.call1(navigator, data).ok()
}

fn data(
    title: Option<&str>,
    text: Option<&str>,
    link: Option<&str>,
    files: &[File],
) -> Result<Object, DeviceError> {
    let data = Object::new();
    let set = |key: &str, value: &JsValue| {
        Reflect::set(&data, &key.into(), value)
            .map(drop)
            .map_err(|error| js_error(&error))
    };
    for (key, value) in [("title", title), ("text", text), ("url", link)] {
        if let Some(value) = value {
            set(key, &value.into())?;
        }
    }
    if !files.is_empty() {
        set("files", &files.iter().collect::<Array>())?;
    }
    Ok(data)
}

fn file(name: &str, bytes: &[u8]) -> Result<File, DeviceError> {
    let options = FilePropertyBag::new();
    options.set_type(mime_type(name));
    let parts = Array::of1(&Uint8Array::from(bytes));
    File::new_with_u8_array_sequence_and_options(&parts, name, &options)
        .map_err(|error| js_error(&error))
}

/// Browsers refuse a file whose type does not go with its name. These are the
/// ones that Chromium takes and apps make.
fn mime_type(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("avif") => "image/avif",
        Some("bmp") => "image/bmp",
        Some("gif") => "image/gif",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        Some("flac") => "audio/flac",
        Some("m4a") => "audio/x-m4a",
        Some("mp3") => "audio/mpeg",
        Some("ogg" | "opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("css") => "text/css",
        Some("csv") => "text/csv",
        Some("htm" | "html") => "text/html",
        Some("txt" | "text") => "text/plain",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}
