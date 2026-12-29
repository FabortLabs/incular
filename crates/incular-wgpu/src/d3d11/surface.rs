use super::{Adapter, Device, Instance, Texture};
use ::wgpu::{
    CompositeAlphaMode, DisplayAndWindowHandle, PresentMode, SurfaceCapabilities,
    SurfaceConfiguration, TextureFormat, TextureUsages, rwh::RawWindowHandle,
};
use std::sync::{Arc, Mutex};
use windows::{
    Win32::{
        Foundation::{E_HANDLE, HWND},
        Graphics::{
            DirectComposition::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};

pub type Surface<'window> = WindowSurface;
pub struct WindowSurface {
    owner: Arc<dyn DisplayAndWindowHandle>,
    state: Mutex<Option<SwapChain>>,
    configuration_error: Mutex<Option<String>>,
}
struct SwapChain {
    chain: IDXGISwapChain1,
    /// Buffer zero with its view. Direct3D 11 rotates the images of a flip
    /// swapchain behind this one object, so it serves every frame until the
    /// next resize, which it must not outlive.
    buffer: Option<Texture>,
    _composition: Composition,
    width: u32,
    height: u32,
    /// No frame has been presented since the buffers changed size.
    resized: bool,
}
/// The DirectComposition tree that shows a swapchain in its window, kept
/// alive for as long as the swapchain is.
struct Composition {
    _device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}
// SAFETY: the DirectComposition API is thread-safe: any method may be called
// from any thread (Microsoft, "DirectComposition architecture and
// components"). These objects are only built, committed once and released,
// always under the surface's state lock, so a renderer may present on a
// compositor thread.
unsafe impl Send for Composition {}
impl Instance {
    pub fn create_surface(
        &self,
        owner: Arc<dyn DisplayAndWindowHandle>,
    ) -> Result<WindowSurface, ::wgpu::CreateSurfaceError> {
        Ok(WindowSurface {
            owner,
            state: Mutex::default(),
            configuration_error: Mutex::default(),
        })
    }
}
impl WindowSurface {
    pub fn get_capabilities(&self, _: &Adapter) -> SurfaceCapabilities {
        SurfaceCapabilities {
            format_capabilities: vec![],
            formats: vec![TextureFormat::Bgra8Unorm],
            present_modes: vec![PresentMode::Fifo],
            alpha_modes: vec![
                CompositeAlphaMode::Opaque,
                CompositeAlphaMode::PreMultiplied,
            ],
            usages: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        }
    }
    pub fn get_default_config(
        &self,
        _: &Adapter,
        width: u32,
        height: u32,
    ) -> Option<SurfaceConfiguration> {
        Some(SurfaceConfiguration {
            color_space: Default::default(),
            usage: TextureUsages::RENDER_ATTACHMENT,
            format: TextureFormat::Bgra8Unorm,
            width,
            height,
            present_mode: PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: CompositeAlphaMode::Opaque,
            view_formats: vec![],
        })
    }
    pub fn configure(&self, device: &Device, config: &SurfaceConfiguration) {
        // Without this, DXGI lets three frames queue ahead of the display,
        // up to two frames of input lag the other backends do not have.
        if let Ok(dxgi) = device.0.raw.cast::<IDXGIDevice1>() {
            let latency = config.desired_maximum_frame_latency.clamp(1, 16);
            // SAFETY: a setting on the live device; it fails only for an
            // out-of-range value, which the clamp rules out.
            let _ = unsafe { dxgi.SetMaximumFrameLatency(latency) };
        }
        let mut state = self.state.lock().expect("swapchain lock");
        // SAFETY: the surface owns the window, and the device and composition tree outlive all acquired buffers.
        let configure = || -> windows::core::Result<SwapChain> {
            unsafe {
                let handle = self
                    .owner
                    .window_handle()
                    .map_err(|error| windows::core::Error::new(E_HANDLE, error.to_string()))?;
                let RawWindowHandle::Win32(win) = handle.as_raw() else {
                    return Err(windows::core::Error::new(
                        E_HANDLE,
                        "expected a Win32 window handle",
                    ));
                };
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: config.width,
                    Height: config.height,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: if config.alpha_mode == CompositeAlphaMode::PreMultiplied {
                        DXGI_ALPHA_MODE_PREMULTIPLIED
                    } else {
                        DXGI_ALPHA_MODE_IGNORE
                    },
                    ..Default::default()
                };
                let chain =
                    device
                        .0
                        .factory
                        .CreateSwapChainForComposition(&device.0.raw, &desc, None)?;
                let dxgi = device.0.raw.cast::<IDXGIDevice>()?;
                let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
                let target =
                    composition.CreateTargetForHwnd(HWND(win.hwnd.get() as *mut _), true)?;
                let visual = composition.CreateVisual()?;
                visual.SetContent(&chain)?;
                target.SetRoot(&visual)?;
                composition.Commit()?;
                Ok(SwapChain {
                    chain,
                    buffer: None,
                    _composition: Composition {
                        _device: composition,
                        _target: target,
                        _visual: visual,
                    },
                    width: config.width,
                    height: config.height,
                    resized: false,
                })
            }
        };
        if let Some(existing) = state.as_mut() {
            existing.buffer = None;
            // SAFETY: the presentation code releases acquired buffers before reconfiguration.
            if unsafe {
                existing.chain.ResizeBuffers(
                    2,
                    config.width,
                    config.height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
            }
            .is_ok()
            {
                existing.width = config.width;
                existing.height = config.height;
                existing.resized = true;
                return;
            }
        }
        *state = None;
        match configure() {
            Ok(chain) => *state = Some(chain),
            Err(error) => {
                *self.configuration_error.lock().expect("surface error lock") =
                    Some(error.to_string())
            }
        }
    }
    pub(crate) fn check_configuration(&self) -> Result<(), crate::RendererError> {
        match self
            .configuration_error
            .lock()
            .expect("surface error lock")
            .take()
        {
            Some(reason) => Err(crate::RendererError::DriverInitialization(reason)),
            None => Ok(()),
        }
    }
    pub fn get_current_texture(&self) -> CurrentSurfaceTexture {
        let mut state = self.state.lock().expect("swapchain lock");
        let Some(state) = state.as_mut() else {
            return CurrentSurfaceTexture::Lost;
        };
        let texture = match &state.buffer {
            Some(texture) => texture.clone(),
            // SAFETY: buffer zero is the current render target of the flip swapchain.
            None => match unsafe { state.chain.GetBuffer(0) } {
                Ok(raw) => state
                    .buffer
                    .insert(Texture::surface(raw, state.width, state.height))
                    .clone(),
                Err(_) => return CurrentSurfaceTexture::Lost,
            },
        };
        CurrentSurfaceTexture::Success(SurfaceTexture {
            texture,
            chain: state.chain.clone(),
            resized: std::mem::take(&mut state.resized),
        })
    }
}
#[derive(Debug)]
pub struct SurfaceTexture {
    pub texture: Texture,
    chain: IDXGISwapChain1,
    resized: bool,
}
impl Device {
    pub fn present(&self, frame: SurfaceTexture) -> Result<(), crate::RendererError> {
        // SAFETY: this frame owns its swapchain and the submitted back buffer.
        let interval = u32::from(!(frame.resized && rz('p')));
        unsafe { frame.chain.Present(interval, DXGI_PRESENT(0)) }
            .ok()
            .map_err(super::native_error)
    }
}
#[derive(Debug)]
pub enum CurrentSurfaceTexture {
    Success(SurfaceTexture),
    Lost,
}

// TEMPORARY: experiment switches, removed before review.
fn rz(c: char) -> bool {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| std::env::var("INCULAR_RZ").unwrap_or_default())
        .contains(c)
}
