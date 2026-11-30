//! Application-supplied offscreen shader warm-up on the real wgpu renderer.

use std::{future::Future, pin::Pin};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree};

use super::{
    CapturedFrame, PhysicalSize, RendererError, TransparencyMode, WgpuRenderer, WindowSurfaceTarget,
};

type Record = dyn FnOnce(DisplayList) -> Pin<Box<dyn Future<Output = DisplayList>>>;
type Inspect = dyn FnOnce(&CapturedFrame);

/// An optional one-shot wgpu startup recording. Draw the same primitives
/// the application will need early; nothing is shown on the window surface.
pub struct ShaderWarmUp {
    size: Size,
    record: Box<Record>,
    inspect: Option<Box<Inspect>>,
}

impl ShaderWarmUp {
    /// Creates a synchronous recorder with Flutter's default 100 × 100
    /// size. Raster submission still uses the normal native wgpu path.
    #[must_use]
    pub fn new(record: impl FnOnce(&mut DisplayList) + 'static) -> Self {
        Self::new_async(move |mut drawing| async move {
            record(&mut drawing);
            drawing
        })
    }

    /// Creates a recorder that can await preparation before returning its
    /// completed offscreen drawing.
    #[must_use]
    pub fn new_async<F>(record: impl FnOnce(DisplayList) -> F + 'static) -> Self
    where
        F: Future<Output = DisplayList> + 'static,
    {
        Self {
            size: Size::new(100., 100.),
            record: Box::new(move |canvas| Box::pin(record(canvas))),
            inspect: None,
        }
    }

    /// Sets the offscreen size; fractional dimensions are rounded up.
    #[must_use]
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Inspects the actual rendered image once. Without this opt-in callback
    /// the warm-up does not allocate a CPU staging buffer or read back pixels.
    #[must_use]
    pub fn on_capture(mut self, inspect: impl FnOnce(&CapturedFrame) + 'static) -> Self {
        self.inspect = Some(Box::new(inspect));
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ShaderWarmUpError {
    #[error(transparent)]
    Renderer(#[from] RendererError),
    #[error("Shader warm-up size must be positive, finite, and within the wgpu device limits.")]
    InvalidSize,
    #[error("Shader warm-up image failed: {0}")]
    Capture(String),
}

impl WgpuRenderer {
    /// Initializes a native window renderer and runs its optional startup
    /// warm-up before returning it to the application's frame loop.
    pub async fn new_with_shader_warm_up(
        target: WindowSurfaceTarget,
        size: PhysicalSize,
        transparency_mode: TransparencyMode,
        background_color: Color,
        warm_up: ShaderWarmUp,
    ) -> Result<Self, ShaderWarmUpError> {
        let mut renderer = Self::new(target, size, transparency_mode, background_color).await?;
        renderer.execute_shader_warm_up(warm_up).await?;
        Ok(renderer)
    }

    /// Initializes a headless renderer with the same real GPU warm-up path.
    pub async fn new_headless_with_shader_warm_up(
        warm_up: ShaderWarmUp,
    ) -> Result<Self, ShaderWarmUpError> {
        let mut renderer = Self::new_headless().await?;
        renderer.execute_shader_warm_up(warm_up).await?;
        Ok(renderer)
    }

    /// Runs a one-shot startup recording using this renderer's actual
    /// shader pipelines, device and queue. The swapchain is not touched.
    pub async fn execute_shader_warm_up(
        &mut self,
        warm_up: ShaderWarmUp,
    ) -> Result<(), ShaderWarmUpError> {
        let limit = self.device.limits().max_texture_dimension_2d as f32;
        let size = warm_up.size;
        if !size.width.is_finite()
            || !size.height.is_finite()
            || size.width <= 0.
            || size.height <= 0.
            || size.width.ceil() > limit
            || size.height.ceil() > limit
        {
            return Err(ShaderWarmUpError::InvalidSize);
        }
        let drawing = (warm_up.record)(DisplayList::new()).await;
        let bounds = Rect::from_origin_size(Offset::ZERO, size);
        let scene = {
            let mut tree = LayerTree::new();
            let root = tree.create_transform(Transform::IDENTITY);
            let picture = tree.create_picture(drawing, bounds);
            tree.set_root(root);
            tree.set_children(root, vec![picture]);
            tree.record_offset_layer_for_image(root, bounds, 1.)
                .ok_or_else(|| {
                    ShaderWarmUpError::Capture("could not record the offscreen scene".into())
                })?
        };
        let image = self
            .submit_layer_image(&scene)
            .map_err(ShaderWarmUpError::Capture)?;
        if let Some(inspect) = warm_up.inspect {
            let evaluated = image
                .read_rgba8_async()
                .await
                .map_err(ShaderWarmUpError::Capture)?;
            inspect(&evaluated);
        }
        Ok(())
    }
}
