//! Textures other code made, for [`crate::GpuDevice`].

use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::{Direct3D11::*, Dxgi::Common::*},
    },
    core::Interface,
};

use super::{Device, Texture, TextureFormat, TextureUsages, TextureView};
use crate::GpuTextureError;

fn rejected(error: windows::core::Error) -> GpuTextureError {
    GpuTextureError::Rejected(error.to_string())
}

impl Device {
    pub(crate) fn raw(&self) -> &ID3D11Device {
        &self.0.raw
    }

    pub(crate) fn is_removed(&self) -> bool {
        // SAFETY: the query has no arguments and works on a removed device.
        unsafe { self.0.raw.GetDeviceRemovedReason() }.is_err()
    }

    pub(crate) fn open_shared(&self, handle: HANDLE) -> windows::core::Result<ID3D11Texture2D> {
        let device: ID3D11Device1 = self.0.raw.cast()?;
        // SAFETY: the caller keeps the handle open, and the call checks what
        // it names.
        unsafe { device.OpenSharedResource1(handle) }
    }

    /// Checks `raw` and makes a view that reads its encoded colors.
    pub(crate) fn import(
        &self,
        raw: ID3D11Texture2D,
    ) -> Result<(Texture, TextureView), GpuTextureError> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the texture is live, and GetDesc fills the whole description.
        unsafe { raw.GetDesc(&mut desc) };
        // SAFETY: a live texture has a device.
        let owner = unsafe { raw.GetDevice() }.map_err(rejected)?;
        if owner != self.0.raw {
            return Err(GpuTextureError::OtherDevice);
        }
        if desc.ArraySize != 1 || desc.SampleDesc.Count != 1 {
            return Err(GpuTextureError::UnsupportedShape);
        }
        if desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 == 0 {
            return Err(GpuTextureError::MissingUsage(
                TextureUsages::TEXTURE_BINDING,
            ));
        }
        let format = match desc.Format {
            DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_TYPELESS => TextureFormat::Rgba8Unorm,
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_TYPELESS => TextureFormat::Bgra8Unorm,
            other => {
                return Err(GpuTextureError::UnsupportedFormat(format!(
                    "DXGI {}",
                    other.0
                )));
            }
        };
        let view = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: super::resources::format(format),
            ViewDimension: windows::Win32::Graphics::Direct3D::D3D11_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let mut srv = None;
        // SAFETY: the texture belongs to this device, and the description
        // names its first level in a format of its family.
        unsafe {
            self.0
                .raw
                .CreateShaderResourceView(&raw, Some(&view), Some(&mut srv))
        }
        .map_err(rejected)?;
        let texture = Texture::imported(raw, desc.Width, desc.Height, format);
        let view = TextureView::sampled(texture.clone(), srv);
        Ok((texture, view))
    }

    /// A new texture with the contents `source` has now.
    pub(crate) fn copy(&self, source: &Texture) -> Result<(Texture, TextureView), GpuTextureError> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: source.width,
            Height: source.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: super::resources::format(source.format),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut raw = None;
        // SAFETY: initialized description and owned output, without initial data.
        unsafe { self.0.raw.CreateTexture2D(&desc, None, Some(&mut raw)) }.map_err(rejected)?;
        let raw = raw.expect("created texture");
        // SAFETY: both textures belong to this device; their first levels have
        // the same size and formats of one family.
        unsafe {
            self.0
                .immediate
                .CopySubresourceRegion(&raw, 0, 0, 0, 0, &source.raw, 0, None);
        }
        self.import(raw)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/d3d11_external_texture.rs"]
mod tests;
