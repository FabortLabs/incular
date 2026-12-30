//! The frames that a system hands out in a form of its own: one file each.
//!
//! A `NativePicture` opens as a texture and shows its pixels to the CPU.
//! `Imports` keeps what is worth reusing from frame to frame.

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "ios", target_os = "macos"))]
mod apple;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
)))]
mod none;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "android")]
pub use android::{FrameQueue, FrameReader};
#[cfg(target_os = "android")]
pub(crate) use android::{Imports, NativePicture};
#[cfg(any(target_os = "ios", target_os = "macos"))]
pub(crate) use apple::{Imports, NativePicture};
#[cfg(target_os = "linux")]
pub(crate) use linux::{Imports, NativePicture};
#[cfg(not(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
)))]
pub(crate) use none::{Imports, NativePicture};
#[cfg(target_arch = "wasm32")]
pub(crate) use web::{Imports, NativePicture};
#[cfg(target_os = "windows")]
pub use windows::SharedTexture;
#[cfg(target_os = "windows")]
pub(crate) use windows::{Imports, NativePicture};

/// Textures over buffers that a producer uses in turn. Opening a buffer costs
/// more than showing it, so each is opened once.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) struct ReusedImports<B>(Vec<(std::sync::Weak<B>, incular_wgpu::GpuTexture)>);

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl<B> Default for ReusedImports<B> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl<B> ReusedImports<B> {
    /// The texture over `buffer`, from an earlier frame or from `open`.
    fn get(
        &mut self,
        gpu: &incular_wgpu::GpuDevice,
        buffer: &std::sync::Arc<B>,
        open: impl FnOnce() -> Result<incular_wgpu::GpuTexture, incular_wgpu::GpuTextureError>,
    ) -> Result<incular_wgpu::GpuTexture, incular_wgpu::GpuTextureError> {
        // A producer that does not reuse its buffers leaves nothing here.
        self.0
            .retain(|(known, texture)| known.strong_count() > 0 && texture.gpu() == gpu);
        let known = self
            .0
            .iter()
            .find(|(known, _)| std::ptr::eq(known.as_ptr(), std::sync::Arc::as_ptr(buffer)));
        if let Some((_, texture)) = known {
            return Ok(texture.clone());
        }
        let texture = open()?;
        self.0
            .push((std::sync::Arc::downgrade(buffer), texture.clone()));
        Ok(texture)
    }
}
