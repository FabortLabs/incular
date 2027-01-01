//! The review prompt of the Microsoft Store, for apps that came from it.

use crate::badge::app_windows;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, post_to_ui_thread, spawn_blocking},
    store_review::{Capabilities, install_host, install_unsupported},
};
use windows::{
    Services::Store::{StoreContext, StoreRateAndReviewStatus},
    Win32::{
        Foundation::APPMODEL_ERROR_NO_PACKAGE, Storage::Packaging::Appx::GetCurrentPackageFullName,
        UI::Shell::IInitializeWithWindow,
    },
    core::Interface as _,
};

pub(super) fn install() {
    if !has_package() {
        return install_unsupported();
    }
    install_host(Capabilities::new(CapabilitySupport::Supported), |reply| {
        post_to_ui_thread(move || ask(reply));
    });
}

/// Whether the app runs from an installed package.
pub(super) fn has_package() -> bool {
    // SAFETY: with no room for the name, this only says whether there is one.
    unsafe { GetCurrentPackageFullName(&mut 0, None) != APPMODEL_ERROR_NO_PACKAGE }
}

/// On the UI thread, whose window the prompt belongs to.
fn ask(reply: DeviceReply<()>) {
    let Some(window) = app_windows().into_iter().next() else {
        return reply.send(Err(DeviceError::Unavailable));
    };
    let asked = StoreContext::GetDefault().and_then(|store| {
        // SAFETY: a window of this thread.
        unsafe { store.cast::<IInitializeWithWindow>()?.Initialize(window)? };
        store.RequestRateAndReviewAppAsync()
    });
    drop(spawn_blocking(move || {
        let answer = asked.and_then(|asked| asked.join()?.Status());
        reply.send(match answer {
            Ok(StoreRateAndReviewStatus::NetworkError | StoreRateAndReviewStatus::Error) => {
                Err(DeviceError::Unavailable)
            }
            // What the user did is not the app's to know on other systems.
            Ok(_) => Ok(()),
            Err(error) => Err(DeviceError::Platform {
                code: i64::from(error.code().0),
                message: error.message(),
            }),
        });
        Ok(())
    }));
}
