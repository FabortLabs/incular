//! Lets the CPU read a shared texture, with a Direct3D device of our own: the
//! renderer's belongs to the UI thread, and may be on another GPU.

use super::Shared;
use crate::pixels::{FramePlanes, PixelLayout, PixelPlane, ReadPlanes};
use incular_platform::device::DeviceError;
use incular_wgpu::{RgbLayout, YuvLayout};
use std::{
    os::windows::io::AsRawHandle as _,
    sync::{Arc, Mutex, PoisonError, Weak},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HMODULE},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN,
                D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
            },
            Direct3D11::{
                D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11Device1,
                ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{
                    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
                    DXGI_FORMAT_B8G8R8X8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_P010,
                    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
                },
                CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory1,
            },
        },
    },
    core::{Error, Interface as _},
};

struct Device {
    raw: ID3D11Device1,
    /// Protected, so that it may be used from any thread.
    context: ID3D11DeviceContext,
}

/// A shared texture as a device of ours sees it.
#[derive(Clone)]
pub(super) struct Reading {
    device: Arc<Device>,
    texture: ID3D11Texture2D,
}

fn platform_error(error: &Error) -> DeviceError {
    DeviceError::Platform {
        code: error.code().0.into(),
        message: error.message(),
    }
}

impl Device {
    fn new(adapter: Option<&IDXGIAdapter>, kind: D3D_DRIVER_TYPE) -> windows::core::Result<Self> {
        let (mut device, mut context) = (None::<ID3D11Device>, None);
        // SAFETY: the pointers lead to values that outlive the call.
        unsafe {
            D3D11CreateDevice(
                adapter,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )?;
        }
        let context: ID3D11DeviceContext = context.expect("a success returns it");
        // SAFETY: a plain setter.
        let _ = unsafe {
            context
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true)
        };
        Ok(Self {
            raw: device.expect("a success returns it").cast()?,
            context,
        })
    }

    fn open(&self, shared: &Shared) -> windows::core::Result<ID3D11Texture2D> {
        // SAFETY: the handle is open, and the call checks what it names.
        unsafe {
            self.raw
                .OpenSharedResource1(HANDLE(shared.handle.as_raw_handle()))
        }
    }

    fn is_lost(&self) -> bool {
        // SAFETY: a plain query.
        unsafe { self.raw.GetDeviceRemovedReason() }.is_err()
    }
}

/// Every device that may have made the texture, the likeliest first.
fn devices() -> impl Iterator<Item = Device> {
    let usual = [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP]
        .into_iter()
        .filter_map(|kind| Device::new(None, kind).ok());
    // SAFETY: makes an object without requirements.
    let factory = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.ok();
    let others = (0..)
        // SAFETY: a plain query, which fails after the last one.
        .map_while(move |index| unsafe { factory.as_ref()?.EnumAdapters1(index) }.ok())
        .filter_map(|adapter| {
            let adapter: IDXGIAdapter = adapter.cast().ok()?;
            Device::new(Some(&adapter), D3D_DRIVER_TYPE_UNKNOWN).ok()
        });
    usual.chain(others)
}

/// Opens the texture on the device that read the last one, or on the first
/// that can. A texture opens only on the GPU that has it.
fn open(shared: &Shared) -> Result<Reading, DeviceError> {
    /// Lives as long as a texture that was read.
    static LAST: Mutex<Weak<Device>> = Mutex::new(Weak::new());

    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(device) = last.upgrade()
        && !device.is_lost()
        && let Ok(texture) = device.open(shared)
    {
        return Ok(Reading { device, texture });
    }
    let mut refused = None;
    for device in devices() {
        match device.open(shared) {
            Ok(texture) => {
                let device = Arc::new(device);
                *last = Arc::downgrade(&device);
                return Ok(Reading { device, texture });
            }
            Err(error) => refused = Some(error),
        }
    }
    Err(refused.map_or(DeviceError::Unavailable, |error| platform_error(&error)))
}

const fn layout(format: DXGI_FORMAT) -> Option<PixelLayout> {
    Some(match format {
        DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        | DXGI_FORMAT_B8G8R8X8_UNORM => PixelLayout::Rgb(RgbLayout::Bgra),
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => {
            PixelLayout::Rgb(RgbLayout::Rgba)
        }
        DXGI_FORMAT_NV12 => PixelLayout::Yuv(YuvLayout::Nv12),
        DXGI_FORMAT_P010 => PixelLayout::Yuv(YuvLayout::P010),
        _ => return None,
    })
}

/// Copies the texture to memory and waits for that.
pub(super) fn read(shared: &Shared) -> Result<ReadPlanes, DeviceError> {
    let reading = {
        let mut known = shared
            .reading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match &*known {
            Some(reading) if !reading.device.is_lost() => reading.clone(),
            _ => known.insert(open(shared)?).clone(),
        }
    };
    let Reading { device, texture } = reading;
    let mut shape = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: fills the value in.
    unsafe { texture.GetDesc(&raw mut shape) };
    let layout = layout(shape.Format).ok_or(DeviceError::Unsupported)?;
    shape.Usage = D3D11_USAGE_STAGING;
    shape.BindFlags = 0;
    shape.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0.cast_unsigned();
    shape.MiscFlags = 0;
    let copy = || {
        let (mut copy, mut mapped) = (None, D3D11_MAPPED_SUBRESOURCE::default());
        // SAFETY: both textures belong to the device and have the same shape,
        // and the pointers lead to values that outlive the calls. `Mapped`
        // ends the mapping.
        unsafe {
            device
                .raw
                .CreateTexture2D(&raw const shape, None, Some(&raw mut copy))?;
            let copy: ID3D11Texture2D = copy.expect("a success returns it");
            device.context.CopyResource(&copy, &texture);
            device
                .context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            Ok(Mapped {
                device: device.clone(),
                texture: copy,
                start: mapped.pData.cast_const().cast(),
                stride: mapped.RowPitch,
                rows: shape.Height as usize,
                has_colors: matches!(layout, PixelLayout::Yuv(_)),
            })
        }
    };
    let planes = copy().map_err(|error: Error| platform_error(&error))?;
    Ok(ReadPlanes {
        layout,
        planes: Box::new(planes),
        color: None,
        size: None,
    })
}

/// A copy of a texture that the CPU reads.
struct Mapped {
    device: Arc<Device>,
    texture: ID3D11Texture2D,
    start: *const u8,
    stride: u32,
    rows: usize,
    /// A second plane of half the rows follows the first.
    has_colors: bool,
}

// SAFETY: the interfaces are free-threaded, the context is protected, and the
// memory stays mapped as long as this lives and is only read.
unsafe impl Send for Mapped {}
// SAFETY: as above.
unsafe impl Sync for Mapped {}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: `read` mapped it.
        unsafe { self.device.context.Unmap(&self.texture, 0) };
    }
}

impl FramePlanes for Mapped {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let stride = self.stride as usize;
        let (start, rows) = match index {
            0 => (0, self.rows),
            1 if self.has_colors => (self.rows, self.rows / 2),
            _ => (0, 0),
        };
        PixelPlane {
            // SAFETY: the mapping has this many rows, and lives as long as
            // `self`.
            data: unsafe {
                std::slice::from_raw_parts(self.start.add(start * stride), rows * stride)
            },
            stride: self.stride,
        }
    }
}
