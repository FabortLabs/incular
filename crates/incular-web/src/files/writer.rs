//! Writes a file part by part. The new content takes the place of the old when
//! all of it is there.

use super::{new_blob, wait_for};
use crate::permissions::{get, js_error};
use incular_platform::{device::DeviceError, files::FileHandle};
use js_sys::{Array, Object, Promise, Reflect, Uint8Array};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::{FileSystemFileHandle, FileSystemWritableFileStream, Url, Worker};

/// Whether the page itself can write files. Safari learned it in version 26.
pub(super) fn has_writable() -> bool {
    web_sys::window()
        .and_then(|window| get(&window, "FileSystemFileHandle"))
        .and_then(|class| get(&class, "prototype"))
        .is_some_and(|methods| get(&methods, "createWritable").is_some())
}

pub(super) async fn write(
    target: &FileSystemFileHandle,
    file: &FileHandle,
) -> Result<(), DeviceError> {
    let stream: FileSystemWritableFileStream = wait_for(target.create_writable())
        .await
        .map_err(|error| js_error(&error))?;
    let copied = copy(&stream, file).await;
    let ended = if copied.is_ok() {
        stream.close()
    } else {
        stream.abort()
    };
    let ended = JsFuture::from(ended).await;
    copied.and(ended.map(drop).map_err(|error| js_error(&error)))
}

async fn copy(stream: &FileSystemWritableFileStream, file: &FileHandle) -> Result<(), DeviceError> {
    let mut parts = file.read_stream();
    while let Some(part) = parts.try_next().await? {
        // The browser gets a copy, since it reads after the call.
        let written = stream.write_with_js_u8_array(&Uint8Array::from(&*part));
        match written {
            Ok(written) => JsFuture::from(written).await.map(drop),
            Err(error) => Err(error),
        }
        .map_err(|error| js_error(&error))?;
    }
    Ok(())
}

thread_local! {
    /// The folders that the page has written to.
    static SEEN: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
}

/// Like [`write`], in the site's private folder.
pub(super) async fn write_in_worker<'a>(
    root: impl Iterator<Item = &'a str>,
    path: &'a str,
    file: &FileHandle,
) -> Result<(), DeviceError> {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let folders = root
        .chain(folders.split('/').filter(|name| !name.is_empty()))
        .collect::<Vec<_>>();
    // Once is enough to remove what an earlier page left behind.
    let is_first = SEEN.with_borrow_mut(|seen| seen.insert(folders.join("/")));
    let folders = folders.into_iter().map(JsValue::from).collect::<Array>();
    let unfinished = format!(".incular-{:x}", (js_sys::Math::random() * 1e15) as u64);
    let writer = WriterThread::start()?;
    writer
        .ask(&[
            ("folders", folders.into()),
            ("unfinished", unfinished.into()),
            ("sweep", is_first.into()),
        ])
        .await?;
    let copied = async {
        let mut parts = file.read_stream();
        while let Some(part) = parts.try_next().await? {
            writer
                .ask(&[("part", Uint8Array::from(&*part).into())])
                .await?;
        }
        Ok(())
    }
    .await;
    match copied {
        Ok(()) => writer.ask(&[("name", name.into())]).await,
        Err(error) => {
            let _ = writer.ask(&[]).await;
            Err(error)
        }
    }
}

struct WriterThread {
    worker: Worker,
    /// Of the script. Safari may read it after the worker is made.
    address: String,
}

impl WriterThread {
    fn start() -> Result<Self, DeviceError> {
        let start = || {
            let script = new_blob(include_bytes!("writer.js"))?;
            let address = Url::create_object_url_with_blob(&script)?;
            match Worker::new(&address) {
                Ok(worker) => Ok(Self { worker, address }),
                Err(error) => {
                    let _ = Url::revoke_object_url(&address);
                    Err(error)
                }
            }
        };
        start().map_err(|error: JsValue| js_error(&error))
    }

    /// Sends one message and waits for its answer.
    async fn ask(&self, fields: &[(&str, JsValue)]) -> Result<(), DeviceError> {
        let message = Object::new();
        for (key, value) in fields {
            let _ = Reflect::set(&message, &(*key).into(), value);
        }
        let sent = Cell::new(Ok(()));
        let answer = Promise::new(&mut |answered, failed| {
            self.worker.set_onmessage(Some(&answered));
            // Such as when the page's policy forbids the script.
            self.worker.set_onerror(Some(&failed));
            sent.set(self.worker.post_message(&message));
        });
        sent.into_inner().map_err(|error| js_error(&error))?;
        let answer = JsFuture::from(answer)
            .await
            .map_err(|error| js_error(&error))?;
        match get(&answer, "data") {
            Some(error) if !error.is_null() => Err(js_error(&error)),
            _ => Ok(()),
        }
    }
}

impl Drop for WriterThread {
    fn drop(&mut self) {
        self.worker.terminate();
        let _ = Url::revoke_object_url(&self.address);
    }
}
