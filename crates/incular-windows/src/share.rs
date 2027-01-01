//! Windows' share window, which a desktop app opens for one of its windows.

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, post_to_ui_thread, spawn_blocking},
    share::{Capabilities, Content, Outcome, install_host},
};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};
use windows::{
    ApplicationModel::DataTransfer::{
        DataPackage, DataRequestedEventArgs, DataTransferManager, ShareCompletedEventArgs,
    },
    Foundation::{TypedEventHandler, Uri},
    Storage::{IStorageItem, StorageFile},
    Win32::{Foundation::HWND, UI::Shell::IDataTransferManagerInterop},
    core::{AgileReference, HSTRING, IInspectable, Interface as _, Ref, factory},
};
use windows_collections::IIterable;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;

thread_local! {
    /// Asks the app for the content, on the UI thread. The next one replaces it.
    static OPEN: RefCell<Option<(DataTransferManager, i64)>> = const { RefCell::new(None) };
}

/// A file that another thread looked up.
type Item = AgileReference<IStorageItem>;

type Reply = Arc<Mutex<Option<DeviceReply<Outcome>>>>;

fn answer(reply: &Reply, outcome: Result<Outcome, DeviceError>) {
    let reply = reply.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(reply) = reply {
        reply.send(outcome);
    }
}

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |content, reply| {
        drop(spawn_blocking(move || {
            let files = content
                .paths_in(&std::env::temp_dir().join("incular-share"))
                .and_then(|paths| look_up(&paths).map_err(platform_error));
            match files {
                Ok(files) => post_to_ui_thread(move || {
                    let reply = Arc::new(Mutex::new(Some(reply)));
                    if let Err(error) = open(content, files, &reply) {
                        answer(&reply, Err(error));
                    }
                }),
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        }));
    });
}

/// Waits for Windows to look up each file.
fn look_up(paths: &[PathBuf]) -> windows::core::Result<Vec<Item>> {
    paths
        .iter()
        .map(|path| {
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_path()))?;
            Item::new(&file.join()?.cast()?)
        })
        .collect()
}

/// On the UI thread.
fn open(content: Content, files: Vec<Item>, reply: &Reply) -> Result<(), DeviceError> {
    // SAFETY: no arguments.
    let window = HWND(unsafe { GetActiveWindow() } as *mut _);
    if window.is_invalid() {
        return Err(DeviceError::Unavailable);
    }
    let result = (|| {
        let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
        // SAFETY: a window of this thread, which cannot close meanwhile.
        let manager: DataTransferManager = unsafe { interop.GetForWindow(window)? };
        if let Some((manager, token)) = OPEN.take() {
            // Fails only when there is no such handler.
            let _ = manager.RemoveDataRequested(token);
        }
        let reply = reply.clone();
        let token = manager.DataRequested(&TypedEventHandler::new(
            move |_, arguments: Ref<'_, DataRequestedEventArgs>| {
                let filled = arguments
                    .ok()
                    .and_then(|arguments| arguments.Request()?.Data())
                    .and_then(|data| fill(&data, &content, &files, &reply));
                if let Err(error) = &filled {
                    answer(&reply, Err(platform_error(error.clone())));
                }
                filled
            },
        ))?;
        OPEN.set(Some((manager, token)));
        // SAFETY: as above.
        unsafe { interop.ShowShareUIForWindow(window) }
    })();
    result.map_err(platform_error)
}

fn fill(
    data: &DataPackage,
    content: &Content,
    files: &[Item],
    reply: &Reply,
) -> windows::core::Result<()> {
    data.Properties()?
        .SetTitle(&HSTRING::from(title(content)))?;
    if let Some(text) = &content.text {
        data.SetText(&HSTRING::from(text))?;
    }
    if let Some(link) = &content.link {
        data.SetWebLink(&Uri::CreateUri(&HSTRING::from(link.as_str()))?)?;
    }
    if !files.is_empty() {
        let files = files.iter().map(|file| file.resolve().map(Some));
        let files = files.collect::<windows::core::Result<Vec<_>>>()?;
        data.SetStorageItemsReadOnly(&IIterable::from(files))?;
    }
    let completed = reply.clone();
    data.ShareCompleted(&TypedEventHandler::new(
        move |_, _: Ref<'_, ShareCompletedEventArgs>| {
            answer(&completed, Ok(Outcome::Shared));
            Ok(())
        },
    ))?;
    let cancelled = reply.clone();
    data.ShareCanceled(&TypedEventHandler::new(
        move |_, _: Ref<'_, IInspectable>| {
            answer(&cancelled, Ok(Outcome::Cancelled));
            Ok(())
        },
    ))?;
    Ok(())
}

/// Windows shows nothing without one.
fn title(content: &Content) -> &str {
    let file = || content.files.first().map(|file| file.name());
    let link = || content.link.as_ref().map(|link| link.as_str());
    content
        .title
        .as_deref()
        .or_else(file)
        .or_else(link)
        .or(content.text.as_deref())
        .unwrap_or_default()
}

fn platform_error(error: windows::core::Error) -> DeviceError {
    DeviceError::Platform {
        code: i64::from(error.code().0),
        message: error.message(),
    }
}
