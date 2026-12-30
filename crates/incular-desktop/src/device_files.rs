//! Answers `incular_platform::files` with the dialogs of the window in front
//! and folders on the disk.

use crate::RuntimeWakeEvent;
use incular_platform::{
    CapabilitySupport, DocumentDescriptor, FileContentType, FileDialogError, FileDialogFilter,
    FileDialogFilterId, FileDialogOptions, FileExtension,
    device::{DeviceError, DeviceReply, spawn, spawn_blocking},
    files::{
        FileFilter, FileHandle, FilesCapabilities, FilesRequest, FolderHandle, PickReply,
        answer_storage, install_host,
    },
};
use incular_runtime::FileDialogService;
use winit::event_loop::EventLoopProxy;

/// Pickers go to the event loop, which knows the windows. Once it has ended,
/// they are dropped, which their callers see as a stopped application.
pub(crate) fn install(proxy: EventLoopProxy<RuntimeWakeEvent>) {
    install_host(
        FilesCapabilities::all(CapabilitySupport::Supported),
        move |request| match request {
            FilesRequest::Storage {
                storage,
                app_id,
                request,
            } => answer_storage(storage, &app_id, request),
            request => {
                let _ = proxy.send_event(RuntimeWakeEvent::Files(request));
            }
        },
    );
}

/// Opens the dialog for `request` over the window of `dialogs`.
pub(crate) fn start(request: FilesRequest, dialogs: Option<FileDialogService>) {
    let Some(dialogs) = dialogs else {
        return request.fail(DeviceError::Unavailable);
    };
    match request {
        FilesRequest::Open { filter, reply } => open(&dialogs, &filter, reply),
        FilesRequest::PickPhotos { reply } => open(&dialogs, &FileFilter::images(), reply),
        FilesRequest::Save { file, reply } => save(&dialogs, file, reply),
        FilesRequest::PickFolder { reply } => {
            match dialogs.request_select_folder(FileDialogOptions::new()) {
                Ok(picked) => run(reply, async {
                    let folder = picked.await.map_err(device_error)?;
                    Ok(folder.map(FolderHandle::from_path))
                }),
                Err(error) => reply.send(Err(device_error(error))),
            }
        }
        request @ FilesRequest::Storage { .. } => request.fail(DeviceError::Unsupported),
    }
}

fn open(dialogs: &FileDialogService, filter: &FileFilter, reply: PickReply) {
    let picked = dialog_filter(dialogs, filter)
        .and_then(|filter| FileDialogOptions::new().filters(filter))
        .map_err(FileDialogError::from)
        .and_then(|options| {
            Ok(if reply.takes_many() {
                Picking::Many(dialogs.request_open_files(options)?)
            } else {
                Picking::One(dialogs.request_open_file(options)?)
            })
        });
    let picking = match picked {
        Ok(picking) => picking,
        Err(error) => return reply.send(Err(device_error(error))),
    };
    drop(spawn(async move {
        let documents = match picking {
            Picking::One(picked) => picked.await.map(|one| one.into_iter().collect()),
            Picking::Many(picked) => picked.await.map(Option::unwrap_or_default),
        };
        reply.send(match documents {
            // Looks at the disk.
            Ok(documents) => {
                spawn_blocking(move || {
                    let paths = documents.into_iter().map(DocumentDescriptor::into_path);
                    Ok(paths.map(FileHandle::from_path).collect())
                })
                .await
            }
            Err(error) => Err(device_error(error)),
        });
        Ok(())
    }));
}

enum Picking {
    One(incular_runtime::FileDialogRequest<Option<DocumentDescriptor>>),
    Many(incular_runtime::FileDialogRequest<Option<Vec<DocumentDescriptor>>>),
}

fn save(dialogs: &FileDialogService, file: FileHandle, reply: DeviceReply<Option<FileHandle>>) {
    // An unusual extension needs no filter.
    let filter = dialog_filter(dialogs, &FileFilter::new([file.extension()])).unwrap_or(None);
    let picked = FileDialogOptions::new()
        .filters(filter)
        .and_then(|options| options.suggested_file_name(file.name()))
        .map_err(FileDialogError::from)
        .and_then(|options| dialogs.request_save_file(options));
    match picked {
        Ok(picked) => run(reply, async move {
            let Some(target) = picked.await.map_err(device_error)? else {
                return Ok(None);
            };
            spawn_blocking(move || {
                let path = target.into_path();
                // In place: a sandbox lets the app write this file, but
                // perhaps nothing beside it.
                let mut target =
                    std::fs::File::create(&path).map_err(|error| DeviceError::Platform {
                        code: error.raw_os_error().unwrap_or(0).into(),
                        message: error.to_string(),
                    })?;
                file.copy_to(&mut target)?;
                Ok(Some(FileHandle::from_path(path)))
            })
            .await
        }),
        Err(error) => reply.send(Err(device_error(error))),
    }
}

fn run<T: Send + 'static>(
    reply: DeviceReply<T>,
    work: impl Future<Output = Result<T, DeviceError>> + Send + 'static,
) {
    drop(spawn(async move {
        reply.send(work.await);
        Ok(())
    }));
}

/// No filter shows every file. That is also the way out for a type the dialogs
/// here cannot name.
fn dialog_filter(
    dialogs: &FileDialogService,
    filter: &FileFilter,
) -> Result<Option<FileDialogFilter>, incular_platform::FileDialogValidationError> {
    let (extensions, mime_types) = if dialogs.capabilities().mime_type_filters.is_supported() {
        (filter.extensions().to_vec(), filter.mime_types())
    } else {
        (filter.as_extensions(), &[][..])
    };
    if extensions.is_empty() && mime_types.is_empty() {
        return Ok(None);
    }
    let label = filter.label_text().map_or_else(
        || {
            let extensions = extensions.iter().map(|extension| format!("*.{extension}"));
            let types = extensions.chain(mime_types.iter().cloned());
            types.collect::<Vec<_>>().join(", ")
        },
        str::to_owned,
    );
    FileDialogFilter::new(
        FileDialogFilterId::new("files")?,
        Some(label),
        extensions
            .iter()
            .map(FileExtension::new)
            .collect::<Result<Vec<_>, _>>()?,
        mime_types
            .iter()
            .map(FileContentType::new)
            .collect::<Result<Vec<_>, _>>()?,
    )
    .map(Some)
}

fn device_error(error: FileDialogError) -> DeviceError {
    match error {
        FileDialogError::ApplicationStopped => DeviceError::Stopped,
        FileDialogError::ParentClosed => DeviceError::Unavailable,
        FileDialogError::UnsupportedOperation(_) => DeviceError::Unsupported,
        error => DeviceError::Platform {
            code: 0,
            message: error.to_string(),
        },
    }
}
