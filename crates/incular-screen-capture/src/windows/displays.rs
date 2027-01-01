//! The displays that are connected.

use super::platform_error;
use crate::DisplayInfo;
use incular_platform::{PhysicalSize, device::DeviceError};
use std::mem::size_of;
use windows::{
    Graphics::Capture::GraphicsCaptureItem,
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
            DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
            DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
            QueryDisplayConfig,
        },
        Foundation::{ERROR_SUCCESS, LPARAM, RECT},
        Graphics::Gdi::{
            DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW,
            GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
        },
        System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop,
        UI::WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
    core::{BOOL, PCWSTR},
};

struct Display {
    monitor: HMONITOR,
    is_main: bool,
    info: DisplayInfo,
}

pub(super) fn displays() -> Vec<DisplayInfo> {
    all().into_iter().map(|display| display.info).collect()
}

pub(super) fn item(id: &str) -> Result<GraphicsCaptureItem, DeviceError> {
    let display = all()
        .into_iter()
        .find(|display| display.info.id() == id)
        .ok_or(DeviceError::Unavailable)?;
    let open = || {
        let items = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: the call checks that the display is still there.
        unsafe { items.CreateForMonitor(display.monitor) }
    };
    open().map_err(|error| platform_error(&error))
}

/// The main one first.
fn all() -> Vec<Display> {
    unsafe extern "system" fn visit(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        found: LPARAM,
    ) -> BOOL {
        // SAFETY: `found` leads to the list below, which outlives the
        // enumeration.
        unsafe { (*(found.0 as *mut Vec<HMONITOR>)).push(monitor) };
        true.into()
    }
    let mut monitors = Vec::<HMONITOR>::new();
    // SAFETY: the list outlives the call, which uses it only here.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(visit),
            LPARAM((&raw mut monitors) as isize),
        )
    };
    let names = names();
    let mut displays: Vec<_> = monitors
        .into_iter()
        .filter_map(|monitor| describe(monitor, &names))
        .collect();
    displays.sort_by_key(|display| !display.is_main);
    displays
}

fn describe(monitor: HMONITOR, names: &[Name]) -> Option<Display> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: the size tells that there is room for the name.
    if !unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) }.as_bool() {
        return None;
    }
    let device = text(&info.szDevice);
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // The monitor's area would depend on whether this thread knows of scaling.
    // SAFETY: the name ends with a zero, and both outlive the call.
    let is_known = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &raw mut mode,
        )
    };
    let size = if is_known.as_bool() {
        PhysicalSize::new(mode.dmPelsWidth, mode.dmPelsHeight)
    } else {
        let area = info.monitorInfo.rcMonitor;
        let side = |from: i32, to: i32| u32::try_from(to - from).unwrap_or(0);
        PhysicalSize::new(side(area.left, area.right), side(area.top, area.bottom))
    };
    // `\\.\DISPLAY1`, which is all that remote desktops have.
    let known = names.iter().find(|name| name.device == device);
    let number = device.trim_start_matches(|letter: char| !letter.is_ascii_digit());
    let name = known
        .map(|name| name.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("Display {number}"));
    let id = known
        .map(|name| name.path.clone())
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| device.clone());
    Some(Display {
        monitor,
        is_main: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        info: DisplayInfo::new(id, name, size),
    })
}

/// What the settings call the display of a `device`.
struct Name {
    device: String,
    name: String,
    /// Stays the same as long as the display is plugged in at this place.
    path: String,
}

fn names() -> Vec<Name> {
    paths()
        .iter()
        .filter_map(|path| {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            // SAFETY: each header tells the type and size of what it begins.
            let is_named = unsafe {
                DisplayConfigGetDeviceInfo((&raw mut source).cast()) == 0
                    && DisplayConfigGetDeviceInfo((&raw mut target).cast()) == 0
            };
            is_named.then(|| Name {
                device: text(&source.viewGdiDeviceName),
                name: text(&target.monitorFriendlyDeviceName),
                path: text(&target.monitorDevicePath),
            })
        })
        .collect()
}

fn paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    let (mut paths, mut modes) = (Vec::new(), Vec::new());
    let (mut path_count, mut mode_count) = (0, 0);
    // SAFETY: the lists have as many places as the counts tell.
    let queried = unsafe {
        if GetDisplayConfigBufferSizes(
            QDC_ONLY_ACTIVE_PATHS,
            &raw mut path_count,
            &raw mut mode_count,
        ) != ERROR_SUCCESS
        {
            return paths;
        }
        paths.resize(path_count as usize, DISPLAYCONFIG_PATH_INFO::default());
        modes.resize(mode_count as usize, DISPLAYCONFIG_MODE_INFO::default());
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &raw mut path_count,
            paths.as_mut_ptr(),
            &raw mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
    };
    paths.truncate(if queried == ERROR_SUCCESS {
        path_count as usize
    } else {
        0
    });
    paths
}

/// Text that ends with a zero, or with its memory.
fn text(letters: &[u16]) -> String {
    let end = letters.iter().position(|letter| *letter == 0);
    String::from_utf16_lossy(&letters[..end.unwrap_or(letters.len())])
}
