//! The Direct3D device of a capture, and the textures it lends the renderer.

use incular_platform::PhysicalSize;
use incular_video::{SharedTexture, VideoFrame};
use std::{
    mem::size_of,
    os::windows::io::{FromRawHandle as _, OwnedHandle},
    sync::Arc,
    thread,
    time::Duration,
};
use windows::{
    Graphics::DirectX::Direct3D11::IDirect3DDevice,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_QUERY_DESC, D3D11_QUERY_EVENT,
                D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device,
                ID3D11DeviceContext, ID3D11Multithread, ID3D11Query, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIDevice, IDXGIResource1,
            },
        },
        System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
    },
    core::{BOOL, Interface as _, PCWSTR, Result},
};

/// A frame on screen, two that the GPU still reads, two that the app keeps, and
/// one to write.
const TEXTURES: usize = 6;

pub(super) struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// Tells when the GPU has finished.
    done: ID3D11Query,
    textures: Vec<Lent>,
}

struct Lent {
    raw: ID3D11Texture2D,
    shared: SharedTexture,
    size: PhysicalSize,
    /// The frame that shows it has a clone.
    in_use: Arc<()>,
}

impl Gpu {
    /// Takes the GPU that the renderer takes by default. On another one the
    /// frames would go through the CPU.
    pub(super) fn new() -> Result<Self> {
        let create = |kind| -> Result<(ID3D11Device, ID3D11DeviceContext)> {
            let (mut device, mut context) = (None, None);
            // SAFETY: the pointers lead to values that outlive the call.
            unsafe {
                D3D11CreateDevice(
                    None,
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
            Ok((
                device.expect("a success returns it"),
                context.expect("a success returns it"),
            ))
        };
        let (device, context) =
            create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))?;
        let question = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut done = None;
        // SAFETY: calls on the new device, with a pointer to a value that
        // outlives them.
        unsafe {
            // The capture uses the device on threads of its own.
            let _ = context
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            device.CreateQuery(&raw const question, Some(&raw mut done))?;
        }
        Ok(Self {
            device,
            context,
            done: done.expect("a success returns it"),
            textures: Vec::new(),
        })
    }

    /// Fails when the GPU was reset or taken out.
    pub(super) fn check(&self) -> Result<()> {
        // SAFETY: a plain query.
        unsafe { self.device.GetDeviceRemovedReason() }
    }

    /// The device for Windows.Graphics.Capture.
    pub(super) fn winrt(&self) -> Result<IDirect3DDevice> {
        // SAFETY: a live device.
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&self.device.cast::<IDXGIDevice>()?)? }.cast()
    }

    /// Copies `picture` into a texture that no frame shows, and waits until
    /// the GPU has done so. `None` when the app holds on to too many frames.
    pub(super) fn copy(
        &mut self,
        picture: &ID3D11Texture2D,
        is_stopped: impl Fn() -> bool,
    ) -> Result<Option<VideoFrame>> {
        let mut shape = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: fills the value in.
        unsafe { picture.GetDesc(&raw mut shape) };
        let size = PhysicalSize::new(shape.Width, shape.Height);
        // Frames of the old size keep what they show.
        self.textures.retain(|texture| texture.size == size);
        let is_free = |texture: &Lent| Arc::strong_count(&texture.in_use) == 1;
        let index = match self.textures.iter().position(is_free) {
            Some(index) => index,
            None if self.textures.len() < TEXTURES => {
                self.textures.push(self.texture(size)?);
                self.textures.len() - 1
            }
            None => return Ok(None),
        };
        let texture = &self.textures[index];
        // SAFETY: both textures belong to the device and have the same shape.
        unsafe {
            self.context.CopyResource(&texture.raw, picture);
            self.context.End(&self.done);
            self.context.Flush();
        }
        self.wait(is_stopped)?;
        Ok(Some(VideoFrame::from_shared_texture(
            &texture.shared,
            texture.in_use.clone(),
        )))
    }

    fn wait(&self, is_stopped: impl Fn() -> bool) -> Result<()> {
        let mut is_done = BOOL(0);
        while !is_stopped() {
            // SAFETY: the pointer leads to a value of the size it says.
            unsafe {
                self.context.GetData(
                    &self.done,
                    Some((&raw mut is_done).cast()),
                    size_of::<BOOL>() as u32,
                    0,
                )?;
            }
            if is_done.as_bool() {
                break;
            }
            // A copy takes less than a millisecond.
            thread::sleep(Duration::from_micros(200));
        }
        Ok(())
    }

    fn texture(&self, size: PhysicalSize) -> Result<Lent> {
        let shape = D3D11_TEXTURE2D_DESC {
            Width: size.width,
            Height: size.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0).cast_unsigned(),
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0 | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0)
                .cast_unsigned(),
        };
        let mut raw = None;
        // SAFETY: the pointers lead to values that outlive the calls, and the
        // new handle has no other owner.
        let (raw, handle) = unsafe {
            self.device
                .CreateTexture2D(&raw const shape, None, Some(&raw mut raw))?;
            let raw: ID3D11Texture2D = raw.expect("a success returns it");
            let handle = raw.cast::<IDXGIResource1>()?.CreateSharedHandle(
                None,
                (DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE).0,
                PCWSTR::null(),
            )?;
            (raw, OwnedHandle::from_raw_handle(handle.0))
        };
        Ok(Lent {
            raw,
            shared: SharedTexture::new(handle, size),
            size,
            in_use: Arc::default(),
        })
    }
}
