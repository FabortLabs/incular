//! Answers `incular_platform::files` with the document picker and the photo
//! picker, one at a time. Neither needs a permission.

use super::front_controller;
use block2::RcBlock;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceReply, post_to_ui_thread, spawn, spawn_blocking},
    files::{
        FileFilter, FileHandle, FilesCapabilities, FilesRequest, FolderHandle, PickReply,
        answer_storage, install_host,
    },
};
use objc2::{
    MainThreadOnly, Message as _, define_class, extern_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{MainThreadMarker, NSArray, NSError, NSItemProvider, NSString, NSURL};
use objc2_photos_ui::{
    PHPickerConfiguration, PHPickerConfigurationAssetRepresentationMode, PHPickerFilter,
    PHPickerResult,
};
use objc2_ui_kit::{
    UIAdaptivePresentationControllerDelegate, UIDocumentPickerDelegate,
    UIDocumentPickerViewController, UIPresentationController, UIResponder, UIViewController,
};
use objc2_uniform_type_identifiers::UTType;
use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const ANY_IMAGE: &str = "public.image";

/// Takes requests from any thread.
pub(super) fn install() {
    install_host(
        FilesCapabilities::all(CapabilitySupport::Supported),
        |request| match request {
            FilesRequest::Open { filter, reply } => {
                post_to_ui_thread(move || open_documents(&filter, reply));
            }
            FilesRequest::PickPhotos { reply } => post_to_ui_thread(|| open_photos(reply)),
            FilesRequest::Save { file, reply } => save(file, reply),
            FilesRequest::PickFolder { reply } => post_to_ui_thread(|| open_folder(reply)),
            FilesRequest::Storage {
                storage,
                app_id,
                request,
            } => answer_storage(storage, &app_id, request),
        },
    );
}

/// What to do with the user's choice.
enum Waiting {
    Files(PickReply),
    Folder(DeviceReply<Option<FolderHandle>>),
    /// The picker copies the file from its temporary place.
    Save(DeviceReply<Option<FileHandle>>, FileHandle, TemporaryFile),
}

impl Waiting {
    fn fail(self, error: DeviceError) {
        match self {
            Self::Files(reply) => reply.send(Err(error)),
            Self::Folder(reply) => reply.send(Err(error)),
            Self::Save(reply, ..) => reply.send(Err(error)),
        }
    }

    fn cancel(self) {
        match self {
            Self::Files(reply) => reply.send(Ok(Vec::new())),
            Self::Folder(reply) => reply.send(Ok(None)),
            Self::Save(reply, ..) => reply.send(Ok(None)),
        }
    }

    fn finish(self, urls: &NSArray<NSURL>) {
        let paths: Vec<_> = urls.iter().filter_map(|url| path_of(&url)).collect();
        match self {
            // UIKit copied them for the app, which has to remove them.
            Self::Files(reply) => reply.send(Ok(paths
                .into_iter()
                .map(|path| FileHandle::from_path(&path).with_guard(TemporaryFile(path)))
                .collect())),
            Self::Folder(reply) => reply.send(Ok(urls.firstObject().and_then(|url| {
                let path = path_of(&url)?;
                Some(FolderHandle::from_guarded_path(path, Access::new(url)))
            }))),
            Self::Save(reply, file, _temporary) => {
                let name = paths.first().and_then(|path| path.file_name());
                reply.send(Ok(name.map(|name| file.with_name(name.to_string_lossy()))));
            }
        }
    }
}

struct Open {
    picker: Retained<UIViewController>,
    /// The pickers do not keep it.
    _delegate: Retained<PickerDelegate>,
    waiting: Waiting,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn take_waiting() -> Option<Waiting> {
    OPEN.take().map(|open| open.waiting)
}

define_class!(
    // SAFETY: `NSObject` has no rules for subclasses, and there is no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularPickerDelegate"]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl UIDocumentPickerDelegate for PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked_documents(
            &self,
            _picker: &UIDocumentPickerViewController,
            urls: &NSArray<NSURL>,
        ) {
            if let Some(waiting) = take_waiting() {
                waiting.finish(urls);
            }
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _picker: &UIDocumentPickerViewController) {
            if let Some(waiting) = take_waiting() {
                waiting.cancel();
            }
        }
    }

    /// The user swiped the sheet away.
    unsafe impl UIAdaptivePresentationControllerDelegate for PickerDelegate {
        #[unsafe(method(presentationControllerDidDismiss:))]
        fn dismissed(&self, _controller: &UIPresentationController) {
            if let Some(waiting) = take_waiting() {
                waiting.cancel();
            }
        }
    }

    /// `PHPickerViewControllerDelegate`, which `objc2-photos-ui` has only for
    /// macOS.
    impl PickerDelegate {
        #[unsafe(method(picker:didFinishPicking:))]
        fn picked_photos(&self, picker: &PhotoPicker, results: &NSArray<PHPickerResult>) {
            // The app may open another picker once it has the answer, and UIKit
            // refuses that until this one is gone.
            let results = results.retain();
            let gone = RcBlock::new(move || {
                if let Some(Waiting::Files(reply)) = take_waiting() {
                    load_photos(&results, reply);
                }
            });
            picker.dismissViewControllerAnimated_completion(true, Some(&gone));
        }
    }
);

extern_class!(
    /// `objc2-photos-ui` has it only for macOS.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PHPickerViewController"]
    struct PhotoPicker;
);

impl PickerDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        // SAFETY: `NSObject`'s initializer.
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

/// Shows the picker that `make` returns over what is in front.
fn present(
    waiting: Waiting,
    make: impl FnOnce(MainThreadMarker, &PickerDelegate) -> Retained<UIViewController>,
) {
    let (Some(mtm), Some(front)) = (MainThreadMarker::new(), front_controller()) else {
        return waiting.fail(DeviceError::Unavailable);
    };
    let is_busy = OPEN.with_borrow(|open| {
        open.as_ref()
            .is_some_and(|open| open.picker.presentingViewController().is_some())
    });
    if is_busy {
        return waiting.fail(DeviceError::Busy);
    }
    let delegate = PickerDelegate::new(mtm);
    let picker = make(mtm, &delegate);
    if let Some(sheet) = picker.presentationController() {
        // SAFETY: a weak reference; `OPEN` keeps the delegate meanwhile.
        unsafe { sheet.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
    }
    // An earlier one that UIKit closed without a word.
    let earlier = OPEN.replace(Some(Open {
        picker: picker.clone(),
        _delegate: delegate,
        waiting,
    }));
    if let Some(earlier) = earlier {
        earlier.waiting.cancel();
    }
    front.presentViewController_animated_completion(&picker, true, None);
    // UIKit only logs that it refused, such as while another one still closes.
    if picker.presentingViewController().is_none()
        && let Some(waiting) = take_waiting()
    {
        waiting.fail(DeviceError::Unavailable);
    }
}

fn open_documents(filter: &FileFilter, reply: PickReply) {
    let types = content_types(filter);
    let many = reply.takes_many();
    present(Waiting::Files(reply), |mtm, delegate| {
        // With a copy, a file from the cloud is on the device before the app
        // reads it, and the app needs no access to others' folders.
        let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
            mtm.alloc(),
            &types,
            true,
        );
        picker.setAllowsMultipleSelection(many);
        picker.setDelegate(Some(ProtocolObject::from_ref(delegate)));
        picker.into_super()
    });
}

fn open_folder(reply: DeviceReply<Option<FolderHandle>>) {
    let types = content_type_list("public.folder");
    present(Waiting::Folder(reply), |mtm, delegate| {
        let picker =
            UIDocumentPickerViewController::initForOpeningContentTypes(mtm.alloc(), &types);
        picker.setDelegate(Some(ProtocolObject::from_ref(delegate)));
        picker.into_super()
    });
}

fn save(file: FileHandle, reply: DeviceReply<Option<FileHandle>>) {
    drop(spawn(async move {
        let written = spawn_blocking(move || {
            let temporary = TemporaryFile::new(file.name())?;
            let mut target = fs::File::create(&temporary.0).map_err(|error| io_error(&error))?;
            file.copy_to(&mut target)?;
            Ok((file, temporary))
        });
        match written.await {
            Ok((file, temporary)) => post_to_ui_thread(move || {
                let url =
                    NSURL::fileURLWithPath(&NSString::from_str(&temporary.0.to_string_lossy()));
                let urls = NSArray::from_retained_slice(&[url]);
                present(Waiting::Save(reply, file, temporary), |mtm, delegate| {
                    let picker = UIDocumentPickerViewController::initForExportingURLs_asCopy(
                        mtm.alloc(),
                        &urls,
                        true,
                    );
                    picker.setDelegate(Some(ProtocolObject::from_ref(delegate)));
                    picker.into_super()
                });
            }),
            Err(error) => reply.send(Err(error)),
        }
        Ok(())
    }));
}

fn open_photos(reply: PickReply) {
    let limit = isize::from(!reply.takes_many());
    present(Waiting::Files(reply), |mtm, delegate| {
        // SAFETY: plain objects and properties. `PhotoPicker` and the method
        // of the delegate are declared as in PhotosUI's headers.
        unsafe {
            let configuration = PHPickerConfiguration::new();
            configuration.setFilter(Some(&PHPickerFilter::imagesFilter()));
            // 0 stands for any number.
            configuration.setSelectionLimit(limit);
            // Pictures come as JPEG instead of HEIC, which few decoders read.
            configuration.setPreferredAssetRepresentationMode(
                PHPickerConfigurationAssetRepresentationMode::Compatible,
            );
            let picker: Allocated<PhotoPicker> = mtm.alloc();
            let picker: Retained<PhotoPicker> =
                msg_send![picker, initWithConfiguration: &*configuration];
            let _: () = msg_send![&*picker, setDelegate: delegate];
            picker.into_super()
        }
    });
}

fn load_photos(results: &NSArray<PHPickerResult>, reply: PickReply) {
    let photos: Vec<_> = results
        .iter()
        // SAFETY: a plain property.
        .map(|result| load_photo(&*unsafe { result.itemProvider() }))
        .collect();
    drop(spawn(async move {
        let files = async {
            let mut files = Vec::with_capacity(photos.len());
            for photo in photos {
                files.push(photo.await?);
            }
            Ok(files)
        };
        reply.send(files.await);
        Ok(())
    }));
}

fn load_photo(provider: &NSItemProvider) -> DeviceFuture<FileHandle> {
    let (reply, answer) = DeviceFuture::channel();
    let reply = Cell::new(Some(reply));
    let done = RcBlock::new(move |url: *mut NSURL, error: *mut NSError| {
        let Some(reply) = reply.take() else { return };
        // SAFETY: null, or objects that live for the call.
        let (url, error) = unsafe { (url.as_ref(), error.as_ref()) };
        reply.send(match url.and_then(path_of) {
            Some(path) => keep_photo(&path),
            None => Err(
                error.map_or(DeviceError::Unavailable, |error| DeviceError::Platform {
                    code: error.code() as i64,
                    message: error.localizedDescription().to_string(),
                }),
            ),
        });
    });
    // SAFETY: the block holds only what may move between threads, and is called
    // once.
    unsafe {
        provider.loadFileRepresentationForTypeIdentifier_completionHandler(
            &NSString::from_str(ANY_IMAGE),
            &done,
        );
    }
    answer
}

/// The system removes the file when the block that got it returns.
fn keep_photo(path: &Path) -> Result<FileHandle, DeviceError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let kept = TemporaryFile::new(&name)?;
    fs::rename(path, &kept.0)
        .or_else(|_| fs::copy(path, &kept.0).map(drop))
        .map_err(|error| io_error(&error))?;
    Ok(FileHandle::from_path(&kept.0).with_guard(kept))
}

/// A file in a temporary folder of its own, both removed with this.
struct TemporaryFile(PathBuf);

impl TemporaryFile {
    fn new(name: &str) -> Result<Self, DeviceError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let folder = std::env::temp_dir().join(format!(
            "incular-files-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&folder).map_err(|error| io_error(&error))?;
        Ok(Self(folder.join(name)))
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        // Only if nothing else is in it: UIKit puts several files in one.
        if let Some(folder) = self.0.parent() {
            let _ = fs::remove_dir(folder);
        }
    }
}

/// The app may use a folder of others only between these two calls.
struct Access {
    url: Retained<NSURL>,
    started: bool,
}

impl Access {
    fn new(url: Retained<NSURL>) -> Self {
        // SAFETY: `drop` makes the call that belongs to it.
        let started = unsafe { url.startAccessingSecurityScopedResource() };
        Self { url, started }
    }
}

impl Drop for Access {
    fn drop(&mut self) {
        if self.started {
            // SAFETY: once for the call in `new`.
            unsafe { self.url.stopAccessingSecurityScopedResource() };
        }
    }
}

/// Every file, if iOS does not know one of the types.
fn content_types(filter: &FileFilter) -> Retained<NSArray<UTType>> {
    let extensions = filter
        .extensions()
        .iter()
        .map(|name| UTType::typeWithFilenameExtension(&NSString::from_str(name)));
    let mime_types = filter.mime_types().iter().map(|name| match &**name {
        "image/*" => content_type(ANY_IMAGE),
        "audio/*" => content_type("public.audio"),
        "video/*" => content_type("public.movie"),
        "text/*" => content_type("public.text"),
        // iOS makes up a type for a name it does not know. No file has it.
        name => {
            UTType::typeWithMIMEType(&NSString::from_str(name)).filter(|kind| !kind.isDynamic())
        }
    });
    let types: Option<Vec<_>> = extensions.chain(mime_types).collect();
    match types {
        Some(types) if !types.is_empty() => NSArray::from_retained_slice(&types),
        _ => content_type_list("public.item"),
    }
}

fn content_type_list(identifier: &str) -> Retained<NSArray<UTType>> {
    let types: Vec<_> = content_type(identifier).into_iter().collect();
    NSArray::from_retained_slice(&types)
}

fn content_type(identifier: &str) -> Option<Retained<UTType>> {
    UTType::typeWithIdentifier(&NSString::from_str(identifier))
}

fn path_of(url: &NSURL) -> Option<PathBuf> {
    url.path().map(|path| path.to_string().into())
}

fn io_error(error: &io::Error) -> DeviceError {
    DeviceError::Platform {
        code: error.raw_os_error().unwrap_or(0).into(),
        message: error.to_string(),
    }
}
