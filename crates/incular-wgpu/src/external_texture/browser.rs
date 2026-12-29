//! Frames the browser holds: its videos, cameras and decoders.

use std::cell::OnceCell;

use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{HtmlCanvasElement, VideoFrame};
use wgpu::ExternalImageSource;

use super::{GpuDevice, GpuTexture, GpuTextureError, TextureAlpha};

impl GpuDevice {
    /// Copies what a video element, a WebCodecs `VideoFrame`, a canvas or an
    /// image of the page shows now. The browser converts YUV frames itself and
    /// stays on the GPU where it can.
    ///
    /// Pass the texture of the last frame as `kept`: it is written again if
    /// it fits, so a video allocates once. The browser may reuse a
    /// `VideoFrame` as soon as this returns: close it then.
    ///
    /// The browser refuses pictures of another site that does not allow
    /// reading them (CORS) with a panic; check for that first.
    ///
    /// # Errors
    ///
    /// The source has no picture yet or one that is too large, the browser
    /// cannot read it, or the device is lost.
    pub fn copy_browser_frame(
        &self,
        source: ExternalImageSource,
        kept: Option<GpuTexture>,
    ) -> Result<GpuTexture, GpuTextureError> {
        let size = wgpu::Extent3d {
            width: source.width(),
            height: source.height(),
            depth_or_array_layers: 1,
        };
        let limit = self.device().limits().max_texture_dimension_2d;
        if ![size.width, size.height]
            .iter()
            .all(|side| (1..=limit).contains(side))
        {
            return Err(GpuTextureError::UnsupportedShape);
        }
        let alpha = match source {
            ExternalImageSource::HTMLVideoElement(_) | ExternalImageSource::VideoFrame(_) => {
                TextureAlpha::Opaque
            }
            _ => TextureAlpha::Premultiplied,
        };
        let source = match source {
            // `wgpu` cannot hand one to WebGL.
            ExternalImageSource::VideoFrame(frame)
                if self.device().adapter_info().backend == wgpu::Backend::Gl =>
            {
                ExternalImageSource::HTMLCanvasElement(painted(&frame, size).map_err(|error| {
                    GpuTextureError::Rejected(format!("the browser cannot draw it: {error:?}"))
                })?)
            }
            source => source,
        };
        let usage = wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = match kept.filter(|old| {
            let texture = old.texture();
            old.gpu() == self
                && texture.size() == size
                && texture.format() == format
                && texture.usage().contains(usage)
        }) {
            Some(texture) => texture,
            None => self.create_texture(&wgpu::TextureDescriptor {
                label: Some("incular browser frame"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })?,
        };
        self.queue().copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo {
                source,
                origin: wgpu::Origin2d::ZERO,
                flip_y: false,
            },
            wgpu::CopyExternalImageDestInfo {
                texture: texture.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                premultiplied_alpha: alpha == TextureAlpha::Premultiplied,
            },
            size,
        );
        Ok(GpuTexture {
            alpha,
            crop: None,
            ..texture
        })
    }
}

/// `frame` drawn on a canvas that every frame of the page shares: it is
/// copied to the GPU before the next one.
fn painted(frame: &VideoFrame, size: wgpu::Extent3d) -> Result<HtmlCanvasElement, JsValue> {
    thread_local! {
        static CANVAS: OnceCell<HtmlCanvasElement> = const { OnceCell::new() };
    }
    let canvas = CANVAS.with(|kept| {
        if let Some(canvas) = kept.get() {
            return Ok(canvas.clone());
        }
        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or("no page")?;
        let canvas: HtmlCanvasElement = document.create_element("canvas")?.unchecked_into();
        Ok::<_, JsValue>(kept.get_or_init(|| canvas).clone())
    })?;
    // Setting a size, even the same one, clears the canvas and is slow.
    if (canvas.width(), canvas.height()) != (size.width, size.height) {
        canvas.set_width(size.width);
        canvas.set_height(size.height);
    }
    let context = canvas.get_context("2d")?.ok_or("no 2D canvas")?;
    // `web-sys` has this overload only with its unstable APIs turned on.
    let draw: js_sys::Function =
        js_sys::Reflect::get(&context, &"drawImage".into())?.unchecked_into();
    let (width, height) = (size.width.into(), size.height.into());
    draw.apply(
        &context,
        &js_sys::Array::of5(frame, &0.into(), &0.into(), &width, &height),
    )?;
    Ok(canvas)
}
