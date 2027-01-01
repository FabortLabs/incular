//! Rasterization and composition of immutable retained layer images.

use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use std::sync::{Arc, Weak};

use incular_painting::LayerImageScene;

use crate::pipelines::GpuCompositeInstance;

pub(super) struct RetainedLayerImage {
    scene: Weak<LayerImageScene>,
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) revision: u64,
    pub(super) raster: LayerGpuImage,
}

impl RetainedLayerImage {
    pub(super) fn is_live(&self) -> bool {
        self.scene.strong_count() != 0
    }
}

fn identity(image: &Arc<LayerImageScene>) -> usize {
    // The cache holds a Weak, so this allocation cannot be reused until
    // the entry itself has been released.
    Arc::as_ptr(image) as usize
}

/// Integral raster boundaries for fragments whose pixel centers lie in the
/// original destination. Calculate their UVs from the continuous placement,
/// not the driver's quantized fractional quad vertices.
fn retained_image_axis(
    start: f64,
    extent: f64,
    target: u32,
    source_uv: f32,
) -> Option<(f64, f64, f32, f32)> {
    let end = start + extent;
    if !end.is_finite() || !start.is_finite() || extent == 0. || target == 0 {
        return None;
    }
    let edge = |v: f64| (v - 0.5).ceil().clamp(0., f64::from(target));
    let (low, high) = (edge(start.min(end)), edge(start.max(end)));
    if low >= high {
        return None;
    }
    let uv = |boundary| ((boundary - start) / extent * f64::from(source_uv)) as f32;
    Some((low, high, uv(low), uv(high)))
}

impl WgpuRenderer {
    /// Retained layer-image texture allocations, not caller-owned explicit readbacks.
    pub(super) fn retained_layer_image_usage(&self) -> (u64, u64) {
        (
            self.retained_layer_images.len() as u64,
            self.retained_layer_images
                .values()
                .map(|entry| entry.raster.target.bytes() as u64)
                .sum(),
        )
    }

    pub(super) fn prepare_retained_layer_images(
        &mut self,
        commands: &[PaintCommand],
    ) -> Result<(), RendererError> {
        // Prepare before lowering the enclosing pass so the nested capture
        // cannot discard any glyph-page pins of that pass.
        for command in incular_rendering::expand_pictures(commands) {
            let PaintCommand::LayerImage { image, .. } = command else {
                continue;
            };
            let key = identity(image);
            if self
                .retained_layer_images
                .get(&key)
                .is_some_and(|entry| entry.raster.target.format == self.config.format)
            {
                continue;
            }
            let outer = std::mem::replace(&mut self.preparing_nested, true);
            let result = self.submit_layer_image(image);
            self.preparing_nested = outer;
            let raster = result.map_err(RendererError::RetainedLayerImage)?;
            let bind_group =
                self.create_composite_bind_group(&raster.target, "incular retained layer image");
            self.retained_layer_images.insert(
                key,
                RetainedLayerImage {
                    scene: Arc::downgrade(image),
                    bind_group,
                    revision: next_texture_revision(),
                    raster,
                },
            );
        }
        Ok(())
    }

    pub(super) fn lower_retained_layer_image(
        &self,
        image: &Arc<LayerImageScene>,
        destination: Rect,
        transform: Transform,
        scale: f32,
        clip: ClipState,
    ) -> Option<DrawBatch> {
        if clip == ClipState::Empty || destination.size.width <= 0. || destination.size.height <= 0.
        {
            return None;
        }
        let key = identity(image);
        let image_entry = self.retained_layer_images.get(&key)?;
        let (width, height) = image_entry.raster.physical_size();
        let source_uv = |logical: f32, pixels: u32| {
            (f64::from(logical) * image.pixel_ratio() / f64::from(pixels)).min(1.) as f32
        };
        let u = source_uv(image.logical_size().width, width);
        let v = source_uv(image.logical_size().height, height);
        let [sx, ky, kx, sy, tx, ty] = transform.coefficients();
        let instance = if ky == 0. && kx == 0. {
            let scale = f64::from(scale);
            let pixel_x = (tx + sx * f64::from(destination.origin.x)) * scale;
            let pixel_y = (ty + sy * f64::from(destination.origin.y)) * scale;
            let (left, right, u0, u1) = retained_image_axis(
                pixel_x,
                sx * f64::from(destination.size.width) * scale,
                self.target_width,
                u,
            )?;
            let (top, bottom, v0, v1) = retained_image_axis(
                pixel_y,
                sy * f64::from(destination.size.height) * scale,
                self.target_height,
                v,
            )?;
            let ndc_x = 2. / f64::from(self.target_width);
            let ndc_y = 2. / f64::from(self.target_height);
            GpuCompositeInstance {
                slot: 0,
                rect: [
                    (left * ndc_x - 1.) as f32,
                    (1. - top * ndc_y) as f32,
                    ((right - left) * ndc_x) as f32,
                    (-(bottom - top) * ndc_y) as f32,
                ],
                uv: [u0, v0, u1, v1],
                alpha: self.content_opacity,
                color: [0.; 4],
                options: [0.; 4],
                clip_rect: [0.; 4],
                clip_radii: [0.; 4],
            }
        } else {
            let place = transform
                .then(Transform::translation(destination.origin))
                .then(Transform::scale_non_uniform(
                    destination.size.width * scale / width as f32,
                    destination.size.height * scale / height as f32,
                ));
            let mut instance = projective_composite_instance(
                Placed::new(Offset::ZERO, width, height),
                Placed::new(Offset::ZERO, self.target_width, self.target_height),
                scale,
                incular_core::Matrix4::from_affine(place),
                false,
            )?;
            instance.alpha = self.content_opacity;
            instance.uv = [0., 0., u, v];
            instance
        };
        Some(DrawBatch::RetainedLayerImage {
            clip,
            key: RasterKey::Layer(key),
            instance,
        })
    }
}
