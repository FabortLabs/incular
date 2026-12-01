//! Rasterization and composition of immutable retained layer images.

use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use std::sync::{Arc, Weak};

use incular_painting::LayerImageScene;

pub(super) struct RetainedLayerImage {
    scene: Weak<LayerImageScene>,
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) revision: u64,
    raster: LayerGpuImage,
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

impl WgpuRenderer {
    pub(super) fn prepare_retained_layer_images(
        &mut self,
        commands: &[PaintCommand],
    ) -> Result<(), RendererError> {
        // Prepare before lowering the enclosing pass so the nested capture
        // cannot discard any glyph-page pins of that pass.
        for command in commands {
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
            let raster = self
                .submit_layer_image(image)
                .map_err(RendererError::RetainedLayerImage)?;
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
        )?;
        instance.alpha[0] = self.content_opacity;
        let physical = |logical: f32, pixels: u32| {
            (f64::from(logical) * image.pixel_ratio() / f64::from(pixels)).min(1.) as f32
        };
        instance.uv = [
            0.,
            0.,
            physical(image.logical_size().width, width),
            physical(image.logical_size().height, height),
        ];
        Some(DrawBatch::RetainedLayerImage {
            clip,
            key,
            instance,
        })
    }
}
