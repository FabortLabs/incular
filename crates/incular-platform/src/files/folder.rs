//! A folder the app may read and write, wherever the system keeps it.

use super::{FileHandle, invalid};
use crate::device::{DeviceError, DeviceFuture, DeviceReply, spawn};
#[cfg(not(target_arch = "wasm32"))]
use std::any::Any;
use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

/// What hosts name their unfinished files with. They never show up in lists.
pub(super) const UNFINISHED: &str = ".incular-";

/// Something in a [`FolderHandle`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct FolderEntry {
    pub name: String,
    pub is_folder: bool,
    /// In bytes. `None` for folders, and where the system does not tell.
    pub size: Option<u64>,
}

impl FolderEntry {
    pub fn file(name: impl Into<String>, size: Option<u64>) -> Self {
        Self {
            name: name.into(),
            is_folder: false,
            size,
        }
    }

    pub fn folder(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            is_folder: true,
            size: None,
        }
    }

    /// Whether a host left it behind when it was stopped, for hosts to leave
    /// out of lists.
    #[must_use]
    pub fn is_unfinished(name: &str) -> bool {
        name.starts_with(UNFINISHED)
    }
}

/// What a folder or a file needs to live as long as it.
pub(super) type Guard = Arc<dyn std::any::Any + Send + Sync>;

type Handler = Arc<dyn Fn(FolderRequest) + Send + Sync>;

/// A folder of the app, or one that the user picked.
///
/// Paths are relative to it, with `/` between the names on every system. Calls
/// for the same file take effect in the order they are made, so an app may save
/// again without waiting for the last save.
#[derive(Clone)]
pub struct FolderHandle {
    name: Arc<str>,
    path: Option<Arc<Path>>,
    handler: Handler,
}

impl FolderHandle {
    /// A folder whose requests go to `handler`, for hosts. It runs on the thread
    /// of each caller, and gets only paths that stay inside the folder.
    pub fn new(
        name: impl Into<String>,
        handler: impl Fn(FolderRequest) + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into().into(),
            path: None,
            handler: Arc::new(handler),
        }
    }

    /// A folder on the disk, for hosts.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self::from_guarded_path(path, ())
    }

    /// A folder on the disk that the app may use while `guard` lives, for hosts.
    /// The files from it and its unfinished work keep it too.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_guarded_path(path: impl Into<PathBuf>, guard: impl Any + Send + Sync) -> Self {
        let path = path.into();
        let guard: Guard = Arc::new(guard);
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let root = path.clone();
        Self::new(name, move |request| {
            super::disk::answer(&root, &guard, request)
        })
        .at_path(path)
    }

    /// An empty folder that is only in memory, for tests.
    #[must_use]
    pub fn in_memory() -> Self {
        let files = Arc::new(Mutex::new(BTreeMap::new()));
        Self::new("memory", move |request| answer_in_memory(&files, request))
    }

    pub(super) fn at_path(mut self, path: PathBuf) -> Self {
        self.path = Some(path.into());
        self
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where the folder is, if it has a path. Browsers have none, nor do folders
    /// that are picked on Android. The app's own folder may not exist before the
    /// first file is written.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Finds a file without reading it. `None` if there is no such file.
    pub fn open(&self, path: impl AsRef<str>) -> DeviceFuture<Option<FileHandle>> {
        self.ask(path.as_ref(), |path, reply| FolderRequest::Open {
            path,
            reply,
        })
    }

    /// Reads all of a file into memory. `None` if there is no such file.
    pub fn read(&self, path: impl AsRef<str>) -> DeviceFuture<Option<Vec<u8>>> {
        self.ask(path.as_ref(), |path, reply| FolderRequest::Read {
            path,
            reply,
        })
    }

    /// Writes a file, in place of an earlier one, and makes the folders it is
    /// in. Wait for the answer before the app ends, or the write may not happen.
    ///
    /// Other readers see the old content or the new, never a part, even if the
    /// app ends meanwhile. A folder that is picked on Android cannot do that,
    /// and browsers show a new file empty until it is written.
    pub fn write(&self, path: impl AsRef<str>, data: impl Into<Vec<u8>>) -> DeviceFuture<()> {
        let file = FileHandle::from_bytes("", data);
        self.write_file(path, &file)
    }

    /// Like [`write`](Self::write), with the content of another file. It is
    /// never in memory as a whole, so this suits a video that the user picked.
    pub fn write_file(&self, path: impl AsRef<str>, file: &FileHandle) -> DeviceFuture<()> {
        self.ask(path.as_ref(), |path, reply| FolderRequest::Write {
            path,
            file: file.clone(),
            reply,
        })
    }

    /// What is in the folder at `path`, by name. `""` is this folder. A folder
    /// that does not exist is empty.
    pub fn list(&self, path: impl AsRef<str>) -> DeviceFuture<Vec<FolderEntry>> {
        let path = path.as_ref();
        if path.is_empty() {
            let (reply, answer) = DeviceFuture::channel();
            (self.handler)(FolderRequest::List {
                path: String::new(),
                reply,
            });
            return answer;
        }
        self.ask(path, |path, reply| FolderRequest::List { path, reply })
    }

    /// Removes a file, or a folder with everything in it. Does nothing if there
    /// is none. Later calls for what is in the folder wait for this one.
    pub fn remove(&self, path: impl AsRef<str>) -> DeviceFuture<()> {
        self.ask(path.as_ref(), |path, reply| FolderRequest::Remove {
            path,
            reply,
        })
    }

    /// Answers `request` in this folder, for hosts and tests.
    pub fn handle(&self, request: FolderRequest) {
        (self.handler)(request);
    }

    fn ask<T>(
        &self,
        path: &str,
        request: impl FnOnce(String, DeviceReply<T>) -> FolderRequest,
    ) -> DeviceFuture<T> {
        match relative(path) {
            Ok(()) => {
                let (reply, answer) = DeviceFuture::channel();
                (self.handler)(request(path.to_owned(), reply));
                answer
            }
            Err(error) => DeviceFuture::ready(Err(error)),
        }
    }
}

impl fmt::Debug for FolderHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FolderHandle")
            .field("name", &self.name)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// Whether `name` is one name, and not a way to somewhere else.
pub(super) fn is_plain(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['\0', '/'])
        // `C:name` and `\name` would lead elsewhere, `name:stream` hides data.
        && !(cfg!(windows) && name.contains(['\\', ':']))
}

/// Whether Windows takes `name` for another file, a device or the folder
/// itself, or allows no such file. It drops dots and spaces at the end.
fn is_other_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    let is_device = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || matches!(
            port,
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        );
    is_device
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|character| character < ' ' || "<>\"|?*".contains(character))
}

/// Refuses paths that could lead out of a folder, or to another file in it.
pub(super) fn relative(path: &str) -> Result<(), DeviceError> {
    let is_name = |name| is_plain(name) && !(cfg!(windows) && is_other_on_windows(name));
    if path.split('/').all(is_name) {
        Ok(())
    } else {
        Err(invalid(format!("`{path}` is not a path inside the folder")))
    }
}

/// What an application asks of a folder. All paths are relative and have at
/// least one name, except that [`List`](Self::List) takes an empty one.
#[derive(Debug)]
pub enum FolderRequest {
    Open {
        path: String,
        reply: DeviceReply<Option<FileHandle>>,
    },
    Read {
        path: String,
        reply: DeviceReply<Option<Vec<u8>>>,
    },
    Write {
        path: String,
        file: FileHandle,
        reply: DeviceReply<()>,
    },
    List {
        path: String,
        reply: DeviceReply<Vec<FolderEntry>>,
    },
    Remove {
        path: String,
        reply: DeviceReply<()>,
    },
}

impl FolderRequest {
    pub fn fail(self, error: DeviceError) {
        match self {
            Self::Open { reply, .. } => reply.send(Err(error)),
            Self::Read { reply, .. } => reply.send(Err(error)),
            Self::Write { reply, .. } | Self::Remove { reply, .. } => reply.send(Err(error)),
            Self::List { reply, .. } => reply.send(Err(error)),
        }
    }
}

type Memory = Mutex<BTreeMap<String, Arc<Vec<u8>>>>;

/// Answers at once, so that tests need no application.
fn answer_in_memory(files: &Arc<Memory>, request: FolderRequest) {
    let lock = || files.lock().unwrap_or_else(PoisonError::into_inner);
    match request {
        FolderRequest::Open { path, reply } => {
            let bytes = lock().get(&path).cloned();
            let name = path.rsplit('/').next().unwrap_or_default();
            reply.send(Ok(bytes.map(|bytes| FileHandle::from_shared(name, bytes))));
        }
        FolderRequest::Read { path, reply } => {
            let bytes = lock().get(&path).cloned();
            reply.send(Ok(bytes.map(|bytes| bytes.to_vec())));
        }
        FolderRequest::Write { path, file, reply } => {
            if let Some(bytes) = file.shared_bytes() {
                lock().insert(path, bytes);
                return reply.send(Ok(()));
            }
            let files = files.clone();
            drop(spawn(async move {
                let written = file.read().await.map(|bytes| {
                    files
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(path, Arc::new(bytes));
                });
                reply.send(written);
                Ok(())
            }));
        }
        FolderRequest::List { path, reply } => {
            let mut entries = Vec::<FolderEntry>::new();
            for (file, bytes) in &*lock() {
                let Some(rest) = inside(file, &path) else {
                    continue;
                };
                match rest.split_once('/') {
                    Some((folder, _)) if entries.iter().any(|entry| entry.name == folder) => {}
                    Some((folder, _)) => entries.push(FolderEntry::folder(folder)),
                    None => entries.push(FolderEntry::file(rest, Some(bytes.len() as u64))),
                }
            }
            entries.sort();
            reply.send(Ok(entries));
        }
        FolderRequest::Remove { path, reply } => {
            lock().retain(|file, _| *file != path && inside(file, &path).is_none());
            reply.send(Ok(()));
        }
    }
}

/// The path of `file` from `folder` on, if it is in there.
fn inside<'a>(file: &'a str, folder: &str) -> Option<&'a str> {
    if folder.is_empty() {
        Some(file)
    } else {
        file.strip_prefix(folder)?.strip_prefix('/')
    }
}
