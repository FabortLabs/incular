//! Answers `incular_platform::files` with the browser's pickers and the
//! private folders it keeps for each site.

mod folder;
mod writer;

use crate::permissions::{get, js_error, text};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceReply},
    files::{
        FileFilter, FileHandle, FilesCapabilities, FilesRequest, PickReply, Storage, install_host,
    },
};
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use std::{cell::RefCell, ops::Range};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Blob, Event, File, FileSystemDirectoryHandle, FileSystemFileHandle, HtmlAnchorElement,
    HtmlInputElement, Url,
};

const SAVE_PICKER: &str = "showSaveFilePicker";
const FOLDER_PICKER: &str = "showDirectoryPicker";

/// How long the browser may take to start reading a download.
const DOWNLOAD_START_MS: i32 = 60_000;

pub(crate) fn install() {
    let has_picker = |name| CapabilitySupport::from_supported(picker(name).is_some());
    let mut capabilities = FilesCapabilities::all(CapabilitySupport::Supported);
    capabilities.choose_save_location = has_picker(SAVE_PICKER);
    capabilities.pick_folder = has_picker(FOLDER_PICKER);
    capabilities.app_storage = CapabilitySupport::from_supported(folder::has_storage());
    install_host(capabilities, answer);
}

/// Pickers open in here, within the user's click, not in a task after it.
fn answer(request: FilesRequest) {
    let request = match request {
        FilesRequest::Storage {
            storage,
            app_id,
            request,
        } => {
            let kind = match storage {
                Storage::Data => "data",
                Storage::Cache => "cache",
            };
            return folder::answer(folder::Root::Site([app_id, kind.to_owned()]), request);
        }
        request => request,
    };
    if !handles_user_action() {
        return request.fail(DeviceError::NeedsUserGesture);
    }
    match request {
        FilesRequest::Open { filter, reply } => open_input(&filter, reply),
        FilesRequest::PickPhotos { reply } => open_input(&FileFilter::images(), reply),
        FilesRequest::Save { file, reply } => save(file, reply),
        FilesRequest::PickFolder { reply } => {
            let options = Object::new();
            let _ = Reflect::set(&options, &"mode".into(), &"readwrite".into());
            let Some(picked) = open_picker(FOLDER_PICKER, &options) else {
                return reply.send(Err(DeviceError::Unsupported));
            };
            spawn_local(async move {
                let picked = finish_picker(picked).await;
                reply
                    .send(picked.map(|folder| {
                        folder.map(|folder| folder::picked(folder.unchecked_into()))
                    }));
            });
        }
        FilesRequest::Storage { .. } => unreachable!("answered above"),
    }
}

/// Without a recent click, browsers ignore the pickers in silence. One that
/// does not tell gets the benefit of the doubt.
fn handles_user_action() -> bool {
    web_sys::window()
        .and_then(|window| get(&window.navigator(), "userActivation"))
        .and_then(|activation| get(&activation, "isActive"))
        != Some(JsValue::FALSE)
}

fn picker(name: &str) -> Option<Function> {
    get(&web_sys::window()?.into(), name)?.dyn_into().ok()
}

/// `None` where the browser has no such picker.
fn open_picker(name: &str, options: &Object) -> Option<Result<Promise, JsValue>> {
    let opened = picker(name)?.call1(&JsValue::UNDEFINED, options);
    Some(opened.map(JsCast::unchecked_into))
}

/// `None` when the user closed the picker.
async fn finish_picker(picked: Result<Promise, JsValue>) -> Result<Option<JsValue>, DeviceError> {
    let picked = match picked {
        Ok(picked) => JsFuture::from(picked).await,
        Err(error) => Err(error),
    };
    match picked {
        Ok(handle) => Ok(Some(handle)),
        Err(error) if is_named(&error, "AbortError") => Ok(None),
        Err(error) => Err(js_error(&error)),
    }
}

fn is_named(error: &JsValue, name: &str) -> bool {
    text(error, "name").as_deref() == Some(name)
}

struct OpenInput {
    element: HtmlInputElement,
    reply: PickReply,
    _on_end: Closure<dyn FnMut(Event)>,
}

thread_local! {
    static OPEN_INPUT: RefCell<Option<OpenInput>> = const { RefCell::new(None) };
}

fn open_input(filter: &FileFilter, reply: PickReply) {
    // Older browsers do not tell when the user closes the picker. When the app
    // opens the next one, the last has closed.
    close_input(Vec::new());
    match new_input(filter, reply.takes_many()) {
        Ok(element) => {
            let on_end = Closure::new(|_: Event| {
                let files = OPEN_INPUT.with_borrow(|open| open.as_ref()?.element.files());
                let files = files
                    .iter()
                    .flat_map(|files| (0..files.length()).filter_map(|index| files.get(index)));
                close_input(files.map(file_handle).collect());
            });
            for event in ["change", "cancel"] {
                let _ = element
                    .add_event_listener_with_callback(event, on_end.as_ref().unchecked_ref());
            }
            OPEN_INPUT.set(Some(OpenInput {
                element: element.clone(),
                reply,
                _on_end: on_end,
            }));
            element.click();
        }
        Err(error) => reply.send(Err(error)),
    }
}

fn new_input(filter: &FileFilter, takes_many: bool) -> Result<HtmlInputElement, DeviceError> {
    let document = crate::document().ok_or(DeviceError::Unavailable)?;
    let element = document
        .create_element("input")
        .map_err(|error| js_error(&error))?
        .unchecked_into::<HtmlInputElement>();
    let extensions = filter.extensions().iter().map(|name| format!(".{name}"));
    let types: Vec<_> = extensions
        .chain(filter.mime_types().iter().cloned())
        .collect();
    element.set_type("file");
    element.set_accept(&types.join(","));
    element.set_multiple(takes_many);
    element.set_hidden(true);
    // Safari loses the answer of an element that is not in the page.
    document
        .body()
        .ok_or(DeviceError::Unavailable)?
        .append_child(&element)
        .map_err(|error| js_error(&error))?;
    Ok(element)
}

fn close_input(files: Vec<FileHandle>) {
    if let Some(open) = OPEN_INPUT.take() {
        open.element.remove();
        open.reply.send(Ok(files));
        // This may run inside the closure, which must outlive the call.
        spawn_local(async move { drop(open._on_end) });
    }
}

fn file_handle(file: File) -> FileHandle {
    // The page never holds more of it than what is being read.
    FileHandle::from_slices(file.name(), file.size() as u64, move |range| {
        read_slice(&file, range)
    })
}

fn read_slice(blob: &Blob, range: Range<u64>) -> DeviceFuture<Vec<u8>> {
    let (reply, answer) = DeviceFuture::channel();
    let slice = blob.slice_with_f64_and_f64(range.start as f64, range.end as f64);
    spawn_local(async move {
        let bytes = match slice {
            Ok(slice) => JsFuture::from(slice.array_buffer()).await,
            Err(error) => Err(error),
        };
        reply.send(
            bytes
                .map(|bytes| Uint8Array::new(&bytes).to_vec())
                .map_err(|error| js_error(&error)),
        );
    });
    answer
}

fn save(file: FileHandle, reply: DeviceReply<Option<FileHandle>>) {
    let options = Object::new();
    let _ = Reflect::set(&options, &"suggestedName".into(), &file.name().into());
    let picked = open_picker(SAVE_PICKER, &options);
    spawn_local(async move {
        reply.send(match picked {
            Some(picked) => save_picked(picked, &file).await,
            None => download(&file).await.map(|()| Some(file)),
        });
    });
}

async fn save_picked(
    picked: Result<Promise, JsValue>,
    file: &FileHandle,
) -> Result<Option<FileHandle>, DeviceError> {
    let target = match picked {
        Ok(picked) => JsFuture::from(picked).await,
        Err(error) => Err(error),
    };
    let target = match target {
        Ok(target) => target.unchecked_into::<FileSystemFileHandle>(),
        Err(error) if is_named(&error, "AbortError") => return Ok(None),
        // A page inside another site's may download but not ask where to.
        Err(error) if is_named(&error, "SecurityError") => {
            return download(file).await.map(|()| Some(file.clone()));
        }
        Err(error) => return Err(js_error(&error)),
    };
    writer::write(&target, file).await?;
    let saved = JsFuture::from(target.get_file())
        .await
        .map_err(|error| js_error(&error))?;
    Ok(Some(file_handle(saved.unchecked_into())))
}

async fn download(file: &FileHandle) -> Result<(), DeviceError> {
    let blob = match file.bytes() {
        Some(bytes) => new_blob(bytes),
        None => new_blob(&file.read().await?),
    };
    let started = blob.and_then(|blob| {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let address = Url::create_object_url_with_blob(&blob)?;
        let link = window
            .document()
            .ok_or(JsValue::NULL)?
            .create_element("a")?
            .unchecked_into::<HtmlAnchorElement>();
        link.set_href(&address);
        link.set_download(file.name());
        link.click();
        // The browser reads the address after the click.
        let forget = Closure::once_into_js(move || {
            let _ = Url::revoke_object_url(&address);
        });
        window.set_timeout_with_callback_and_timeout_and_arguments_0(
            forget.unchecked_ref(),
            DOWNLOAD_START_MS,
        )
    });
    started.map(drop).map_err(|error| js_error(&error))
}

fn new_blob(bytes: &[u8]) -> Result<Blob, JsValue> {
    Blob::new_with_u8_array_sequence(&Array::of1(&Uint8Array::from(bytes)))
}

async fn wait_for<T: JsCast>(promise: Promise) -> Result<T, JsValue> {
    JsFuture::from(promise).await.map(JsCast::unchecked_into)
}

type Directory = FileSystemDirectoryHandle;
