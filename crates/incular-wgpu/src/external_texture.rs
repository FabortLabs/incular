//! Textures a producer keeps on the renderer's GPU device: video, camera
//! frames, or a 3D view (Flutter's external textures).
//!
//! The renderer asks a [`GpuTextureSource`] for its texture when it draws a
//! picture that shows a frame it has not seen. That hands the source the
//! device in use, so a source needs no other way to reach it, and hears of a
//! replaced device by being asked again with the new one.

use std::sync::{
    Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use incular_image::ImageId;
use incular_platform::PhysicalSize;
use incular_rendering::{
    ExternalTexture, ExternalTextureBackend, ExternalTextureFrame, ImageSampling,
};

use bytemuck::Zeroable as _;

use crate::bind_layouts::ResourceSet;
#[cfg(incular_d3d11)]
use crate::d3d11::{self as wgpu, rejected};
use crate::pipelines::GpuColorMatrixParams;
#[cfg(not(incular_d3d11))]
use wgpu::util::DeviceExt as _;

#[cfg(all(target_arch = "wasm32", any(feature = "webgpu", feature = "webgl")))]
mod browser;
#[cfg(all(target_os = "linux", feature = "vulkan"))]
mod dma_buf;
#[cfg(all(target_os = "android", feature = "vulkan"))]
pub(crate) mod hardware_buffer;
#[cfg(all(target_vendor = "apple", feature = "metal"))]
mod io_surface;
#[cfg(any(incular_d3d11, all(windows, feature = "dx12")))]
mod shared_handle;
#[cfg(all(
    feature = "vulkan",
    any(target_os = "android", all(test, target_os = "linux"))
))]
mod ycbcr;
mod yuv;

#[cfg(all(target_os = "linux", feature = "vulkan"))]
pub use dma_buf::{DmaBuf, DmaBufPlane};
pub use yuv::{YuvColor, YuvLayout, YuvMatrix, YuvPlane, YuvRange};

/// The GPU device a renderer draws with, as a [`GpuTextureSource`] sees it.
///
/// Clones and comparisons are by identity: a source keeps the value it made
/// its textures with, and makes new ones when it is asked with a different
/// one. The device can be used from any thread. Work submitted to
/// [`Self::queue`] runs in order with the renderer's own submissions, so a
/// frame submitted before it is announced is complete when it is drawn.
#[derive(Clone, Debug)]
pub struct GpuDevice(Arc<DeviceState>);

#[derive(Debug)]
struct DeviceState {
    /// Reads the YUV formats of Android's hardware buffers. First, so that its
    /// Vulkan objects go before the device they were made with.
    #[cfg(all(target_os = "android", feature = "vulkan"))]
    ycbcr: Mutex<ycbcr::Converter>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    loss: Arc<Loss>,
    /// Asked directly: `wgpu` notices a removal only when a call fails.
    #[cfg(all(windows, feature = "dx12", not(incular_d3d11)))]
    dx12: Option<windows::Win32::Graphics::Direct3D12::ID3D12Device>,
    bindings: OnceLock<TextureBindings>,
    yuv_bindings: OnceLock<YuvBindings>,
    /// Everyone who was asked for a texture of this device.
    producers: Mutex<Vec<Weak<dyn DeviceTextures>>>,
}

/// Whether a device is gone, and who wants to know.
#[derive(Default)]
struct Loss {
    /// Set when the device is lost, and when the renderer lets go of it.
    lost: AtomicBool,
    notify: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Loss {
    fn report(&self) {
        if !self.lost.swap(true, Ordering::AcqRel)
            && let Some(notify) = self.notify.get()
        {
            notify();
        }
    }
}

impl std::fmt::Debug for Loss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.lost.fmt(f)
    }
}

/// Holds textures of a device that must go before the device can.
trait DeviceTextures: Send + Sync {
    fn release(&self, gpu: &GpuDevice);
}

/// What binds a texture for the renderer's image pipelines.
#[derive(Debug)]
struct TextureBindings {
    layout: wgpu::BindGroupLayout,
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
}

/// What binds a YUV frame besides its planes and a sampler.
#[derive(Debug)]
struct YuvBindings {
    layout: wgpu::BindGroupLayout,
    conversions: wgpu::Buffer,
    /// Filter parameters that change nothing.
    unfiltered: wgpu::Buffer,
}

impl PartialEq for GpuDevice {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for GpuDevice {}

impl GpuDevice {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let loss = Arc::new(Loss::default());
        #[cfg(not(incular_d3d11))]
        {
            let loss = Arc::clone(&loss);
            device.set_device_lost_callback(move |_, _| loss.report());
        }
        // Whatever fails after a loss fails because of it, and the renderer
        // reports that. Other errors stay as fatal as `wgpu` makes them. With
        // WebGPU the browser logs them itself.
        #[cfg(not(incular_d3d11))]
        if device.adapter_info().backend != wgpu::Backend::BrowserWebGpu {
            let loss = Arc::clone(&loss);
            device.on_uncaptured_error(Arc::new(move |error| {
                assert!(loss.lost.load(Ordering::Acquire), "wgpu error: {error}");
            }));
        }
        Self(Arc::new(DeviceState {
            #[cfg(all(windows, feature = "dx12", not(incular_d3d11)))]
            // SAFETY: the guard only lends the device, and the clone keeps a
            // reference of its own.
            dx12: unsafe { device.as_hal::<wgpu::hal::api::Dx12>() }
                .map(|device| device.raw_device().clone()),
            device: device.clone(),
            queue: queue.clone(),
            loss,
            bindings: OnceLock::new(),
            yuv_bindings: OnceLock::new(),
            #[cfg(all(target_os = "android", feature = "vulkan"))]
            ycbcr: Mutex::default(),
            producers: Mutex::default(),
        }))
    }

    /// Gives the device up as if the system had taken it away: the host makes
    /// a new one for every window, and sources are told. For testing how an
    /// application gets over a loss, which drivers cause at any time.
    pub fn lose(&self) {
        self.0.loss.report();
    }

    /// Has the host told, from any thread, when the device is lost. Only the
    /// first call for a device counts.
    #[doc(hidden)]
    pub fn on_lost(&self, notify: impl Fn() + Send + Sync + 'static) {
        let _ = self.0.loss.notify.set(Box::new(notify));
    }

    /// The renderer is gone, or draws with another device from now on.
    pub(crate) fn retire(&self) {
        self.0.loss.lost.store(true, Ordering::Release);
        self.release_textures();
    }

    /// Lets go of the textures drawn last and tells their sources with
    /// [`GpuTextureSource::release`]. Hosts call this when nothing is drawn
    /// for a while, such as when an Android app leaves the screen.
    pub fn release_textures(&self) {
        #[cfg(all(target_os = "android", feature = "vulkan"))]
        lock(&self.0.ycbcr).release_textures();
        // Not held while the sources run.
        let producers = std::mem::take(&mut *lock(&self.0.producers));
        for producer in producers.iter().filter_map(Weak::upgrade) {
            producer.release(self);
        }
    }

    /// Tells devices apart for as long as they live.
    fn address(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    fn add_producer(&self, producer: Weak<dyn DeviceTextures>) {
        let mut producers = lock(&self.0.producers);
        if producers.len() == producers.capacity() {
            producers.retain(|known| known.strong_count() != 0);
        }
        producers.push(producer);
    }

    /// The `wgpu` device.
    #[cfg(not(incular_d3d11))]
    #[must_use]
    pub fn device(&self) -> &wgpu::Device {
        &self.0.device
    }

    /// The queue the renderer submits to.
    #[cfg(not(incular_d3d11))]
    #[must_use]
    pub fn queue(&self) -> &wgpu::Queue {
        &self.0.queue
    }

    /// The Direct3D 11 device. Its immediate context may be used from any
    /// thread: the renderer turned multithread protection on.
    #[cfg(incular_d3d11)]
    #[must_use]
    pub fn d3d11_device(&self) -> &windows::Win32::Graphics::Direct3D11::ID3D11Device {
        self.0.device.raw()
    }

    /// Whether the device stopped working or the renderer no longer uses it.
    /// Its textures are not drawn any more; the source is asked for new ones
    /// once there is a device again.
    #[must_use]
    pub fn is_lost(&self) -> bool {
        #[cfg(incular_d3d11)]
        if self.0.device.is_removed() {
            return true;
        }
        #[cfg(all(windows, feature = "dx12", not(incular_d3d11)))]
        if let Some(device) = &self.0.dx12
            // SAFETY: the query has no arguments and works on a removed device.
            && unsafe { device.GetDeviceRemovedReason() }.is_err()
        {
            return true;
        }
        self.0.loss.lost.load(Ordering::Acquire)
    }

    /// Creates a texture the renderer can draw. The usages it needs, and the
    /// view format an sRGB texture needs, are added to `descriptor`.
    ///
    /// # Errors
    ///
    /// The descriptor is not one of a texture that can be drawn, the device
    /// refused it, or the device is lost.
    #[cfg(not(incular_d3d11))]
    pub fn create_texture(
        &self,
        descriptor: &wgpu::TextureDescriptor<'_>,
    ) -> Result<GpuTexture, GpuTextureError> {
        let encoded = descriptor.format.remove_srgb_suffix();
        let mut view_formats = descriptor.view_formats.to_vec();
        if encoded != descriptor.format && !view_formats.contains(&encoded) {
            view_formats.push(encoded);
        }
        let descriptor = wgpu::TextureDescriptor {
            usage: descriptor.usage | REQUIRED_USAGES,
            view_formats: &view_formats,
            ..descriptor.clone()
        };
        let texture = self.checked(|| Ok(self.0.device.create_texture(&descriptor)))?;
        self.import_texture(texture)
    }

    /// Lets the renderer draw a texture made with [`Self::device`], for
    /// example one wrapped from a handle of the platform. It needs the usages
    /// `TEXTURE_BINDING` and `COPY_SRC`, and an sRGB texture must allow views
    /// of its format without the suffix. `NV12` and `P010` textures are drawn
    /// as YUV frames; see [`GpuTexture::with_yuv_color`].
    ///
    /// Import a texture once and keep the result, which remembers its device.
    /// A `wgpu::Texture` does not, and `wgpu` itself only tells the devices of
    /// one `wgpu::Instance` apart: never pass a texture made with the device
    /// of an earlier call.
    ///
    /// # Errors
    ///
    /// The texture cannot be drawn, was made by another device, or the device
    /// is lost.
    #[cfg(not(incular_d3d11))]
    pub fn import_texture(&self, texture: wgpu::Texture) -> Result<GpuTexture, GpuTextureError> {
        use wgpu::TextureFormat::{
            Bgra8Unorm, Bgra8UnormSrgb, NV12, P010, Rgba8Unorm, Rgba8UnormSrgb,
        };

        let format = texture.format();
        if let Some(layout) = match format {
            NV12 => Some(YuvLayout::Nv12),
            P010 => Some(YuvLayout::P010),
            _ => None,
        } {
            check_drawable(&texture)?;
            let size = PhysicalSize::new(texture.width(), texture.height());
            return self.checked(|| {
                let planes = [wgpu::TextureAspect::Plane0, wgpu::TextureAspect::Plane1]
                    .map(|aspect| Plane::whole(texture.clone(), aspect));
                self.wrap(planes.into(), Some(layout), size)
            });
        }
        if !matches!(
            format,
            Rgba8Unorm | Rgba8UnormSrgb | Bgra8Unorm | Bgra8UnormSrgb
        ) {
            return Err(GpuTextureError::UnsupportedFormat(format!("{format:?}")));
        }
        check_drawable(&texture)?;
        self.checked(|| {
            // Incular blends encoded colors, so an sRGB texture is read
            // without decoding it.
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("incular external texture"),
                format: Some(format.remove_srgb_suffix()),
                mip_level_count: Some(1),
                ..Default::default()
            });
            let size = PhysicalSize::new(texture.width(), texture.height());
            self.wrap(vec![Plane { texture, view }], None, size)
        })
    }

    /// Lets the renderer draw a YUV frame of `size` whose planes are textures
    /// made with [`Self::device`], in the order the [`YuvLayout`] names them.
    /// They need the usages of [`Self::import_texture`].
    ///
    /// Eight-bit planes are `R8Unorm`, or `Rg8Unorm` where two samples
    /// alternate; those of [`YuvLayout::P010`] have 16 bits instead. A packed
    /// layout takes two textures with the same bytes: `Rg8Unorm` with a texel
    /// per pixel and `Rgba8Unorm` with one per two pixels.
    ///
    /// # Errors
    ///
    /// The planes do not fit the layout, cannot be drawn, were made by another
    /// device, or the device is lost.
    #[cfg(not(incular_d3d11))]
    pub fn import_yuv_planes(
        &self,
        layout: YuvLayout,
        size: PhysicalSize,
        planes: Vec<wgpu::Texture>,
    ) -> Result<GpuTexture, GpuTextureError> {
        let expected = layout.textures(size);
        if planes.len() != expected.len() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        for (texture, plane) in planes.iter().zip(expected) {
            check_drawable(texture)?;
            if texture.format() != plane.format {
                return Err(GpuTextureError::UnsupportedFormat(format!(
                    "{:?}",
                    texture.format()
                )));
            }
            if (texture.width(), texture.height()) != (plane.size.width, plane.size.height) {
                return Err(GpuTextureError::InvalidPlanes);
            }
        }
        self.checked(|| {
            let planes = planes
                .into_iter()
                .map(|texture| Plane::whole(texture, wgpu::TextureAspect::All))
                .collect();
            self.wrap(planes, Some(layout), size)
        })
    }

    /// Creates a texture for YUV frames that arrive in CPU memory. Fill it
    /// with [`GpuTexture::write_yuv`]: that copies what the producer made,
    /// less than half the bytes of an RGBA frame, and the GPU does the rest.
    /// Works with every renderer.
    ///
    /// # Errors
    ///
    /// The size is zero or too large, the device has no 16-bit textures for
    /// [`YuvLayout::P010`] or not enough memory, or the device is lost.
    pub fn create_yuv_texture(
        &self,
        layout: YuvLayout,
        size: PhysicalSize,
    ) -> Result<GpuTexture, GpuTextureError> {
        let limit = self.0.device.limits().max_texture_dimension_2d;
        if size.is_zero() || size.width.max(size.height) > limit {
            return Err(GpuTextureError::UnsupportedShape);
        }
        #[cfg(not(incular_d3d11))]
        if layout == YuvLayout::P010 && !self.has_16_bit_textures() {
            return Err(GpuTextureError::UnsupportedFormat("P010".into()));
        }
        self.checked(|| {
            let planes = layout
                .textures(size)
                .map(|plane| {
                    self.create_plane(&wgpu::TextureDescriptor {
                        label: Some("incular YUV plane"),
                        size: wgpu::Extent3d {
                            width: plane.size.width,
                            height: plane.size.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: plane.format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_SRC
                            | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    })
                })
                .collect::<Result<_, _>>()?;
            self.wrap(planes, Some(layout), size)
        })
    }

    /// Runs inside [`Self::checked`], which hears of what `wgpu` refuses.
    fn create_plane(
        &self,
        descriptor: &wgpu::TextureDescriptor<'_>,
    ) -> Result<Plane, GpuTextureError> {
        let device = &self.0.device;
        #[cfg(not(incular_d3d11))]
        {
            let texture = device.create_texture(descriptor);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            Ok(Plane { texture, view })
        }
        #[cfg(incular_d3d11)]
        {
            let texture = device.try_create_texture(descriptor).map_err(rejected)?;
            let view = texture.try_create_view().map_err(rejected)?;
            Ok(Plane { texture, view })
        }
    }

    /// Whether planes of 16-bit samples can be read.
    #[cfg(not(incular_d3d11))]
    fn has_16_bit_textures(&self) -> bool {
        self.device()
            .features()
            .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
    }

    /// Lets the renderer draw a texture of [`Self::d3d11_device`]. It needs
    /// `D3D11_BIND_SHADER_RESOURCE`, and an sRGB texture must be typeless.
    /// `NV12` and `P010` textures are drawn as YUV frames; see
    /// [`GpuTexture::with_yuv_color`].
    ///
    /// # Errors
    ///
    /// The texture cannot be drawn, was made by another device, or the device
    /// is lost.
    #[cfg(incular_d3d11)]
    pub fn import_d3d11_texture(
        &self,
        texture: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    ) -> Result<GpuTexture, GpuTextureError> {
        self.checked(|| {
            let (views, layout) = self.0.device.import(texture)?;
            self.wrap_views(views, layout)
        })
    }

    #[cfg(incular_d3d11)]
    fn wrap_views(
        &self,
        views: Vec<wgpu::TextureView>,
        layout: Option<YuvLayout>,
    ) -> Result<GpuTexture, GpuTextureError> {
        let (width, height) = views[0].texture().size();
        let planes = views
            .into_iter()
            .map(|view| Plane {
                texture: view.texture().clone(),
                view,
            })
            .collect();
        self.wrap(planes, layout, PhysicalSize::new(width, height))
    }

    fn wrap(
        &self,
        planes: Vec<Plane>,
        layout: Option<YuvLayout>,
        size: PhysicalSize,
    ) -> Result<GpuTexture, GpuTextureError> {
        self.make_bindings(layout.is_some())?;
        let texture = GpuTexture {
            shared: Arc::new(TextureState {
                gpu: self.clone(),
                planes,
                layout,
                size,
                linear: OnceLock::new(),
                nearest: OnceLock::new(),
            }),
            alpha: TextureAlpha::default(),
            color: YuvColor::default(),
            crop: None,
        };
        // Binding it now makes the device check it.
        texture.bind_group(ImageSampling::Linear);
        Ok(texture)
    }

    /// Runs `make` and turns what the device has against it into an error.
    fn checked<T>(
        &self,
        make: impl FnOnce() -> Result<T, GpuTextureError>,
    ) -> Result<T, GpuTextureError> {
        if self.is_lost() {
            return Err(GpuTextureError::DeviceLost);
        }
        #[cfg(not(incular_d3d11))]
        let made = {
            // Browsers answer on a later task. Leaving the error uncaptured
            // there reports it in the console instead of losing it.
            let answers_now = self.0.device.adapter_info().backend != wgpu::Backend::BrowserWebGpu;
            let scopes = answers_now.then(|| {
                let scope = |filter| self.0.device.push_error_scope(filter);
                (
                    scope(wgpu::ErrorFilter::Validation),
                    scope(wgpu::ErrorFilter::OutOfMemory),
                )
            });
            let made = make();
            let answer = |scope: wgpu::ErrorScopeGuard| {
                let answer = std::pin::pin!(scope.pop());
                let mut context = std::task::Context::from_waker(std::task::Waker::noop());
                match std::future::Future::poll(answer, &mut context) {
                    std::task::Poll::Ready(error) => error,
                    std::task::Poll::Pending => None,
                }
            };
            let error = scopes.and_then(|(validation, memory)| {
                // The last scope opened has to end first.
                let memory = answer(memory);
                answer(validation).or(memory)
            });
            match error {
                Some(error) => Err(GpuTextureError::Rejected(error.to_string())),
                None => made,
            }
        };
        #[cfg(incular_d3d11)]
        let made = make();
        if self.is_lost() {
            return Err(GpuTextureError::DeviceLost);
        }
        made
    }

    /// Makes what binds textures, and YUV frames if `is_yuv`, once for the device.
    fn make_bindings(&self, is_yuv: bool) -> Result<(), GpuTextureError> {
        let layout = |label, set: ResourceSet| {
            let layout = set.layout().expect("image bindings");
            let entries: Vec<_> = layout
                .iter()
                .map(|&(binding, kind)| crate::pipelines::layout_entry(binding, kind))
                .collect();
            self.0
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(label),
                    entries: &entries,
                })
        };
        // Another thread may set either first, which makes no difference.
        if self.0.bindings.get().is_none() {
            let _ = self.0.bindings.set(TextureBindings {
                layout: layout("incular external texture layout", ResourceSet::Images),
                linear: self.sampler(wgpu::FilterMode::Linear)?,
                nearest: self.sampler(wgpu::FilterMode::Nearest)?,
            });
        }
        if is_yuv && self.0.yuv_bindings.get().is_none() {
            let mut unfiltered = GpuColorMatrixParams::zeroed();
            unfiltered.stage[3] = 1;
            let _ = self.0.yuv_bindings.set(YuvBindings {
                layout: layout("incular YUV texture layout", ResourceSet::YuvImages),
                conversions: self.uniform(bytemuck::cast_slice(&yuv::conversions()))?,
                unfiltered: self.uniform(bytemuck::bytes_of(&unfiltered))?,
            });
        }
        Ok(())
    }

    fn bindings(&self) -> &TextureBindings {
        self.0.bindings.get().expect("made with the first texture")
    }

    fn yuv_bindings(&self) -> &YuvBindings {
        self.0
            .yuv_bindings
            .get()
            .expect("made with the first YUV texture")
    }

    fn sampler(&self, filter: wgpu::FilterMode) -> Result<wgpu::Sampler, GpuTextureError> {
        let descriptor = wgpu::SamplerDescriptor {
            label: Some("incular external texture sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: filter,
            min_filter: filter,
            ..Default::default()
        };
        #[cfg(not(incular_d3d11))]
        return Ok(self.0.device.create_sampler(&descriptor));
        #[cfg(incular_d3d11)]
        self.0
            .device
            .try_create_sampler(&descriptor)
            .map_err(rejected)
    }

    fn uniform(&self, contents: &[u8]) -> Result<wgpu::Buffer, GpuTextureError> {
        #[cfg(not(incular_d3d11))]
        return Ok(self
            .0
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("incular YUV parameters"),
                contents,
                usage: wgpu::BufferUsages::UNIFORM,
            }));
        #[cfg(incular_d3d11)]
        self.0.device.try_create_uniform(contents).map_err(rejected)
    }
}

/// Sampling draws the texture; copying takes the frame a frozen widget holds.
#[cfg(not(incular_d3d11))]
const REQUIRED_USAGES: wgpu::TextureUsages =
    wgpu::TextureUsages::TEXTURE_BINDING.union(wgpu::TextureUsages::COPY_SRC);

/// Checks what drawing any plane or picture takes.
#[cfg(not(incular_d3d11))]
fn check_drawable(texture: &wgpu::Texture) -> Result<(), GpuTextureError> {
    if texture.dimension() != wgpu::TextureDimension::D2
        || texture.depth_or_array_layers() != 1
        || texture.sample_count() != 1
    {
        return Err(GpuTextureError::UnsupportedShape);
    }
    let missing = REQUIRED_USAGES.difference(texture.usage());
    if missing.is_empty() {
        Ok(())
    } else {
        Err(GpuTextureError::MissingUsage(missing))
    }
}

/// Describes a texture made from a handle of the platform.
#[cfg(any(
    all(windows, feature = "dx12", not(incular_d3d11)),
    all(target_vendor = "apple", feature = "metal"),
    all(any(target_os = "linux", target_os = "android"), feature = "vulkan"),
))]
const fn imported_descriptor(
    size: wgpu::Extent3d,
    format: wgpu::TextureFormat,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("incular shared texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: REQUIRED_USAGES,
        view_formats: &[],
    }
}

/// How the alpha channel of a [`GpuTexture`] relates to its colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureAlpha {
    /// Colors are already multiplied by alpha, as rendering with blending
    /// leaves them, and as Flutter expects them.
    #[default]
    Premultiplied,
    /// The texture is opaque, whatever its alpha channel holds.
    Opaque,
    /// Colors are independent of alpha, as in most image files.
    Straight,
}

/// Why a texture cannot be drawn.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GpuTextureError {
    #[error("the texture belongs to another GPU device than the renderer")]
    OtherDevice,
    #[error("the GPU device was lost")]
    DeviceLost,
    #[error("a texture of format {0} cannot be drawn; use 8-bit RGBA or BGRA, NV12 or P010")]
    UnsupportedFormat(String),
    #[error("only single-sampled 2D textures of one layer can be drawn")]
    UnsupportedShape,
    #[error("the texture was created without the usages {0:?}")]
    MissingUsage(::wgpu::TextureUsages),
    #[error("the planes do not fit the YUV layout and size of the texture")]
    InvalidPlanes,
    #[error("the cropped area is empty or reaches outside the texture")]
    InvalidCrop,
    #[error("the GPU device refused the texture: {0}")]
    Rejected(String),
    #[error("this renderer cannot open textures of that kind")]
    SharedHandlesUnsupported,
    #[error("the external texture was not made by `incular_wgpu::external_texture`")]
    UnknownBackend,
}

/// A texture on the renderer's device, ready to draw.
///
/// Cloning is cheap and names the same texture. Make one per texture and
/// return clones of it: it keeps what the renderer needs to bind it, so
/// drawing further frames from it creates no GPU objects.
#[derive(Clone, Debug)]
pub struct GpuTexture {
    shared: Arc<TextureState>,
    alpha: TextureAlpha,
    /// Unused unless the texture has a YUV layout.
    color: YuvColor,
    /// `[left, top, right, bottom]` in texture coordinates.
    crop: Option<[f32; 4]>,
}

#[derive(Debug)]
struct TextureState {
    gpu: GpuDevice,
    /// What the shader reads: one texture, or two or three of a YUV frame.
    planes: Vec<Plane>,
    layout: Option<YuvLayout>,
    size: PhysicalSize,
    linear: OnceLock<wgpu::BindGroup>,
    nearest: OnceLock<wgpu::BindGroup>,
}

#[derive(Debug)]
struct Plane {
    /// Planes of one native frame can share it.
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

#[cfg(not(incular_d3d11))]
impl Plane {
    fn whole(texture: wgpu::Texture, aspect: wgpu::TextureAspect) -> Self {
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("incular YUV plane"),
            aspect,
            mip_level_count: Some(1),
            ..Default::default()
        });
        Self { texture, view }
    }
}

impl PartialEq for GpuTexture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
            && self.alpha == other.alpha
            && self.color == other.color
            && self.crop == other.crop
    }
}

impl GpuTexture {
    /// The `wgpu` texture, to render or copy into. Do not destroy it. For a
    /// YUV frame it is the one with luma; [`Self::planes`] has them all.
    #[cfg(not(incular_d3d11))]
    #[must_use]
    pub fn texture(&self) -> &wgpu::Texture {
        &self.shared.planes[0].texture
    }

    /// The textures the renderer reads: one, or those of a YUV frame's planes.
    /// Planes of a single `NV12` or `P010` texture give it twice.
    #[cfg(not(incular_d3d11))]
    pub fn planes(&self) -> impl ExactSizeIterator<Item = &wgpu::Texture> {
        self.shared.planes.iter().map(|plane| &plane.texture)
    }

    /// How a YUV frame lies in its planes; `None` for RGB.
    #[must_use]
    pub fn yuv_layout(&self) -> Option<YuvLayout> {
        self.shared.layout
    }

    /// The device the texture was made with.
    #[must_use]
    pub fn gpu(&self) -> &GpuDevice {
        &self.shared.gpu
    }

    /// Width and height in texels, without the crop.
    #[must_use]
    pub fn size(&self) -> PhysicalSize {
        self.shared.size
    }

    /// Sets what the alpha channel means; [`TextureAlpha::Premultiplied`]
    /// unless set. YUV frames are opaque whatever is set.
    #[must_use]
    pub fn with_alpha(mut self, alpha: TextureAlpha) -> Self {
        self.alpha = alpha;
        self
    }

    /// Says which colors the samples of a YUV frame stand for; BT.709 with
    /// limited range, or what the system says of the frame, unless set. RGB
    /// textures ignore it.
    #[must_use]
    pub fn with_yuv_color(mut self, color: YuvColor) -> Self {
        self.color = color;
        self
    }

    /// Copies a frame from CPU memory into a texture of
    /// [`GpuDevice::create_yuv_texture`], one entry per plane of its layout.
    /// It is drawn once it is announced, like any other new contents.
    ///
    /// # Errors
    ///
    /// The texture was not made for this, or the planes do not fit its layout
    /// and size. Nothing is written then.
    pub fn write_yuv(&self, planes: &[YuvPlane<'_>]) -> Result<(), GpuTextureError> {
        let state = &*self.shared;
        let layout = state.layout.ok_or(GpuTextureError::InvalidPlanes)?;
        if planes.len() != layout.plane_count() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        let writes = || {
            layout
                .textures(state.size)
                .enumerate()
                .map(|(index, plane)| (planes[layout.memory_plane(index)], plane))
        };
        writes().try_for_each(|(memory, plane)| memory.holds(plane))?;
        #[cfg(not(incular_d3d11))]
        if !self
            .planes()
            .all(|texture| texture.usage().contains(wgpu::TextureUsages::COPY_DST))
        {
            return Err(GpuTextureError::MissingUsage(wgpu::TextureUsages::COPY_DST));
        }
        #[cfg(incular_d3d11)]
        if !state.planes.iter().all(|plane| plane.texture.is_writable()) {
            return Err(GpuTextureError::MissingUsage(
                ::wgpu::TextureUsages::COPY_DST,
            ));
        }
        for ((memory, plane), texture) in writes().zip(&state.planes) {
            state.gpu.0.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                memory.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(memory.stride),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: plane.size.width,
                    height: plane.size.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        Ok(())
    }

    /// Draws only this area, in texels from the top left corner. Texels
    /// outside it do not bleed in, so it can cut off the padding that video
    /// decoders add.
    ///
    /// # Errors
    ///
    /// The area is empty or reaches outside the texture.
    pub fn cropped(
        mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuTextureError> {
        let PhysicalSize {
            width: full_width,
            height: full_height,
        } = self.shared.size;
        let inside = |start: u32, length: u32, full: u32| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= full)
        };
        if !inside(x, width, full_width) || !inside(y, height, full_height) {
            return Err(GpuTextureError::InvalidCrop);
        }
        let whole = (x, y, width, height) == (0, 0, full_width, full_height);
        let (w, h) = (full_width as f32, full_height as f32);
        self.crop = (!whole).then(|| {
            [
                x as f32 / w,
                y as f32 / h,
                (x + width) as f32 / w,
                (y + height) as f32 / h,
            ]
        });
        Ok(self)
    }

    /// What `sampling.y` tells the pipeline that draws this.
    pub(crate) fn shader_code(&self) -> f32 {
        match self.shared.layout {
            Some(layout) => yuv::shader_code(layout, self.color),
            None => match self.alpha {
                TextureAlpha::Straight => 0.,
                TextureAlpha::Premultiplied => 1.,
                TextureAlpha::Opaque => 2.,
            },
        }
    }

    pub(crate) fn is_yuv(&self) -> bool {
        self.shared.layout.is_some()
    }

    pub(crate) const fn crop(&self) -> Option<[f32; 4]> {
        self.crop
    }

    pub(crate) fn view(&self) -> &wgpu::TextureView {
        &self.shared.planes[0].view
    }

    /// The texture bound for the image pipeline. Only the nearest shader
    /// path and the hardware's linear filter tell samplers apart.
    pub(crate) fn bind_group(&self, sampling: ImageSampling) -> &wgpu::BindGroup {
        let state = &*self.shared;
        let bindings = state.gpu.bindings();
        let (slot, sampler) = if sampling == ImageSampling::Nearest {
            (&state.nearest, &bindings.nearest)
        } else {
            (&state.linear, &bindings.linear)
        };
        slot.get_or_init(|| {
            if self.is_yuv() {
                return self.yuv_bind_group(sampler, &state.gpu.yuv_bindings().unfiltered);
            }
            state
                .gpu
                .0
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("incular external texture bind group"),
                    layout: &bindings.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(self.view()),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                    ],
                })
        })
    }

    /// The planes of a YUV frame bound with a paint's color filter.
    pub(crate) fn filtered_yuv_bind_group(
        &self,
        sampler: &wgpu::Sampler,
        filter: &GpuColorMatrixParams,
    ) -> wgpu::BindGroup {
        let filter = self
            .shared
            .gpu
            .uniform(bytemuck::bytes_of(filter))
            .expect("allocate effect uniform");
        self.yuv_bind_group(sampler, &filter)
    }

    fn yuv_bind_group(&self, sampler: &wgpu::Sampler, filter: &wgpu::Buffer) -> wgpu::BindGroup {
        let state = &*self.shared;
        let bindings = state.gpu.yuv_bindings();
        let plane = |index: usize| {
            // The shader does not read a third plane where there is none.
            let plane = state.planes.get(index).unwrap_or(&state.planes[1]);
            wgpu::BindingResource::TextureView(&plane.view)
        };
        let resources = [
            plane(0),
            wgpu::BindingResource::Sampler(sampler),
            filter.as_entire_binding(),
            plane(1),
            plane(2),
            bindings.conversions.as_entire_binding(),
        ];
        let mut binding = 0..;
        let entries = resources.map(|resource| wgpu::BindGroupEntry {
            binding: binding.next().expect("endless"),
            resource,
        });
        state
            .gpu
            .0
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("incular YUV texture bind group"),
                layout: &bindings.layout,
                entries: &entries,
            })
    }

    /// A texture of its own with what this one shows at this point of the
    /// queue.
    #[cfg(not(incular_d3d11))]
    fn copied(&self) -> Result<Self, GpuTextureError> {
        let gpu = &self.shared.gpu;
        let copy = gpu.checked(|| {
            let mut encoder =
                gpu.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("incular held external texture"),
                    });
            let mut copies = Vec::with_capacity(self.shared.planes.len());
            for (index, source) in self.planes().enumerate() {
                let format = source.format();
                let mut size = source.size();
                // The planes of one native texture are parts of it.
                let aspect = if !format.is_multi_planar_format() {
                    wgpu::TextureAspect::All
                } else if index == 0 {
                    wgpu::TextureAspect::Plane0
                } else {
                    size.width = size.width.div_ceil(2);
                    size.height = size.height.div_ceil(2);
                    wgpu::TextureAspect::Plane1
                };
                let copy = gpu.device().create_texture(&wgpu::TextureDescriptor {
                    label: Some("incular held external texture"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    // Copies only need equal texel layouts; the encoded format
                    // needs no other view.
                    format: format
                        .aspect_specific_format(aspect)
                        .unwrap_or(format)
                        .remove_srgb_suffix(),
                    usage: REQUIRED_USAGES | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        aspect,
                        ..source.as_image_copy()
                    },
                    copy.as_image_copy(),
                    size,
                );
                copies.push(Plane::whole(copy, wgpu::TextureAspect::All));
            }
            gpu.queue().submit([encoder.finish()]);
            gpu.wrap(copies, self.shared.layout, self.shared.size)
        })?;
        Ok(Self {
            shared: copy.shared,
            ..self.clone()
        })
    }

    #[cfg(incular_d3d11)]
    fn copied(&self) -> Result<Self, GpuTextureError> {
        let gpu = &self.shared.gpu;
        let state = &*self.shared;
        let copy = gpu.checked(|| {
            // One native texture with both planes, or a texture for each.
            if let [first, second, ..] = &*state.planes
                && first.texture.same_resource(&second.texture)
            {
                let (views, layout) = gpu.0.device.copy(&first.texture)?;
                return gpu.wrap_views(views, layout);
            }
            let planes = state
                .planes
                .iter()
                .map(|plane| {
                    let view = gpu.0.device.copy_plane(&plane.texture)?;
                    Ok(Plane {
                        texture: view.texture().clone(),
                        view,
                    })
                })
                .collect::<Result<_, GpuTextureError>>()?;
            gpu.wrap(planes, state.layout, state.size)
        })?;
        Ok(Self {
            shared: copy.shared,
            ..self.clone()
        })
    }
}

/// A producer of textures: a video decoder, a camera, a 3D view.
///
/// A closure `Fn(&GpuDevice, PhysicalSize) -> Option<GpuTexture>` is one too.
pub trait GpuTextureSource: Send + Sync + 'static {
    /// The texture with the newest frame, or `None` to draw nothing until the
    /// next frame is announced.
    ///
    /// Called on the thread that renders the window, when a visible texture
    /// shows a frame that was announced since the last call, when `size` (the
    /// device pixels it covers) changed, and when `gpu` is a new device
    /// because the old one was lost. It may be called more often. Keep `gpu`
    /// to make textures elsewhere, or render the frame right here. Do not
    /// wait for the UI thread.
    ///
    /// The texture may be the one returned before, with new contents, or
    /// another. Work on the renderer's queue may write it again at any time.
    /// A frozen widget keeps a copy, made when it is first drawn frozen;
    /// alternate between textures if it must be exactly the last frame shown.
    fn texture(&self, gpu: &GpuDevice, size: PhysicalSize) -> Option<GpuTexture>;

    /// Let go of `gpu` and every texture made with it, and stop rendering to
    /// them (Flutter's `onSurfaceCleanup`). Called once after the device was
    /// lost or its last window closed, and when an Android app leaves the
    /// screen, where `gpu` goes on working. [`Self::texture`] is called again
    /// when there is something to draw.
    ///
    /// Direct3D 12 makes no new device while anything holds on to a lost one,
    /// so windows stay blank until this has happened. The call comes on the
    /// UI thread; do not wait for the rendering thread.
    fn release(&self, gpu: &GpuDevice) {
        let _ = gpu;
    }
}

impl<F> GpuTextureSource for F
where
    F: Fn(&GpuDevice, PhysicalSize) -> Option<GpuTexture> + Send + Sync + 'static,
{
    fn texture(&self, gpu: &GpuDevice, size: PhysicalSize) -> Option<GpuTexture> {
        self(gpu, size)
    }
}

/// Makes a source that a texture registration can show
/// (`TextureRegistration::set_external_texture`).
#[must_use]
pub fn external_texture(source: impl GpuTextureSource) -> ExternalTexture {
    ExternalTexture::new(Arc::new(Producer {
        source: Box::new(source),
        drawn: Mutex::default(),
    }))
}

/// The texture a renderer drew for one frame.
#[derive(Clone)]
pub(crate) struct DrawnTexture {
    frame: u64,
    size: PhysicalSize,
    pub(crate) texture: GpuTexture,
    /// Names these contents in batches and in the backdrop cache's keys: a
    /// texture that was written again is a different image.
    pub(crate) content: ImageId,
}

impl DrawnTexture {
    fn new(frame: u64, size: PhysicalSize, texture: GpuTexture) -> Self {
        // Decoded images count up from one; these stay out of their way.
        static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
        Self {
            frame,
            size,
            texture,
            content: ImageId(NEXT.fetch_add(1, Ordering::Relaxed)),
        }
    }
}

/// The last texture drawn on each device. Windows share one device; a
/// screenshot renderer may add another.
#[derive(Default)]
struct DrawnTextures {
    drawn: Vec<DrawnTexture>,
    /// Devices that know this producer, by address. An entry goes when its
    /// device releases its textures, which it does before it is freed.
    known_to: Vec<usize>,
}

impl DrawnTextures {
    fn on(&self, gpu: &GpuDevice) -> Option<&DrawnTexture> {
        self.drawn.iter().find(|drawn| drawn.texture.gpu() == gpu)
    }

    fn replace(&mut self, gpu: &GpuDevice, drawn: Option<DrawnTexture>) {
        self.drawn
            .retain(|old| old.texture.gpu() != gpu && !old.texture.gpu().is_lost());
        self.drawn.extend(drawn);
    }

    fn any_usable(&self) -> bool {
        self.drawn
            .iter()
            .any(|drawn| !drawn.texture.gpu().is_lost())
    }

    /// Whether `gpu` has yet to be told of the producer.
    fn meet(&mut self, gpu: &GpuDevice) -> bool {
        let address = gpu.address();
        let new = !self.known_to.contains(&address);
        if new {
            self.known_to.push(address);
        }
        new
    }

    fn release(&mut self, gpu: &GpuDevice) {
        self.drawn.retain(|old| old.texture.gpu() != gpu);
        self.forget(gpu);
    }

    fn forget(&mut self, gpu: &GpuDevice) {
        let address = gpu.address();
        self.known_to.retain(|known| *known != address);
    }
}

/// A source with what was drawn of it.
struct Producer {
    source: Box<dyn GpuTextureSource>,
    drawn: Mutex<DrawnTextures>,
}

/// The frame a frozen widget keeps showing.
struct Held {
    producer: Arc<Producer>,
    drawn: Mutex<DrawnTextures>,
}

/// A panicking source leaves nothing half written behind.
fn lock<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DeviceTextures for Producer {
    fn release(&self, gpu: &GpuDevice) {
        lock(&self.drawn).release(gpu);
        self.source.release(gpu);
    }
}

impl DeviceTextures for Held {
    fn release(&self, gpu: &GpuDevice) {
        // The copy is the renderer's own. It is all that is left of the frame
        // when an app only leaves the screen.
        if gpu.is_lost() {
            lock(&self.drawn).release(gpu);
        } else {
            lock(&self.drawn).forget(gpu);
        }
    }
}

impl ExternalTextureBackend for Producer {
    fn has_frame(&self) -> bool {
        lock(&self.drawn).any_usable()
    }

    fn hold(self: Arc<Self>) -> Arc<dyn ExternalTextureBackend> {
        Arc::new(Held {
            producer: self,
            drawn: Mutex::default(),
        })
    }
}

impl ExternalTextureBackend for Held {
    fn has_frame(&self) -> bool {
        lock(&self.drawn).any_usable()
    }

    fn hold(self: Arc<Self>) -> Arc<dyn ExternalTextureBackend> {
        self
    }
}

impl Producer {
    fn draw(
        self: &Arc<Self>,
        gpu: &GpuDevice,
        frame: u64,
        size: PhysicalSize,
    ) -> Result<Option<DrawnTexture>, GpuTextureError> {
        // The lock is not held while the source runs: the UI thread takes it
        // to announce a frame.
        let last = lock(&self.drawn).on(gpu).cloned();
        if let Some(last) = &last
            && last.frame >= frame
            && last.size == size
        {
            return Ok(Some(last.clone()));
        }
        // First, so that even a source without a texture yet hears of a loss.
        if lock(&self.drawn).meet(gpu) {
            let producer: Weak<Self> = Arc::downgrade(self);
            gpu.add_producer(producer);
        }
        let texture = self.source.texture(gpu, size);
        if let Some(texture) = &texture
            && texture.gpu() != gpu
        {
            // A source may not have noticed yet that its device is gone.
            return if texture.gpu().is_lost() {
                lock(&self.drawn).replace(gpu, None);
                Ok(None)
            } else {
                Err(GpuTextureError::OtherDevice)
            };
        }
        let drawn = texture.map(|texture| match last {
            Some(last) if last.frame >= frame && last.texture == texture => {
                DrawnTexture { size, ..last }
            }
            _ => DrawnTexture::new(frame, size, texture),
        });
        lock(&self.drawn).replace(gpu, drawn.clone());
        Ok(drawn)
    }
}

impl Held {
    fn draw(
        self: &Arc<Self>,
        gpu: &GpuDevice,
        frame: u64,
        size: PhysicalSize,
    ) -> Result<Option<DrawnTexture>, GpuTextureError> {
        if let Some(held) = lock(&self.drawn).on(gpu) {
            return Ok(Some(held.clone()));
        }
        let shown = lock(&self.producer.drawn).on(gpu).cloned();
        let shown = match shown {
            Some(shown) => Some(shown),
            None => self.producer.draw(gpu, frame, size)?,
        };
        let Some(shown) = shown else {
            return Ok(None);
        };
        let held = DrawnTexture::new(shown.frame, size, shown.texture.copied()?);
        let mut drawn = lock(&self.drawn);
        drawn.replace(gpu, Some(held.clone()));
        let new = drawn.meet(gpu);
        drop(drawn);
        if new {
            let holder: Weak<Self> = Arc::downgrade(self);
            gpu.add_producer(holder);
        }
        Ok(Some(held))
    }
}

/// The texture to draw for `frame` at `size` device pixels, or `None` while
/// its producer has none for this device.
pub(crate) fn resolve(
    frame: &ExternalTextureFrame,
    gpu: &GpuDevice,
    size: PhysicalSize,
) -> Result<Option<DrawnTexture>, GpuTextureError> {
    if gpu.is_lost() {
        return Ok(None);
    }
    let backend: Arc<dyn std::any::Any + Send + Sync> = frame.backend().clone();
    let drawn = if let Ok(producer) = Arc::clone(&backend).downcast::<Producer>() {
        producer.draw(gpu, frame.number(), size)
    } else if let Ok(held) = backend.downcast::<Held>() {
        held.draw(gpu, frame.number(), size)
    } else {
        Err(GpuTextureError::UnknownBackend)
    };
    match drawn {
        // The device can be lost at any point in between.
        Err(GpuTextureError::DeviceLost) => Ok(None),
        drawn => drawn,
    }
}
