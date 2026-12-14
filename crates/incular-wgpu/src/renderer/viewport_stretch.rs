//! Nonlinear, paint-only resampling of a retained local viewport.

use incular_config::Axis;

use super::*;

const VIEWPORT_STRETCH: u32 = 14;

impl WgpuRenderer {
    pub(super) fn lower_viewport_stretch(
        &mut self,
        mut group: LayerGroup<'_>,
        projection: Transform,
        axis: Axis,
        strength: f32,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let LayerGroup {
            layer,
            generation,
            bounds,
            scale,
            parent_clip,
            ..
        } = group;
        if parent_clip == ClipState::Empty {
            return Ok(None);
        }
        let Some(inverse) = projection.inverse() else {
            return Ok(None);
        };
        let target = Placed::new(self.target_origin, self.target_width, self.target_height);
        let target_rect = Rect::from_origin_size(
            self.target_origin,
            Size::new(
                self.target_width as f32 / scale,
                self.target_height as f32 / scale,
            ),
        );
        let Some(visible) = projection
            .try_transform_rect_bbox(bounds)
            .and_then(|projected| projected.intersection(target_rect))
        else {
            return Ok(None);
        };
        let start = visible.origin - self.target_origin;
        let end = start + Offset::new(visible.size.width, visible.size.height);
        let start = [
            (start.x * scale).floor().max(0.) as u32,
            (start.y * scale).floor().max(0.) as u32,
        ];
        let end = [
            ((end.x * scale).ceil() as u32).min(self.target_width),
            ((end.y * scale).ceil() as u32).min(self.target_height),
        ];
        let [width, height] = [
            end[0].saturating_sub(start[0]),
            end[1].saturating_sub(start[1]),
        ];
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let origin =
            self.target_origin + Offset::new(start[0] as f32 / scale, start[1] as f32 / scale);

        // The source viewport is fixed in widget-local coordinates. An
        // ancestor transform or a clip never shrinks its sample domain.
        let parent_origin = std::mem::replace(&mut self.target_origin, Offset::ZERO);
        group.translation = Offset::ZERO;
        let source = self.lower_source_group(group);
        self.target_origin = parent_origin;
        let Some(source) = source? else {
            return Ok(None);
        };

        let device_to_source = Transform::scale(scale)
            .then(Transform::translation(Offset::ZERO - source.origin))
            .then(inverse)
            .then(Transform::translation(origin))
            .then(Transform::scale(scale.recip()))
            .coefficients()
            .map(|value| value as f32);
        let vertical = matches!(axis, Axis::Vertical);
        let mut matrix_bits = [0; 20];
        for (bits, number) in matrix_bits.iter_mut().zip(device_to_source) {
            *bits = number.to_bits();
        }
        let stage_bits = [
            VIEWPORT_STRETCH,
            strength.to_bits(),
            u32::from(vertical),
            source.width,
            source.height,
            0,
            0,
        ];
        if let Some(entry) = self.effect_cache.get_mut(&layer)
            && entry.source_generation == generation
            && entry.width == width
            && entry.height == height
            && entry.scale_factor_bits == scale.to_bits()
            && entry.matrix_bits == matrix_bits
            && entry.stage_bits == stage_bits
            && entry.target.format == self.window_gpu.config.format
            && entry.device_generation == self.device_generation
        {
            entry.last_used_frame = self.counters.frames;
            self.counters.effect_stage_cache_hits += 1;
        } else {
            if let Some(previous) = self.effect_cache.remove(&layer) {
                self.remove_effect_cache_bytes(previous.bytes);
                self.offscreen_target_pool.recycle(previous.target);
            }
            let source = self.offscreen_cache[&layer].target.clone();
            let output = self.take_effect_temp(width, height);
            let mut params = GpuBlurParams {
                source_origin: [0.; 2],
                source_size: [source.width as f32, source.height as f32],
                output_size: [width as f32, height as f32],
                direction: [strength, if vertical { 1. } else { 0. }],
                radius: 0,
                mode: VIEWPORT_STRETCH,
                sampling_mode: 0,
                _padding: 0,
                weights: [0.; BLUR_WEIGHT_SLOTS],
            };
            params.weights[..6].copy_from_slice(&device_to_source);
            let mut passes = self.begin_effect_passes();
            let result = self.record_effect_pass(
                &mut passes,
                &source.color_view,
                &output.color_view,
                &params,
                false,
            );
            self.submit_effect_passes(passes);
            if let Err(error) = result {
                self.recycle_effect_temp(output);
                return Err(error);
            }
            let bind_group = self.create_composite_bind_group(&output, "incular stretch result");
            let bytes = output.bytes();
            self.effect_cache.insert(
                layer,
                EffectCacheEntry {
                    target: output,
                    bind_group,
                    width,
                    height,
                    scale_factor_bits: scale.to_bits(),
                    source_generation: generation,
                    sigma_x_bits: 0,
                    sigma_y_bits: 0,
                    matrix_bits,
                    stage_bits,
                    device_generation: self.device_generation,
                    last_used_frame: self.counters.frames,
                    bytes,
                    downsample_factor: 1,
                    revision: next_texture_revision(),
                    backdrop_signature: None,
                    footprint: None,
                },
            );
            self.add_effect_cache_bytes(bytes);
            self.counters.effect_stage_cache_misses += 1;
            self.counters.effect_stage_rerenders += 1;
        }
        self.counters.effect_chain_compilations += 1;
        Ok(Some(DrawBatch::Filtered {
            clip: parent_clip,
            layer,
            instance: composite_instance(Placed::new(origin, width, height), target, scale, 1.),
        }))
    }
}
