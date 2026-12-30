//! Textures shared between Direct3D devices by an NT handle.

use std::os::windows::io::{AsRawHandle, BorrowedHandle};

use windows::Win32::Foundation::HANDLE;
#[cfg(all(feature = "dx12", not(incular_d3d11)))]
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};

use super::{GpuDevice, GpuTexture, GpuTextureError};

#[cfg(any(feature = "dx12", incular_d3d11))]
fn rejected(error: windows::core::Error) -> GpuTextureError {
    GpuTextureError::Rejected(error.to_string())
}

impl GpuDevice {
    /// The adapter's `LUID`, to make another Direct3D device on the same GPU:
    /// textures are shared within one only. `None` for other backends.
    #[must_use]
    pub fn adapter_luid(&self) -> Option<windows::Win32::Foundation::LUID> {
        #[cfg(incular_d3d11)]
        {
            use windows::{Win32::Graphics::Dxgi::IDXGIDevice, core::Interface as _};
            let device: IDXGIDevice = self.d3d11_device().cast().ok()?;
            // SAFETY: queries of a live device.
            unsafe { Some(device.GetAdapter().ok()?.GetDesc().ok()?.AdapterLuid) }
        }
        #[cfg(not(any(feature = "dx12", incular_d3d11)))]
        return None;
        #[cfg(all(feature = "dx12", not(incular_d3d11)))]
        // SAFETY: the guard only lends the device.
        unsafe {
            let device = self.device().as_hal::<wgpu::hal::api::Dx12>()?;
            Some(device.raw_device().GetAdapterLuid())
        }
    }

    /// Opens a texture another Direct3D 11 or 12 device shares through an NT
    /// handle, without copying it. Works with the Direct3D 12 and Direct3D 11
    /// renderers.
    ///
    /// Create it with `D3D11_RESOURCE_MISC_SHARED_NTHANDLE` and a handle from
    /// `IDXGIResource1::CreateSharedHandle`, or in Direct3D 12 with a shared
    /// heap and `D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS`. The handle
    /// may be closed afterwards. It can hold 8-bit RGBA or BGRA, or a YUV
    /// frame in `NV12` or `P010`, whose colors
    /// [`GpuTexture::with_yuv_color`] sets.
    ///
    /// The devices have separate queues, so the producer must wait until its
    /// GPU work on the texture is finished before it announces the frame, and
    /// should alternate between a few textures instead of writing the one on
    /// screen. A keyed mutex is not acquired.
    ///
    /// # Errors
    ///
    /// The backend is not Direct3D, the handle names no texture that can be
    /// drawn, or the texture lives on another GPU.
    pub fn open_shared_texture(
        &self,
        handle: BorrowedHandle<'_>,
    ) -> Result<GpuTexture, GpuTextureError> {
        let handle = HANDLE(handle.as_raw_handle());
        #[cfg(incular_d3d11)]
        {
            let texture = self.0.device.open_shared(handle).map_err(rejected)?;
            self.import_d3d11_texture(texture)
        }
        #[cfg(all(feature = "dx12", not(incular_d3d11)))]
        return self.open_shared_resource(handle);
        #[cfg(not(any(feature = "dx12", incular_d3d11)))]
        {
            let _ = handle;
            Err(GpuTextureError::SharedHandlesUnsupported)
        }
    }

    #[cfg(all(feature = "dx12", not(incular_d3d11)))]
    fn open_shared_resource(&self, handle: HANDLE) -> Result<GpuTexture, GpuTextureError> {
        use wgpu::hal::{api::Dx12, dx12};

        let mut resource: Option<ID3D12Resource> = None;
        // SAFETY: the device guard only lends the device. The handle is open
        // for the whole call, and the call checks what it names.
        unsafe {
            self.device()
                .as_hal::<Dx12>()
                .ok_or(GpuTextureError::SharedHandlesUnsupported)?
                .raw_device()
                .OpenSharedHandle(handle, &mut resource)
        }
        .map_err(rejected)?;
        let resource = resource.expect("OpenSharedHandle returned a resource");
        // SAFETY: the resource is live, and the description is returned by value.
        let shape = unsafe { resource.GetDesc() };
        if shape.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
            || shape.DepthOrArraySize != 1
            || shape.SampleDesc.Count != 1
        {
            return Err(GpuTextureError::UnsupportedShape);
        }
        let features = self.device().features();
        // Views name the format without the sRGB suffix, which only a
        // typeless or an already encoded resource allows.
        let format = match shape.Format {
            DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_TYPELESS => {
                wgpu::TextureFormat::Rgba8Unorm
            }
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_TYPELESS => {
                wgpu::TextureFormat::Bgra8Unorm
            }
            DXGI_FORMAT_NV12 if features.contains(wgpu::Features::TEXTURE_FORMAT_NV12) => {
                wgpu::TextureFormat::NV12
            }
            DXGI_FORMAT_P010
                if features.contains(wgpu::Features::TEXTURE_FORMAT_P010)
                    && self.has_16_bit_textures() =>
            {
                wgpu::TextureFormat::P010
            }
            other => {
                return Err(GpuTextureError::UnsupportedFormat(format!(
                    "DXGI {}",
                    other.0
                )));
            }
        };
        // Without it the other device could only use the texture in the
        // common state, which wgpu does not return it to.
        if !shape
            .Flags
            .contains(D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS)
        {
            return Err(GpuTextureError::Rejected(
                "the shared texture does not allow simultaneous access".into(),
            ));
        }
        let size = wgpu::Extent3d {
            width: u32::try_from(shape.Width).map_err(|_| GpuTextureError::UnsupportedShape)?,
            height: shape.Height,
            depth_or_array_layers: 1,
        };
        let mips = u32::from(shape.MipLevels);
        // SAFETY: the resource was opened on this device, every property is
        // the one it reports, and a shared resource holds its contents in the
        // common state, which `PRESENT` names.
        let texture = unsafe {
            let texture = dx12::Device::texture_from_raw(
                resource,
                format,
                wgpu::TextureDimension::D2,
                size,
                mips,
                1,
            );
            self.device().create_texture_from_hal::<Dx12>(
                texture,
                &wgpu::TextureDescriptor {
                    mip_level_count: mips,
                    ..super::imported_descriptor(size, format)
                },
                wgpu::TextureUses::PRESENT,
            )
        };
        self.import_texture(texture)
    }
}
