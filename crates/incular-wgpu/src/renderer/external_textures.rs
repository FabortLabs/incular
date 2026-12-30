//! Draws of textures their producers keep on the GPU. They take the image
//! pipelines, so clips, transforms, opacity and filters apply as to images.

use incular_painting::ColorFilter;
use incular_platform::PhysicalSize;
use incular_rendering::ExternalTextureFrame;

use super::*;

/// Where a command draws.
#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub(super) transform: Transform,
    pub(super) scale: f32,
    pub(super) clip: ClipState,
}

impl WgpuRenderer {
    pub(super) fn lower_external_texture(
        &mut self,
        frame: &ExternalTextureFrame,
        destination: Rect,
        sampling: ImageSampling,
        Placement {
            transform,
            scale,
            clip,
        }: Placement,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<(), RendererError> {
        let instance = image_instance(
            destination,
            [0., 0., 1., 1.],
            self.target_width as f32,
            self.target_height as f32,
            scale,
            transform,
        );
        let limit = self.device.limits().max_texture_dimension_2d as f32;
        let [width, height] = instance.device_size();
        // Also false for NaN.
        if !(width > 0. && height > 0.) {
            return Ok(());
        }
        let pixels = |length: f32| length.round().clamp(1., limit) as u32;
        let size = PhysicalSize::new(pixels(width), pixels(height));
        let Some(drawn) = crate::external_texture::resolve(frame, &self.shared.inner.gpu, size)?
        else {
            return Ok(());
        };
        let texture = drawn.texture;
        // The texture has one level, so every linear quality is the same.
        let sampling = match sampling {
            ImageSampling::Nearest | ImageSampling::MatrixCubic => sampling,
            ImageSampling::Linear
            | ImageSampling::LinearClamped
            | ImageSampling::LinearPrecise
            | ImageSampling::LinearMipmap => ImageSampling::Linear,
        };
        let filter_params = self.image_filter_params(None);
        let opacity = if filter_params.is_some() {
            self.image_paint_opacity
        } else {
            self.content_opacity * self.image_paint_opacity
        };
        let mut instance = instance
            .with_opacity(opacity)
            .with_source_clamp(texture.crop().is_some())
            .with_image_sampling(sampling, 0.)
            .with_texture_code(texture.shader_code());
        if let Some(uv) = texture.crop() {
            instance.uv = uv;
        }
        // A filter carries the enclosing opacity in its parameters.
        let reach = if filter_params.is_some() {
            SlotReach::FIXED
        } else {
            SlotReach::ANY
        };
        instance.set_slot(self.placed_draw(reach, transform, slots::Guards::default()));
        append_image(
            batches,
            clip,
            drawn.content,
            sampling,
            instance,
            filter_params,
            || {
                let Some(params) = filter_params else {
                    return Some(ImageBinding::External(texture));
                };
                let sampler = self.image_samplers.get(&sampling)?;
                let yuv = texture.is_yuv();
                let binding = if yuv {
                    texture.filtered_yuv_bind_group(sampler, &params.paint)
                } else {
                    self.source_filter_bind_group_bytes(
                        texture.view(),
                        sampler,
                        bytemuck::bytes_of(&params),
                    )
                };
                Some(ImageBinding::Filtered(Arc::new(ImagePaintFilter {
                    yuv,
                    params,
                    binding,
                })))
            },
        );
        Ok(())
    }

    /// Parameters of the filtered image pipeline, when a paint's color filter
    /// or an atlas `tint` (blend mode code and color) asks for it.
    pub(super) fn image_filter_params(
        &self,
        tint: Option<(u32, [f32; 4])>,
    ) -> Option<GpuImageColorParams> {
        if tint.is_none() && self.image_paint_filter.is_none() {
            return None;
        }
        let filter = self
            .image_paint_filter
            .unwrap_or_else(ColorFilter::identity);
        let ([stage, mode], color) = filter.stage().encoded();
        let (atlas_mode, atlas_color) = tint.unwrap_or((0, [0.; 4]));
        Some(GpuImageColorParams {
            paint: GpuColorMatrixParams {
                matrix: filter.to_matrix(),
                stage: [stage, mode, self.content_opacity.to_bits(), atlas_mode],
                color,
            },
            atlas_color,
        })
    }
}
