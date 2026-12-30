//! Files the user picks, and the app's own storage, with the same calls on
//! every platform.
//!
//! [`open`] and [`save`] show the system's picker, which lets the app reach
//! what the user chose and nothing else, so no permission is involved.
//! [`app_data`] and [`cache`] are folders of the app itself.
//!
//! The functions need no context and may be called from any thread. A picker
//! opens with the call: make it in the click handler, because a browser allows
//! it only there. A picker that the user closes answers `None` or no files.
//!
//! ```no_run
//! use incular_platform::{device::DeviceError, files};
//!
//! # async fn import() -> Result<(), DeviceError> {
//! if let Some(file) = files::open(["csv", "txt"]).await? {
//!     let bytes = file.read().await?;
//!     files::app_data("com.example.notes")
//!         .write("imported.csv", bytes)
//!         .await?;
//! }
//! # Ok(())
//! # }
//! ```

#[cfg(not(target_arch = "wasm32"))]
mod disk;
mod filter;
mod folder;
mod handle;
mod turns;

#[cfg(not(target_arch = "wasm32"))]
pub use disk::replace_file;
pub use filter::FileFilter;
pub use folder::{FolderEntry, FolderHandle, FolderRequest};
pub use handle::{FileHandle, FileReader};
pub use turns::Turn;

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::{
    io,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

/// Lets the user pick one file.
///
/// `filter` takes what [`FileFilter::new`] does, such as `["png", "jpg"]`, or
/// [`FileFilter::any`]. It is a help for the user, who can get around it on
/// most systems, so check what the file contains.
pub fn open(filter: impl Into<FileFilter>) -> DeviceFuture<Option<FileHandle>> {
    let (reply, answer) = PickReply::one();
    HOST.send(FilesRequest::Open {
        filter: filter.into(),
        reply,
    });
    answer
}

/// Lets the user pick any number of files. No files means that the user closed
/// the picker.
pub fn open_many(filter: impl Into<FileFilter>) -> DeviceFuture<Vec<FileHandle>> {
    let (reply, answer) = PickReply::many();
    HOST.send(FilesRequest::Open {
        filter: filter.into(),
        reply,
    });
    answer
}

/// Lets the user pick one picture, on a phone from the photo library.
pub fn pick_photo() -> DeviceFuture<Option<FileHandle>> {
    let (reply, answer) = PickReply::one();
    HOST.send(FilesRequest::PickPhotos { reply });
    answer
}

/// Lets the user pick any number of pictures. No files means that the user
/// closed the picker.
pub fn pick_photos() -> DeviceFuture<Vec<FileHandle>> {
    let (reply, answer) = PickReply::many();
    HOST.send(FilesRequest::PickPhotos { reply });
    answer
}

/// Lets the user choose where to save `data`, with `name` as the suggestion,
/// and writes it there. `None` means that the user closed the picker.
///
/// A browser without a save dialog downloads the file instead. The app does
/// not learn then whether the user kept it.
pub fn save(name: impl Into<String>, data: impl Into<Vec<u8>>) -> DeviceFuture<Option<FileHandle>> {
    let name = name.into();
    if name.trim().is_empty() || !folder::is_plain(&name) {
        return DeviceFuture::ready(Err(invalid(format!("`{name}` is not a file name"))));
    }
    let file = FileHandle::from_bytes(name, data);
    HOST.ask(|reply| FilesRequest::Save { file, reply })
}

/// Lets the user pick a folder, to read and write everything in it.
///
/// Check [`capabilities`] first: some browsers have no such picker.
pub fn pick_folder() -> DeviceFuture<Option<FolderHandle>> {
    HOST.ask(|reply| FilesRequest::PickFolder { reply })
}

/// The app's own folder for what must last. It is removed with the app, or in
/// a browser with the data of the site.
///
/// `app_id` is the stable ID of the app, normally a reverse domain name. It
/// keeps apps apart that share a user's data folder or a web address.
#[must_use]
pub fn app_data(app_id: impl Into<String>) -> FolderHandle {
    storage(Storage::Data, app_id.into())
}

/// The app's own folder for what it can make again. The system may empty it
/// when space runs out. `app_id` is as for [`app_data`].
#[must_use]
pub fn cache(app_id: impl Into<String>) -> FolderHandle {
    storage(Storage::Cache, app_id.into())
}

fn storage(storage: Storage, app_id: String) -> FolderHandle {
    if !is_app_id(&app_id) {
        return FolderHandle::new(app_id, |request| {
            request.fail(invalid("the app's ID must be a plain name".into()));
        });
    }
    let path = storage_path(storage, &app_id);
    let name = app_id.clone();
    let folder = FolderHandle::new(name, move |request| {
        HOST.send(FilesRequest::Storage {
            storage,
            app_id: app_id.clone(),
            request,
        });
    });
    match path {
        Some(path) => folder.at_path(path),
        None => folder,
    }
}

/// The ID becomes the name of a folder.
fn is_app_id(id: &str) -> bool {
    !id.trim().is_empty() && !id.contains(['/', '\\', ':']) && folder::relative(id).is_ok()
}

#[cfg(target_arch = "wasm32")]
fn storage_path(_storage: Storage, _app_id: &str) -> Option<PathBuf> {
    None
}

/// Apart from what the framework itself keeps for the app.
#[cfg(not(target_arch = "wasm32"))]
fn storage_path(storage: Storage, app_id: &str) -> Option<PathBuf> {
    let directory = match storage {
        Storage::Data => crate::application_data_local_directory(app_id),
        Storage::Cache => crate::application_cache_directory(app_id),
    };
    directory.map(|directory| directory.join("files"))
}

/// What the files API can do here. Never shows a picker.
///
/// All of it is [`CapabilitySupport::Unknown`] before the application runs and
/// in tests.
#[must_use]
pub fn capabilities() -> FilesCapabilities {
    *CAPABILITIES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// See [`capabilities`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FilesCapabilities {
    /// [`open`] and [`open_many`].
    pub open: CapabilitySupport,
    /// [`pick_photo`] and [`pick_photos`].
    pub pick_photos: CapabilitySupport,
    /// [`save`].
    pub save: CapabilitySupport,
    /// Whether [`save`] asks where to. If not, the file is downloaded.
    pub choose_save_location: CapabilitySupport,
    /// [`pick_folder`].
    pub pick_folder: CapabilitySupport,
    /// [`app_data`] and [`cache`].
    pub app_storage: CapabilitySupport,
}

impl FilesCapabilities {
    #[must_use]
    pub const fn all(support: CapabilitySupport) -> Self {
        Self {
            open: support,
            pick_photos: support,
            save: support,
            choose_save_location: support,
            pick_folder: support,
            app_storage: support,
        }
    }
}

/// Which folder of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Storage {
    Data,
    Cache,
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum FilesRequest {
    Open {
        filter: FileFilter,
        reply: PickReply,
    },
    PickPhotos {
        reply: PickReply,
    },
    /// Write `file` where the user says, with its name as the suggestion.
    Save {
        file: FileHandle,
        reply: DeviceReply<Option<FileHandle>>,
    },
    PickFolder {
        reply: DeviceReply<Option<FolderHandle>>,
    },
    /// Something to do in a folder of the app. Native hosts call
    /// `answer_storage`, tests [`FolderHandle::handle`] of a folder
    /// [in memory](FolderHandle::in_memory).
    Storage {
        storage: Storage,
        app_id: String,
        request: FolderRequest,
    },
}

impl FilesRequest {
    /// Answers as if the user closed the picker. Storage has none and answers
    /// [`DeviceError::Unavailable`].
    pub fn cancel(self) {
        match self {
            Self::Open { reply, .. } | Self::PickPhotos { reply } => reply.send(Ok(Vec::new())),
            Self::Save { reply, .. } => reply.send(Ok(None)),
            Self::PickFolder { reply } => reply.send(Ok(None)),
            Self::Storage { request, .. } => request.fail(DeviceError::Unavailable),
        }
    }

    pub fn fail(self, error: DeviceError) {
        match self {
            Self::Open { reply, .. } | Self::PickPhotos { reply } => reply.send(Err(error)),
            Self::Save { reply, .. } => reply.send(Err(error)),
            Self::PickFolder { reply } => reply.send(Err(error)),
            Self::Storage { request, .. } => request.fail(error),
        }
    }
}

/// Where a host sends the files that the user picked.
#[derive(Debug)]
pub struct PickReply(Picked);

#[derive(Debug)]
enum Picked {
    One(DeviceReply<Option<FileHandle>>),
    Many(DeviceReply<Vec<FileHandle>>),
}

impl PickReply {
    fn one() -> (Self, DeviceFuture<Option<FileHandle>>) {
        let (reply, answer) = DeviceFuture::channel();
        (Self(Picked::One(reply)), answer)
    }

    fn many() -> (Self, DeviceFuture<Vec<FileHandle>>) {
        let (reply, answer) = DeviceFuture::channel();
        (Self(Picked::Many(reply)), answer)
    }

    /// Whether the picker should let the user pick more than one.
    #[must_use]
    pub const fn takes_many(&self) -> bool {
        matches!(self.0, Picked::Many(_))
    }

    /// Answers with the files, none if the user closed the picker. A caller who
    /// wants one gets the first.
    pub fn send(self, files: Result<Vec<FileHandle>, DeviceError>) {
        match self.0 {
            Picked::One(reply) => reply.send(files.map(|files| files.into_iter().next())),
            Picked::Many(reply) => reply.send(files),
        }
    }
}

static HOST: DeviceHost<FilesRequest> = DeviceHost::new();
static CAPABILITIES: Mutex<FilesCapabilities> =
    Mutex::new(FilesCapabilities::all(CapabilitySupport::Unknown));

/// Installs what answers the requests, in place of any earlier one. Shells call
/// it when the application starts; tests use [`fake`]. `handler` runs on the
/// thread of each caller.
pub fn install_host(
    capabilities: FilesCapabilities,
    handler: impl Fn(FilesRequest) + Send + Sync + 'static,
) {
    *CAPABILITIES.lock().unwrap_or_else(PoisonError::into_inner) = capabilities;
    HOST.install(handler);
}

/// Answers [`FilesRequest::Storage`] with folders on the disk, for native
/// hosts.
#[cfg(not(target_arch = "wasm32"))]
pub fn answer_storage(storage: Storage, app_id: &str, request: FolderRequest) {
    match storage_path(storage, app_id) {
        Some(root) => FolderHandle::from_path(root).handle(request),
        None => request.fail(DeviceError::Unavailable),
    }
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::files::{self, FileHandle, FilesRequest, FolderHandle};
///
/// let storage = FolderHandle::in_memory();
/// let _files = files::fake(move |request| match request {
///     FilesRequest::Open { reply, .. } => {
///         reply.send(Ok(vec![FileHandle::from_bytes("notes.txt", "Hello")]));
///     }
///     FilesRequest::Storage { request, .. } => storage.handle(request),
///     other => other.cancel(),
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(FilesRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

fn invalid(message: String) -> DeviceError {
    DeviceError::Platform { code: 0, message }
}

fn io_error(error: &io::Error) -> DeviceError {
    DeviceError::Platform {
        code: error.raw_os_error().unwrap_or(0).into(),
        message: error.to_string(),
    }
}
