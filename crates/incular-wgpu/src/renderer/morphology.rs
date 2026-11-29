//! Retained color extrema filters. The source and both passes share the
//! target's device pixel grid; no bilinear interpolation enters the extrema.

use super::*;
use incular_painting::MorphologyOp;

const DILATE: u32 = 10;
const ERODE: u32 = 11;

impl WgpuRenderer {
    pub(super) fn lower_morphology_group(
        &mut self,
        group: LayerGroup<'_>,
        op: MorphologyOp,
        radii: [u32; 2],
    ) -> Result<Option<DrawBatch>, RendererError> {
        let LayerGroup {
            layer,
            generation,
            scale,
            parent_clip,
            ..
        } = group;
        let Some(source) = self.lower_source_group(group)? else {
            return Ok(None);
        };
        // The output cannot contribute outside the current target. Keep the
        // unclipped retained source so pixels just outside the target still
        // enter the kernel of visible edge pixels.
        let input = [
            ((source.origin.x - self.target_origin.x) * scale).round() as i64,
            ((source.origin.y - self.target_origin.y) * scale).round() as i64,
        ];
        let source_size = [source.width, source.height];
        let target_size = [self.target_width, self.target_height];
        let reach = radii.map(|r| i64::from(r) * if op == MorphologyOp::Dilate { 1 } else { -1 });
        let start = std::array::from_fn::<_, 2, _>(|i| input[i].saturating_sub(reach[i]).max(0));
        let end = std::array::from_fn::<_, 2, _>(|i| {
            input[i]
                .saturating_add(i64::from(source_size[i]) + reach[i])
                .min(i64::from(target_size[i]))
        });
        if (0..2).any(|i| end[i] <= start[i]) {
            return Ok(None);
        }
        let [width, height] = std::array::from_fn(|i| (end[i] - start[i]) as u32);
        let relative = std::array::from_fn::<_, 2, _>(|i| start[i].saturating_sub(input[i]));
        let mode = match op {
            MorphologyOp::Dilate => DILATE,
            MorphologyOp::Erode => ERODE,
        };
        let mut matrix_bits = [0; 20];
        for i in 0..2 {
            // Offscreen textures are device-limited, so off-image kernel
            // taps can be excluded in the shader without unbounded loops.
            matrix_bits[i] = (relative[i] as f32).to_bits();
        }
        let stage_bits = [mode, radii[0], radii[1], source.width, source.height, 0];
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
            let source_target = self.offscreen_cache[&layer].target.clone();
            let target = self.take_effect_temp(width, height);
            let mut passes = self.begin_effect_passes("incular morphology passes");
            let mut intermediate = None;
            let [dx, dy] = relative.map(|v| -(v as f32));
            let result = if radii[0] != 0 && radii[1] != 0 {
                let first = self.take_effect_temp(width, source.height);
                let result = self
                    .record_effect_pass(
                        &mut passes,
                        &source_target.color_view,
                        &first.color_view,
                        &morphology_params(&source_target, [dx, 0.], 0, radii[0], mode),
                        false,
                    )
                    .and_then(|()| {
                        self.record_effect_pass(
                            &mut passes,
                            &first.color_view,
                            &target.color_view,
                            &morphology_params(&first, [0., dy], 1, radii[1], mode),
                            false,
                        )
                    });
                intermediate = Some(first);
                result
            } else {
                let axis = usize::from(radii[0] == 0);
                self.record_effect_pass(
                    &mut passes,
                    &source_target.color_view,
                    &target.color_view,
                    &morphology_params(&source_target, [dx, dy], axis, radii[axis], mode),
                    false,
                )
            };
            self.submit_effect_passes(passes);
            if let Some(first) = intermediate {
                self.recycle_effect_temp(first);
            }
            result?;
            let bind_group = self.create_composite_bind_group(&target, "incular morphology result");
            let bytes = target.bytes();
            self.effect_cache.insert(
                layer,
                EffectCacheEntry {
                    target,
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
                },
            );
            self.add_effect_cache_bytes(bytes);
            self.counters.effect_stage_cache_misses += 1;
            self.counters.effect_stage_rerenders += 1;
        }

        let origin =
            self.target_origin + Offset::new(start[0] as f32 / scale, start[1] as f32 / scale);
        self.counters.effect_chain_compilations += 1;
        Ok(Some(DrawBatch::Filtered {
            clip: parent_clip,
            layer,
            instance: composite_instance(
                Placed::new(origin, width, height),
                Placed::new(self.target_origin, self.target_width, self.target_height),
                scale,
                1.,
            ),
        }))
    }
}

fn morphology_params(
    source: &OffscreenTarget,
    source_origin: [f32; 2],
    axis: usize,
    radius: u32,
    mode: u32,
) -> GpuBlurParams {
    let mut direction = [0.; 2];
    direction[axis] = 1.;
    GpuBlurParams {
        source_origin,
        source_size: [source.width as f32, source.height as f32],
        output_size: [0.; 2], // This pass reads builtin device pixel coordinates.
        direction,
        radius,
        mode,
        sampling_mode: 0,
        _padding: 0,
        weights: [0.; BLUR_WEIGHT_SLOTS],
    }
}
