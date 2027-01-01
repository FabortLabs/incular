//! Retained color extrema filters. The source and both passes share the
//! target's device pixel grid; no bilinear interpolation enters the extrema.

use super::*;
use incular_painting::MorphologyOp;

const DILATE: u32 = 10;
const ERODE: u32 = 11;

impl WgpuRenderer {
    pub(super) fn lower_morphology_group(
        &mut self,
        mut group: LayerGroup<'_>,
        op: MorphologyOp,
        radii: [u32; 2],
        projection: Option<Transform>,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let LayerGroup {
            layer,
            scale,
            parent_clip,
            ..
        } = group;
        let parent_rect = Rect::from_origin_size(
            self.target_origin,
            Size::new(
                self.target_width as f32 / scale,
                self.target_height as f32 / scale,
            ),
        );
        let (grid_origin, grid_clip, inverse_projection, source) =
            if let Some(projection) = projection {
                let Some(inverse) = projection.inverse() else {
                    return Ok(None);
                };
                let Some(grid_clip) = inverse.try_transform_rect_bbox(parent_rect) else {
                    return Ok(None);
                };
                let parent_origin = std::mem::replace(&mut self.target_origin, Offset::ZERO);
                group.translation = Offset::ZERO;
                let source = self.lower_source_group(group);
                self.target_origin = parent_origin;
                // Bilinear reconstruction may need one source texel outside
                // the projected target. Keep that border in the filter grid.
                let margin = 1. / scale;
                let clip = Rect::from_origin_size(
                    grid_clip.origin - Offset::new(margin, margin),
                    Size::new(
                        grid_clip.size.width + 2. * margin,
                        grid_clip.size.height + 2. * margin,
                    ),
                );
                (Offset::ZERO, clip, Some(inverse), source?)
            } else {
                // Extrema are evaluated on the target's integer grid. Keep
                // the full sampling reach outside it, but not distant ink
                // that cannot contribute even at the output boundary.
                let [rx, ry] = radii.map(|radius| radius as f32 / scale);
                let required = Rect::from_origin_size(
                    parent_rect.origin - Offset::new(rx, ry),
                    Size::new(
                        parent_rect.size.width + 2. * rx,
                        parent_rect.size.height + 2. * ry,
                    ),
                );
                let Some(bounds) = group.bounds.intersection(required) else {
                    return Ok(None);
                };
                let scan = crate::compound_aa::CompoundStrokeSource::from_commands(
                    group.commands,
                    Transform::translation(self.target_origin + group.translation),
                    scale,
                );
                let bounds = match &scan {
                    Some(scan) => {
                        let Some(bounds) = bounds.intersection(scan.bounds) else {
                            return Ok(None);
                        };
                        bounds
                    }
                    None => bounds,
                };
                group.bounds = bounds;
                (
                    self.target_origin,
                    parent_rect,
                    None,
                    self.lower_source_group_with_scan(group, scan.as_ref(), false)?,
                )
            };
        let Some(source) = source else {
            return Ok(None);
        };
        // The input may still extend beyond the target: neighbouring samples
        // there contribute to visible edge pixels.
        let input = pixel_origin(source.origin, grid_origin, scale);
        let source_size = [source.width, source.height];
        let reach = radii.map(|r| i64::from(r) * if op == MorphologyOp::Dilate { 1 } else { -1 });
        let target_end = [i64::from(self.target_width), i64::from(self.target_height)];
        let (clip_start, clip_end) = if projection.is_some() {
            pixel_bounds(grid_clip, grid_origin, scale)
        } else {
            ([0; 2], target_end)
        };
        let start = std::array::from_fn::<_, 2, _>(|i| {
            input[i].saturating_sub(reach[i]).max(clip_start[i])
        });
        let end = std::array::from_fn::<_, 2, _>(|i| {
            input[i]
                .saturating_add(i64::from(source_size[i]) + reach[i])
                .min(clip_end[i])
        });
        if (0..2).any(|i| end[i] <= start[i]) {
            return Ok(None);
        }
        let [filter_width, filter_height] =
            std::array::from_fn(|i| end[i].saturating_sub(start[i]));
        let limit = self.device.limits().max_texture_dimension_2d;
        if filter_width > i64::from(limit) || filter_height > i64::from(limit) {
            return Err(RendererError::OffscreenTargetTooLarge {
                width: u32::try_from(filter_width).unwrap_or(u32::MAX),
                height: u32::try_from(filter_height).unwrap_or(u32::MAX),
                limit,
            });
        }
        let (filter_width, filter_height) = (filter_width as u32, filter_height as u32);
        let filter_origin = grid_origin + pixel_offset(start, scale);
        let (output_origin, width, height, sampling) = if let (Some(projection), Some(inverse)) =
            (projection, inverse_projection)
        {
            let filtered = Rect::from_origin_size(
                filter_origin,
                Size::new(filter_width as f32 / scale, filter_height as f32 / scale),
            );
            let Some(visible) = projection
                .try_transform_rect_bbox(filtered)
                .and_then(|r| r.intersection(parent_rect))
            else {
                return Ok(None);
            };
            let (projected_start, projected_end) = pixel_bounds(visible, self.target_origin, scale);
            let projected_start = projected_start.map(|p| p.max(0));
            let projected_end =
                std::array::from_fn::<_, 2, _>(|i| projected_end[i].min(target_end[i]));
            let origin = self.target_origin + pixel_offset(projected_start, scale);
            let sampling = Transform::scale(scale)
                .then(Transform::translation(Offset::ZERO - filter_origin))
                .then(inverse)
                .then(Transform::translation(origin))
                .then(Transform::scale(1. / scale));
            (
                origin,
                (projected_end[0] - projected_start[0]) as u32,
                (projected_end[1] - projected_start[1]) as u32,
                Some(sampling),
            )
        } else {
            (filter_origin, filter_width, filter_height, None)
        };
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let relative = std::array::from_fn::<_, 2, _>(|i| start[i].saturating_sub(input[i]));
        let mode = match op {
            MorphologyOp::Dilate => DILATE,
            MorphologyOp::Erode => ERODE,
        };
        let mut matrix_bits = [0; 20];
        for i in 0..2 {
            matrix_bits[i] = (relative[i] as f32).to_bits();
        }
        matrix_bits[2] = filter_width;
        matrix_bits[3] = filter_height;
        if let Some(sampling) = sampling {
            for (bits, value) in matrix_bits[4..].iter_mut().zip(sampling.coefficients()) {
                *bits = (value as f32).to_bits();
            }
        }
        let stage_bits = [
            mode,
            radii[0],
            radii[1],
            source.width,
            source.height,
            u32::from(sampling.is_some()),
            0,
        ];
        let source_revision = self.offscreen_cache[&layer].revision;
        if let Some(entry) = self.effect_cache.get_mut(&layer)
            && entry.source_generation == source_revision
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
            let filtered = self.render_morphology_texture(
                &source_target,
                (filter_width, filter_height),
                relative.map(|v| -(v as f32)),
                radii,
                op,
            )?;
            let target = if let Some(sampling) = sampling {
                let target = self.take_effect_temp(width, height);
                let sampled = self.sample_matrix_target(
                    &filtered,
                    &target,
                    sampling,
                    incular_painting::ImageSampling::Linear,
                );
                self.recycle_effect_temp(filtered);
                sampled?;
                target
            } else {
                filtered
            };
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
                    source_generation: source_revision,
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
            instance: composite_instance(
                Placed::new(output_origin, width, height),
                Placed::new(self.target_origin, self.target_width, self.target_height),
                scale,
                1.,
            ),
        }))
    }
    pub(super) fn render_backdrop_morphology(
        &mut self,
        source: &OffscreenTarget,
        extent: (u32, u32),
        source_origin: [f32; 2],
        filter: incular_painting::Morphology,
        device_from_local: Transform,
    ) -> Result<OffscreenTarget, RendererError> {
        let (stage, projection) = filter.raster_space(device_from_local);
        let reach = filter.mapped_radii(stage);
        let radii = [reach.x.round() as u32, reach.y.round() as u32];
        let Some((projection, inverse)) = projection.and_then(|p| Some((p, p.inverse()?))) else {
            return self.render_morphology_texture(source, extent, source_origin, radii, filter.op);
        };
        if radii == [0; 2] {
            return self.render_morphology_texture(source, extent, source_origin, radii, filter.op);
        }
        // Unlike a subtree, earlier backdrop pixels have already been
        // rendered in target space. Map them to the axis-aligned filter
        // grid before running the extrema, then return to the target grid.
        let bounds =
            Rect::from_origin_size(Offset::ZERO, Size::new(extent.0 as f32, extent.1 as f32));
        let Some(grid_bounds) = inverse.try_transform_rect_bbox(bounds) else {
            return Err(RendererError::UnsupportedBackdropFilter);
        };
        let (start, end) = pixel_bounds(grid_bounds, Offset::ZERO, 1.);
        let origin = pixel_offset(start.map(|v| v.saturating_sub(1)), 1.);
        let [width, height] = std::array::from_fn(|i| {
            u32::try_from(end[i].saturating_sub(start[i]).saturating_add(2)).unwrap_or(u32::MAX)
        });
        let limit = self.device.limits().max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(RendererError::OffscreenTargetTooLarge {
                width,
                height,
                limit,
            });
        }
        let input_mapping =
            Transform::translation(Offset::new(-source_origin[0], -source_origin[1]))
                .then(projection)
                .then(Transform::translation(origin));
        let quality = incular_painting::ImageSampling::Linear;
        let input = self.take_effect_temp(width, height);
        let sampled = self.sample_matrix_target(source, &input, input_mapping, quality);
        if let Err(error) = sampled {
            self.recycle_effect_temp(input);
            return Err(error);
        }
        let filtered =
            self.render_morphology_texture(&input, (width, height), [0.; 2], radii, filter.op);
        self.recycle_effect_temp(input);
        let filtered = filtered?;
        let output = self.take_effect_temp(extent.0, extent.1);
        let output_mapping = Transform::translation(Offset::ZERO - origin).then(inverse);
        let sampled = self.sample_matrix_target(&filtered, &output, output_mapping, quality);
        self.recycle_effect_temp(filtered);
        if let Err(error) = sampled {
            self.recycle_effect_temp(output);
            return Err(error);
        }
        Ok(output)
    }

    /// Filters a positioned premultiplied source into a device-aligned
    /// destination grid. Both backdrop and subtree effects use these passes.
    pub(super) fn render_morphology_texture(
        &mut self,
        source_target: &OffscreenTarget,
        extent: (u32, u32),
        source_origin: [f32; 2],
        radii: [u32; 2],
        op: MorphologyOp,
    ) -> Result<OffscreenTarget, RendererError> {
        let (filter_width, filter_height) = extent;
        let mode = match op {
            MorphologyOp::Dilate => DILATE,
            MorphologyOp::Erode => ERODE,
        };
        let filtered = self.take_effect_temp(filter_width, filter_height);
        let mut passes = self.begin_effect_passes();
        let mut intermediate = None;
        let [dx, dy] = source_origin;
        let result = if radii[0] != 0 && radii[1] != 0 {
            let first = self.take_effect_temp(filter_width, source_target.height);
            self.counters.morphology_horizontal_texels +=
                u64::from(filter_width) * u64::from(source_target.height);
            self.counters.morphology_vertical_texels +=
                u64::from(filter_width) * u64::from(filter_height);
            let result = self
                .record_effect_pass(
                    &mut passes,
                    &source_target.color_view,
                    &first.color_view,
                    &morphology_params(source_target, [dx, 0.], 0, radii[0], mode),
                    false,
                )
                .and_then(|()| {
                    self.record_effect_pass(
                        &mut passes,
                        &first.color_view,
                        &filtered.color_view,
                        &morphology_params(&first, [0., dy], 1, radii[1], mode),
                        false,
                    )
                });
            intermediate = Some(first);
            result
        } else {
            let axis = usize::from(radii[0] == 0);
            let texels = u64::from(filter_width) * u64::from(filter_height);
            if axis == 0 {
                self.counters.morphology_horizontal_texels += texels;
            } else {
                self.counters.morphology_vertical_texels += texels;
            }
            self.record_effect_pass(
                &mut passes,
                &source_target.color_view,
                &filtered.color_view,
                &morphology_params(source_target, [dx, dy], axis, radii[axis], mode),
                false,
            )
        };
        self.submit_effect_passes(passes);
        if let Some(first) = intermediate {
            self.recycle_effect_temp(first);
        }
        if let Err(error) = result {
            self.recycle_effect_temp(filtered);
            return Err(error);
        }
        Ok(filtered)
    }
}

fn pixel_offset(p: [i64; 2], scale: f32) -> Offset {
    Offset::new(p[0] as f32 / scale, p[1] as f32 / scale)
}

fn pixel_origin(point: Offset, origin: Offset, scale: f32) -> [i64; 2] {
    let p = point - origin;
    [(p.x * scale).round() as i64, (p.y * scale).round() as i64]
}

fn pixel_bounds(bounds: Rect, origin: Offset, scale: f32) -> ([i64; 2], [i64; 2]) {
    let p = bounds.origin - origin;
    let p = Offset::new(p.x * scale, p.y * scale);
    (
        [p.x.floor() as i64, p.y.floor() as i64],
        [
            (p.x + bounds.size.width * scale).ceil() as i64,
            (p.y + bounds.size.height * scale).ceil() as i64,
        ],
    )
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
