//! Folders of the browser: the site's private ones, and those the user picked.

use super::{Directory, file_handle, is_named, wait_for, writer};
use crate::permissions::{get, js_error};
use incular_platform::{
    device::DeviceError,
    files::{FileHandle, FolderEntry, FolderHandle, FolderRequest, Turn},
};
use js_sys::{Array, AsyncIterator, IteratorNext, Promise};
use std::sync::atomic::{AtomicU32, Ordering};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    File, FileSystemFileHandle, FileSystemGetDirectoryOptions, FileSystemGetFileOptions,
    FileSystemHandle, FileSystemHandleKind, FileSystemRemoveOptions, StorageManager,
};

#[derive(Clone)]
pub(super) enum Root {
    /// The names lead to it from the site's private folder.
    Site([String; 2]),
    /// With a number that tells it from others.
    Picked(Directory, u32),
}

impl Root {
    /// What orders the calls for `path`.
    fn key(&self, path: &str) -> String {
        match self {
            Self::Site([app, kind]) => format!("{app}/{kind}/{path}"),
            // No app's ID has a colon.
            Self::Picked(_, id) => format!(":{id}/{path}"),
        }
    }

    /// `None` if it does not exist and `create` is false.
    async fn open(&self, create: bool) -> Result<Option<Directory>, JsValue> {
        match self {
            Self::Site(names) => {
                let storage = site_storage().ok_or(JsValue::NULL)?;
                let root = wait_for(storage.get_directory()).await?;
                descend(root, names.iter().map(String::as_str), create).await
            }
            Self::Picked(directory, _) => Ok(Some(directory.clone())),
        }
    }
}

/// Browsers have none on pages that are not served securely.
fn site_storage() -> Option<StorageManager> {
    let storage = get(&web_sys::window()?.navigator(), "storage")?;
    get(&storage, "getDirectory")?;
    Some(storage.unchecked_into())
}

pub(super) fn has_storage() -> bool {
    site_storage().is_some()
}

pub(super) fn picked(directory: Directory) -> FolderHandle {
    static NEXT: AtomicU32 = AtomicU32::new(0);

    let name = directory.name();
    let root = Root::Picked(directory, NEXT.fetch_add(1, Ordering::Relaxed));
    FolderHandle::new(name, move |request| answer(root.clone(), request))
}

pub(super) fn answer(root: Root, request: FolderRequest) {
    if matches!(root, Root::Site(_)) && !has_storage() {
        return request.fail(DeviceError::Unavailable);
    }
    let path = match &request {
        FolderRequest::Open { path, .. }
        | FolderRequest::Read { path, .. }
        | FolderRequest::Write { path, .. }
        | FolderRequest::List { path, .. }
        | FolderRequest::Remove { path, .. } => path.clone(),
    };
    let key = root.key(&path);
    let mut turn = if matches!(request, FolderRequest::Remove { .. }) {
        Turn::take_folder(key)
    } else {
        Turn::take(key)
    };
    spawn_local(async move {
        turn.ready().await;
        match request {
            FolderRequest::Open { reply, .. } => {
                let file = find(&root, &path).await;
                reply.send(file.map(|file| file.map(file_handle)).map_err(device_error));
            }
            FolderRequest::Read { reply, .. } => reply.send(read(&root, &path).await),
            FolderRequest::Write { file, reply, .. } => {
                reply.send(write(&root, &path, &file).await);
            }
            FolderRequest::List { reply, .. } => {
                reply.send(list(&root, &path).await.map_err(device_error));
            }
            FolderRequest::Remove { reply, .. } => {
                reply.send(remove(&root, &path).await.map_err(device_error));
            }
        }
        drop(turn);
    });
}

fn device_error(error: JsValue) -> DeviceError {
    if is_named(&error, "NotAllowedError") || is_named(&error, "SecurityError") {
        // The user took back the access, or blocks the data of sites.
        DeviceError::Unavailable
    } else {
        js_error(&error)
    }
}

/// `None` for what is not there, or is a file where a folder is asked for or
/// the other way round.
fn existing<T>(result: Result<T, JsValue>) -> Result<Option<T>, JsValue> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if is_named(&error, "NotFoundError") => Ok(None),
        Err(error) if is_named(&error, "TypeMismatchError") => Ok(None),
        Err(error) => Err(error),
    }
}

async fn descend(
    mut directory: Directory,
    names: impl Iterator<Item = &str>,
    create: bool,
) -> Result<Option<Directory>, JsValue> {
    let options = FileSystemGetDirectoryOptions::new();
    options.set_create(create);
    for name in names {
        let next = wait_for(directory.get_directory_handle_with_options(name, &options)).await;
        directory = if create {
            next?
        } else if let Some(next) = existing(next)? {
            next
        } else {
            return Ok(None);
        };
    }
    Ok(Some(directory))
}

/// The folder that `path` is in, and the last name.
async fn parent<'a>(
    root: &Root,
    path: &'a str,
    create: bool,
) -> Result<Option<(Directory, &'a str)>, JsValue> {
    let Some(directory) = root.open(create).await? else {
        return Ok(None);
    };
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let names = folders.split('/').filter(|name| !name.is_empty());
    let directory = descend(directory, names, create).await?;
    Ok(directory.map(|directory| (directory, name)))
}

async fn find(root: &Root, path: &str) -> Result<Option<File>, JsValue> {
    let Some((directory, name)) = parent(root, path, false).await? else {
        return Ok(None);
    };
    let handle = wait_for::<FileSystemFileHandle>(directory.get_file_handle(name)).await;
    match existing(handle)? {
        Some(handle) => existing(wait_for(handle.get_file()).await),
        None => Ok(None),
    }
}

async fn read(root: &Root, path: &str) -> Result<Option<Vec<u8>>, DeviceError> {
    match find(root, path).await.map_err(device_error)? {
        Some(file) => file_handle(file).read().await.map(Some),
        None => Ok(None),
    }
}

async fn write(root: &Root, path: &str, file: &FileHandle) -> Result<(), DeviceError> {
    if !writer::has_writable()
        && let Root::Site(names) = root
    {
        return writer::write_in_worker(names.iter().map(String::as_str), path, file).await;
    }
    let (directory, name) = parent(root, path, true)
        .await
        .map_err(device_error)?
        .ok_or(DeviceError::Unavailable)?;
    let is_new = existing(wait_for::<JsValue>(directory.get_file_handle(name)).await)
        .map_err(device_error)?
        .is_none();
    let options = FileSystemGetFileOptions::new();
    options.set_create(true);
    let target = wait_for(directory.get_file_handle_with_options(name, &options))
        .await
        .map_err(device_error)?;
    let written = writer::write(&target, file).await;
    if written.is_err() && is_new {
        // Creating the handle left an empty file.
        let _ = JsFuture::from(directory.remove_entry(name)).await;
    }
    written
}

async fn list(root: &Root, path: &str) -> Result<Vec<FolderEntry>, JsValue> {
    let Some(directory) = root.open(false).await? else {
        return Ok(Vec::new());
    };
    let names = path.split('/').filter(|name| !name.is_empty());
    let Some(directory) = descend(directory, names, false).await? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    let (mut files, sizes) = (Vec::new(), Array::new());
    let handles = directory.values().unchecked_into::<AsyncIterator>();
    loop {
        let next = wait_for::<IteratorNext>(handles.next()?.unchecked_into()).await?;
        if next.done() {
            break;
        }
        let handle = next.value().unchecked_into::<FileSystemHandle>();
        if FolderEntry::is_unfinished(&handle.name()) {
            continue;
        }
        if handle.kind() == FileSystemHandleKind::Directory {
            entries.push(FolderEntry::folder(handle.name()));
        } else {
            files.push(handle.name());
            sizes.push(&handle.unchecked_into::<FileSystemFileHandle>().get_file());
        }
    }
    // All at once: one by one takes a turn of the page for each.
    let sizes = wait_for::<Array>(Promise::all_settled(&sizes)).await?;
    for (name, settled) in files.into_iter().zip(sizes.iter()) {
        // Without a value it was removed meanwhile.
        if let Some(file) = get(&settled, "value") {
            let size = file.unchecked_into::<File>().size() as u64;
            entries.push(FolderEntry::file(name, Some(size)));
        }
    }
    entries.sort();
    Ok(entries)
}

async fn remove(root: &Root, path: &str) -> Result<(), JsValue> {
    let Some((directory, name)) = parent(root, path, false).await? else {
        return Ok(());
    };
    let options = FileSystemRemoveOptions::new();
    options.set_recursive(true);
    let removed = JsFuture::from(directory.remove_entry_with_options(name, &options)).await;
    existing(removed).map(drop)
}
