//! The number on the app's taskbar buttons. Only an installed package can set
//! one for its icon, so it is a picture that Windows lays over each button.

use crate::{
    application_shell::{ComUninitializeGuard, OwnedTaskbarIcon},
    badge_picture::{SIZE, badge_picture},
};
use incular_platform::{
    ApplicationShellError, CapabilitySupport, WindowIcon,
    badge::{Capabilities, install_host},
    device::{DeviceError, post_to_ui_thread},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            },
            Threading::GetCurrentThreadId,
        },
        UI::{
            Shell::{ITaskbarList3, TaskbarList},
            WindowsAndMessaging::{EnumThreadWindows, GW_OWNER, GetWindow, HICON, IsWindowVisible},
        },
    },
    core::{BOOL, HSTRING},
};

pub(super) fn install() {
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        |number, reply| {
            post_to_ui_thread(move || reply.send(show(number)));
        },
    );
}

/// On the UI thread.
fn show(number: u32) -> Result<(), DeviceError> {
    let windows = app_windows();
    if windows.is_empty() {
        return Err(DeviceError::Unavailable);
    }
    let failed = |error: ApplicationShellError| DeviceError::Platform {
        code: 0,
        message: error.to_string(),
    };
    let icon = (number > 0)
        .then(|| {
            let icon = WindowIcon::from_rgba(badge_picture(number), SIZE, SIZE)
                .expect("the picture has this size");
            OwnedTaskbarIcon::new(&icon)
        })
        .transpose()
        .map_err(failed)?;
    let icon = icon
        .as_ref()
        .map_or_else(HICON::default, |icon| icon.handle);
    // For screen readers, as the picture says nothing to them.
    let text = HSTRING::from(if number > 0 {
        number.to_string()
    } else {
        String::new()
    });
    // SAFETY: COM is ready for this thread while `_com` lives, or another
    // apartment already had it so. The windows belong to this thread, and the
    // taskbar copies the icon and the text.
    let shown = unsafe {
        let _com = CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .is_ok()
            .then_some(ComUninitializeGuard);
        CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER).and_then(
            |taskbar| {
                taskbar.HrInit()?;
                windows
                    .into_iter()
                    .try_for_each(|window| taskbar.SetOverlayIcon(window, icon, &text))
            },
        )
    };
    shown.map_err(|error| DeviceError::Platform {
        code: i64::from(error.code().0),
        message: error.message(),
    })
}

/// The windows of this thread that have a taskbar button.
pub(super) fn app_windows() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, windows: LPARAM) -> BOOL {
        // SAFETY: the address is that of `windows` below, which nothing else
        // uses meanwhile, and the window is one that Windows lists.
        unsafe {
            let windows = &mut *(windows.0 as *mut Vec<HWND>);
            let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
            if IsWindowVisible(window).as_bool() && !owned {
                windows.push(window);
            }
        }
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: the callback runs before this returns.
    unsafe {
        // Says whether the callback went through all.
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(add),
            LPARAM(&raw mut windows as isize),
        );
    }
    windows
}
