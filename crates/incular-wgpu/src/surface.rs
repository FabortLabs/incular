//! Native presentation-surface policy.
//!
//! This module translates platform-level window transparency into WGPU's
//! explicit compositor contract. It does not derive presentation behavior from
//! draw colors: surface compositing is a window property, while alpha in render
//! content is valid for antialiasing, effects, and offscreen composition in
//! every window.

#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use incular_config::TransparencyMode;
use incular_core::Color;

/// Alpha representation expected in the texture handed to the native
/// compositor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceAlphaRepresentation {
    /// Framebuffer alpha is ignored by the native compositor. Incular's render
    /// target still contains premultiplied scene RGB because ordinary
    /// source-over blending accumulates that representation.
    Opaque,
    /// RGB is already multiplied by alpha before presentation.
    Premultiplied,
    /// RGB is straight; the native compositor multiplies it by alpha.
    Straight,
}

impl SurfaceAlphaRepresentation {
    /// Converts one RGBA8 surface readback pixel into Incular's canonical
    /// straight-alpha RGBA8 representation.
    ///
    /// The input is already in RGBA channel order. For sRGB targets the RGB
    /// channels are decoded to linear light before unpremultiplication and
    /// encoded again afterwards. Dividing encoded sRGB bytes by alpha would be
    /// mathematically incorrect and shifts partially transparent colors.
    #[must_use]
    pub fn to_straight_rgba8(self, format: wgpu::TextureFormat, rgba: [u8; 4]) -> [u8; 4] {
        if matches!(self, Self::Straight) || rgba[3] == u8::MAX {
            return rgba;
        }
        if rgba[3] == 0 {
            return [0; 4];
        }

        if format.is_srgb() {
            let alpha = f32::from(rgba[3]) / 255.0;
            let [red, green, blue, _] =
                Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3]).to_linear_rgba();
            let straight =
                Color::from_linear_rgba([red / alpha, green / alpha, blue / alpha, alpha]);
            [straight.red, straight.green, straight.blue, straight.alpha]
        } else {
            // Normalize through a single-precision multiplier, then reuse
            // one alpha reciprocal for RGB. Preserve these rounding points:
            // the pinned straight RGBA8 readback stores ties to even after
            // the float operations, not after an exact byte ratio.
            const NORMALIZE: f32 = 1.0 / 255.0;
            let inverse_alpha = 1.0 / (f32::from(rgba[3]) * NORMALIZE);
            let unpremultiply = |channel: u8| -> u8 {
                let straight = (f32::from(channel) * NORMALIZE) * inverse_alpha;
                (straight.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
            };
            [
                unpremultiply(rgba[0]),
                unpremultiply(rgba[1]),
                unpremultiply(rgba[2]),
                rgba[3],
            ]
        }
    }
}

/// Chooses the swapchain format for a surface whose backend prefers
/// `preferred`.
///
/// Incular composites in encoded sRGB (see
/// [`incular_rendering::working_rgba`]), so it renders into the non-sRGB
/// variant of the preferred format: an sRGB target would decode before
/// blending and encode afterwards, blending in linear light and lightening
/// every translucent dark color. The preferred format is kept only when the
/// surface offers no non-sRGB variant of it.
#[must_use]
pub fn select_surface_format(
    preferred: wgpu::TextureFormat,
    supported: &[wgpu::TextureFormat],
) -> wgpu::TextureFormat {
    let encoded = preferred.remove_srgb_suffix();
    if supported.contains(&encoded) {
        encoded
    } else {
        preferred
    }
}

/// Concrete presentation contract selected for one WGPU surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceAlphaPlan {
    composite_mode: wgpu::CompositeAlphaMode,
    representation: SurfaceAlphaRepresentation,
}

impl SurfaceAlphaPlan {
    /// Resolves a window-level transparency contract against one surface's
    /// advertised WGPU alpha capabilities.
    pub fn select(
        transparency_mode: TransparencyMode,
        supported: &[wgpu::CompositeAlphaMode],
    ) -> Result<Self, SurfaceAlphaError> {
        if transparency_mode == TransparencyMode::Transparent {
            if supported.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
                return Ok(Self {
                    composite_mode: wgpu::CompositeAlphaMode::PreMultiplied,
                    representation: SurfaceAlphaRepresentation::Premultiplied,
                });
            }
            if supported.contains(&wgpu::CompositeAlphaMode::PostMultiplied) {
                return Ok(Self {
                    composite_mode: wgpu::CompositeAlphaMode::PostMultiplied,
                    representation: SurfaceAlphaRepresentation::Straight,
                });
            }
            return Err(SurfaceAlphaError::TransparentCompositingUnsupported);
        }
        if supported.contains(&wgpu::CompositeAlphaMode::Opaque) {
            return Ok(Self {
                composite_mode: wgpu::CompositeAlphaMode::Opaque,
                representation: SurfaceAlphaRepresentation::Opaque,
            });
        }
        if supported.contains(&wgpu::CompositeAlphaMode::Inherit) {
            return Ok(Self {
                composite_mode: wgpu::CompositeAlphaMode::Inherit,
                representation: SurfaceAlphaRepresentation::Opaque,
            });
        }
        Err(SurfaceAlphaError::NoOpaqueCompositingMode)
    }

    #[must_use]
    pub const fn composite_mode(self) -> wgpu::CompositeAlphaMode {
        self.composite_mode
    }

    #[must_use]
    pub const fn representation(self) -> SurfaceAlphaRepresentation {
        self.representation
    }

    #[must_use]
    pub const fn requires_straight_alpha_conversion(self) -> bool {
        matches!(self.representation, SurfaceAlphaRepresentation::Straight)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SurfaceAlphaError {
    #[error(
        "transparent window requires premultiplied or postmultiplied surface compositing, but the surface supports neither"
    )]
    TransparentCompositingUnsupported,
    #[error("surface reported neither opaque nor inherited compositing for an opaque window")]
    NoOpaqueCompositingMode,
}

/// Shared ownership of a native window and its display-handle provider.
///
/// Surfaces and renderers retain this target, including while asynchronous
/// initialization is pending and when a lost surface is recreated. Dropping
/// the caller's window reference therefore cannot invalidate a GPU surface.
/// Native backend thread requirements still apply (for example, create Metal
/// surfaces on the main thread).
#[derive(Clone)]
pub struct WindowSurfaceTarget {
    pub(crate) native_animation: bool,
    pub(crate) owner: std::sync::Arc<dyn wgpu::DisplayAndWindowHandle>,
}

impl WindowSurfaceTarget {
    /// Retains a window that provides borrowed, lifetime-bound native handles.
    #[must_use]
    pub fn new<W: wgpu::DisplayAndWindowHandle + 'static>(window: std::sync::Arc<W>) -> Self {
        Self {
            owner: window,
            native_animation: false,
        }
    }

    /// Allows the platform compositor to move or fade paint-only content
    /// on this transparent window. Use only for presentation surfaces with
    /// no moving hit targets, semantics or embedded native views. This does
    /// not move the HWND, its input region or accessibility geometry.
    ///
    /// Currently Windows wgpu DX12 delegates eligible linear root slots.
    /// Translation resamples an already rasterized layer and opacity uses
    /// native composition precision. Subpixel edges and color quantization
    /// can differ from per-frame rasterization. Explicit captures always
    /// render the authoritative slot sample rather than an OS screenshot.
    /// Other windows and unsupported scenes use the normal renderer.
    #[must_use]
    pub fn with_native_animation(mut self) -> Self {
        self.native_animation = true;
        self
    }

    pub(crate) fn create_surface(
        &self,
        instance: &wgpu::Instance,
    ) -> Result<wgpu::Surface<'static>, wgpu::CreateSurfaceError> {
        instance.create_surface(self.owner.clone())
    }
}

/// Configures the surface of a new renderer. A driver that refuses is an
/// error the host can act on, for example with another backend.
pub(crate) fn configure_new_surface(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
) -> Result<(), crate::RendererError> {
    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    try_configure(surface, device, config)
        .map_err(|error| crate::RendererError::DriverInitialization(error.to_string()))?;
    #[cfg(any(incular_d3d11, target_arch = "wasm32"))]
    configure_surface(surface, device, config);
    #[cfg(incular_d3d11)]
    surface.check_configuration()?;
    Ok(())
}

/// Configures `surface`, which waits for the GPU to finish earlier work.
///
/// wgpu counts it as a failure when another thread submits meanwhile, as the
/// compositor of another window's animation does, and its error would end the
/// process. The next attempt succeeds unless that happens again.
pub(crate) fn configure_surface(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
) {
    // Direct3D 11 waits for nothing, and a browser's page thread cannot wait
    // for the outcome.
    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    if try_configure(surface, device, config).is_ok() {
        return;
    }
    // By now it is another error, which goes the usual way.
    surface.configure(device, config);
}

#[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
fn try_configure(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
) -> Result<(), wgpu::Error> {
    let mut attempts = 8;
    loop {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(device, config);
        // Native error scopes resolve at once.
        let Some(error) = pollster::block_on(scope.pop()) else {
            return Ok(());
        };
        attempts -= 1;
        if attempts == 0 {
            return Err(error);
        }
    }
}
