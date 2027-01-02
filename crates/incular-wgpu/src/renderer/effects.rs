use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

const EXACT_COVERAGE_MODE: u32 = 12;
// Stay within the practical two-pass, full-resolution tap budget. Larger
// effects keep their existing resolution selection and bilinear tap pairing.
const MAX_EXACT_COVERAGE_SIGMA: f32 = 12.;

/// A single solid card's alpha is independent of RGB. Keep the original
/// source for the face, but reuse the blurred mask across recolors. Match
/// the *rasterized* placement (including subpixels) and the blur's source
/// rectangle. Scale, sigma, target extent, mode and device are still checked
/// by the regular blur key. Reject clips, multiple paints and other effects.
fn card_mask(
    commands: &[PaintCommand],
    local: Offset,
    source: CachedSource,
    source_origin: [f32; 2],
) -> Option<[u32; 20]> {
    let mut commands = incular_rendering::expand_pictures(commands);
    let mut transform = Transform::translation(local);
    let mut depth = 0;
    let mut command = commands.next()?;
    while let PaintCommand::PushTransform { transform: step } = command {
        if depth == 4 || !step.is_translation() {
            return None;
        }
        transform = transform.then(*step);
        depth += 1;
        command = commands.next()?;
    }
    let (kind, rect, radii, alpha) = match command {
        PaintCommand::Rect { rect, color } | PaintCommand::CanvasRect { rect, color } => {
            (1, *rect, incular_rendering::CornerRadii::ZERO, color.alpha)
        }
        PaintCommand::RRect {
            rrect,
            brush: Brush::Solid(color),
        } => (2, rrect.rect, rrect.radii, color.alpha),
        _ => return None,
    };
    for _ in 0..depth {
        if !matches!(commands.next(), Some(PaintCommand::PopTransform)) {
            return None;
        }
    }
    if commands.next().is_some() {
        return None;
    }
    let [_, _, _, _, x, y] = transform.coefficients();
    let mut bits = [0; 20];
    // A nonzero kind distinguishes these keys from ordinary coverage.
    bits[..4].copy_from_slice(&[kind, u32::from(alpha), source.width, source.height]);
    bits[4..8].copy_from_slice(&bytemuck::cast::<[f64; 2], [u32; 4]>([x, y]));
    bits[8..10].copy_from_slice(&source_origin.map(f32::to_bits));
    bits[10..18].copy_from_slice(
        &[
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left,
        ]
        .map(f32::to_bits),
    );
    Some(bits)
}

impl WgpuRenderer {
    pub(super) fn create_offscreen_target(
        &mut self,
        width: u32,
        height: u32,
        label: &'static str,
    ) -> OffscreenTarget {
        let target = create_scene_target(&self.device, self.config.format, width, height, label);
        self.counters.offscreen_color_texture_creations += 1;
        target
    }

    /// The clip stencil for an offscreen pass of `width` x `height` over
    /// `batches`, or none when the pass draws no clip masks.
    pub(super) fn offscreen_stencil(
        &mut self,
        width: u32,
        height: u32,
        batches: BatchSpan<'_>,
    ) -> Option<StencilPass> {
        if !span_needs_stencil(batches) {
            return None;
        }
        let (view, created) =
            self.offscreen_stencils
                .view(&self.device, width, height, self.counters.frames);
        if created {
            self.counters.offscreen_stencil_texture_creations += 1;
        }
        Some(StencilPass::transient(view, [width, height]))
    }

    pub(super) fn create_composite_bind_group(
        &self,
        target: &OffscreenTarget,
        label: &'static str,
    ) -> wgpu::BindGroup {
        target.color_view.composite_group(|| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.composite_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&target.color_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.composite_sampler),
                    },
                ],
            })
        })
    }

    pub(super) fn render_cached_batches(
        &mut self,
        batches: &[DrawBatch],
        scale: f32,
        width: u32,
        height: u32,
        layer: incular_painting::LayerId,
    ) -> Result<(), RendererError> {
        if batches.iter().any(batch_reads_destination) {
            // Nested destination reads use the same composition graph as the
            // presentation path. No texture is sampled while it is being
            // rendered: a blend reads its backdrop from a copy in the alternate.
            let Some(output) = self
                .offscreen_cache
                .get(&layer)
                .map(|entry| entry.target.clone())
            else {
                return Ok(());
            };
            // The group target itself is the first target of the composition:
            // backdrops copy what they read out of it, so a group with
            // backdrops alone renders in place with no other texture. Only
            // a blend that samples the destination takes an alternate from
            // the pool.
            let mut targets = DestinationTargets {
                first: output,
                second: None,
                width,
                height,
                last_used_frame: self.counters.frames,
            };
            let rendered = self.render_destination_batches(
                batches,
                scale,
                width,
                height,
                &mut targets,
                wgpu::Color::TRANSPARENT,
            );
            if let Some(second) = targets.second.take() {
                self.offscreen_target_pool.recycle(second);
            }
            let (_, _, passes) = rendered?;
            self.counters.offscreen_render_passes += u64::from(passes);
            return Ok(());
        }
        let rectangles = count_rectangles(batches);
        let images = count_images(batches);
        let rounded = count_rounded(batches);
        let paths = count_paths(batches);
        let composites = count_composites(batches);
        self.ensure_rectangle_capacity(rectangles);
        self.ensure_image_capacity(images);
        self.ensure_composite_capacity(composites);
        if rounded > self.rounded_rect_instance_capacity {
            self.rounded_rect_instance_capacity = rounded.next_power_of_two();
            self.rounded_rect_instances =
                create_rrect_buffer(&self.device, self.rounded_rect_instance_capacity);
        }
        if paths > self.path_instance_capacity {
            self.path_instance_capacity = paths.next_power_of_two();
            self.path_instances =
                create_path_instance_buffer(&self.device, self.path_instance_capacity);
        }
        let bases = self.upload_instance_data(batches.into(), scale, width, height);
        self.prepare_image_bind_groups(batches.into());
        let Some(entry) = self.offscreen_cache.get(&layer) else {
            return Ok(());
        };
        let color_view = entry.target.color_view.clone();
        let (target_width, target_height) = (entry.target.width, entry.target.height);
        let stencil_view = self.offscreen_stencil(target_width, target_height, batches.into());
        let mut encoder = self.command_encoder();
        self.encode_batches(
            &mut encoder,
            &color_view,
            stencil_view.as_ref(),
            batches.into(),
            width,
            height,
            scale,
            wgpu::Color::TRANSPARENT,
            None,
            false,
            bases,
        )?;
        self.submit(encoder);
        self.counters.offscreen_render_passes += 1;
        Ok(())
    }

    /// Renders batches without destination reads into `target`, cleared to
    /// transparent first. Used for effect inputs that are not a layer's
    /// retained group, such as a shader-mask fill.
    pub(super) fn render_batches_into(
        &mut self,
        batches: &[DrawBatch],
        scale: f32,
        width: u32,
        height: u32,
        target: &OffscreenTarget,
    ) -> Result<(), RendererError> {
        debug_assert!(!batches.iter().any(batch_reads_destination));
        self.ensure_rectangle_capacity(count_rectangles(batches));
        self.ensure_image_capacity(count_images(batches));
        self.ensure_composite_capacity(count_composites(batches));
        let rounded = count_rounded(batches);
        if rounded > self.rounded_rect_instance_capacity {
            self.rounded_rect_instance_capacity = rounded.next_power_of_two();
            self.rounded_rect_instances =
                create_rrect_buffer(&self.device, self.rounded_rect_instance_capacity);
        }
        let paths = count_paths(batches);
        if paths > self.path_instance_capacity {
            self.path_instance_capacity = paths.next_power_of_two();
            self.path_instances =
                create_path_instance_buffer(&self.device, self.path_instance_capacity);
        }
        let bases = self.upload_instance_data(batches.into(), scale, width, height);
        self.prepare_image_bind_groups(batches.into());
        let stencil_view = self.offscreen_stencil(target.width, target.height, batches.into());
        let mut encoder = self.command_encoder();
        self.encode_batches(
            &mut encoder,
            &target.color_view,
            stencil_view.as_ref(),
            batches.into(),
            width,
            height,
            scale,
            wgpu::Color::TRANSPARENT,
            None,
            false,
            bases,
        )?;
        self.submit(encoder);
        self.counters.offscreen_render_passes += 1;
        Ok(())
    }

    pub(super) fn lower_blur_group(
        &mut self,
        mut group: LayerGroup<'_>,
        blur: GaussianBlur,
        profile: BlurProfile,
        tile_mode: incular_painting::TileMode,
        sample_bounds: Option<&incular_painting::BlurSampleBounds>,
        placement: Option<Transform>,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let placed = placement
            .map(|transform| PlacedGaussian::for_placement(blur, transform))
            .unwrap_or(PlacedGaussian { blur, axes: None });
        let blur = placed.blur;
        let LayerGroup {
            scale,
            layer,
            parent_clip,
            ..
        } = group;
        let exact_windows = if profile == BlurProfile::CoverageMask
            && sample_bounds.is_none()
            && placed.axes.is_none()
            && tile_mode == incular_painting::TileMode::Decal
            && matches!(
                self.config.format,
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            ) {
            exact_coverage_windows(blur, scale)
        } else {
            None
        };
        let scan = exact_windows.and_then(|_| {
            crate::compound_aa::CompoundStrokeSource::from_commands(
                group.commands,
                Transform::translation(self.target_origin + group.translation),
                scale,
            )
        });
        if let Some(scan) = &scan {
            let target = Rect::from_origin_size(
                self.target_origin,
                Size::new(
                    self.target_width as f32 / scale,
                    self.target_height as f32 / scale,
                ),
            );
            // Preserve the raster clip at the conservative input request,
            // which can be one texel wider than the nonzero box support.
            let requested = blur_bounds(target, blur.sigma_x, blur.sigma_y);
            let Some(bounds) = group
                .bounds
                .intersection(scan.bounds)
                .and_then(|bounds| bounds.intersection(requested))
            else {
                return Ok(None);
            };
            group.bounds = bounds;
        }
        // Impeller rasterizes a bounded blur's input in source space.
        let preserve_snapshot_origin = sample_bounds.is_some()
            && placed.axes.is_none()
            && choose_blur_downsample_factor(bounded_blur_sigma(normalize_sigma(
                blur.sigma_x.max(blur.sigma_y) * scale,
            ))) <= MAX_BOUNDED_FOUR_TAP_FACTOR
            && (group.bounds.size.width * scale).fract() == 0.
            && (group.bounds.size.height * scale).fract() == 0.;
        let Some(source) =
            self.lower_source_group_with_scan(group, scan.as_ref(), preserve_snapshot_origin)?
        else {
            return Ok(None);
        };
        let Some(effect) = self.render_blur(
            scale,
            layer,
            group.bounds,
            GaussianBlur::new(blur.sigma_x, blur.sigma_y),
            source,
            None,
            profile,
            tile_mode,
            sample_bounds,
            exact_windows.filter(|_| scan.is_some()),
            placed.axes,
        )?
        else {
            return Ok(None);
        };
        self.counters.effect_chain_compilations += 1;
        let active_origin = self.target_origin;
        // Present the saved image-filter layer on the nearest device pixel.
        let origin = if preserve_snapshot_origin {
            let round = |x: f32, start: f32| start + ((x - start) * scale + 0.5).floor() / scale;
            Offset::new(
                round(effect.origin.x, active_origin.x),
                round(effect.origin.y, active_origin.y),
            )
        } else {
            effect.origin
        };
        let instance = composite_instance(
            Placed::new(origin, effect.width, effect.height),
            Placed::new(active_origin, self.target_width, self.target_height),
            scale,
            1.,
        );
        Ok(Some(DrawBatch::Filtered {
            clip: parent_clip,
            layer,
            instance,
        }))
    }

    pub(super) fn lower_color_filter_group(
        &mut self,
        group: LayerGroup<'_>,
        filter: ColorFilter,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let LayerGroup {
            scale,
            layer,
            parent_clip,
            ..
        } = group;
        let Some(source) = self.lower_source_group_with_transparency(
            group,
            None,
            false,
            filter.apply([0.; 4])[3] > 0.,
        )?
        else {
            return Ok(None);
        };
        let Some(effect) =
            self.render_color_filter_from_source(scale, layer, filter, source, 1.)?
        else {
            return Ok(None);
        };
        self.counters.effect_chain_compilations += 1;
        let parent = Placed::new(self.target_origin, self.target_width, self.target_height);
        let target = Placed::new(effect.origin, effect.width, effect.height);
        let mut instance = composite_instance(target, parent, scale, 1.);
        // Filtered transparent black can itself have color/alpha. Extend
        // just the composite, not the cached source or matrix textures, to
        // the enclosing clip. The shader substitutes the constant matte
        // outside the source texture instead of sampling its clamped edge.
        let [r, g, b, a] = filter.apply([0.; 4]);
        if a > 0. {
            let Some(visible) =
                clip_device_region(parent_clip, scale, self.target_width, self.target_height)
            else {
                return Ok(None);
            };
            let source_x = ((effect.origin.x - self.target_origin.x) * scale).round();
            let source_y = ((effect.origin.y - self.target_origin.y) * scale).round();
            let x = visible.x as f32;
            let y = visible.y as f32;
            let width = effect.width as f32;
            let height = effect.height as f32;
            let visible_target = Placed::new(
                self.target_origin + Offset::new(x / scale, y / scale),
                visible.width,
                visible.height,
            );
            instance = composite_instance(visible_target, parent, scale, 1.);
            instance.uv = [
                (x - source_x) / width,
                (y - source_y) / height,
                (x + visible.width as f32 - source_x) / width,
                (y + visible.height as f32 - source_y) / height,
            ];
            instance.options[0] = 2.;
            instance.color = [r * a, g * a, b * a, a];
        }
        Ok(Some(DrawBatch::Filtered {
            clip: parent_clip,
            layer,
            instance,
        }))
    }

    pub(super) fn lower_blend_group(
        &mut self,
        group: LayerGroup<'_>,
        mode: BlendMode,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let LayerGroup {
            scale,
            layer,
            parent_clip,
            ..
        } = group;
        if parent_clip == ClipState::Empty {
            return Ok(None);
        }
        let Some(source) = self.lower_source_group(group)? else {
            return Ok(None);
        };
        self.counters.effect_chain_compilations += 1;
        Ok(Some(DrawBatch::Blend {
            clip: parent_clip,
            layer,
            source: BlendSource::Group,
            mode,
            instance: blend_instance(
                Placed::new(source.origin, source.width, source.height),
                Placed::new(self.target_origin, self.target_width, self.target_height),
                scale,
                mode,
            ),
        }))
    }

    pub(super) fn render_color_filter_from_source(
        &mut self,
        scale: f32,
        layer: incular_painting::LayerId,
        filter: ColorFilter,
        source: CachedSource,
        source_opacity: f32,
    ) -> Result<Option<CachedEffect>, RendererError> {
        let frame = self.counters.frames;
        let matrix_bits = filter.to_matrix().map(f32::to_bits);
        let footprint = self.offscreen_cache[&layer].footprint.clone();
        // A cache eviction or a shifted raster origin can repaint the
        // source without changing the scene's logical generation.
        let generation = self.offscreen_cache[&layer].revision;
        let compatible = self.effect_cache.get(&layer).is_some_and(|entry| {
            entry.backdrop_signature.is_none()
                && entry.width == source.width
                && entry.height == source.height
                && entry.scale_factor_bits == scale.to_bits()
                && entry.matrix_bits == matrix_bits
                && entry.stage_bits == stage_bits(filter, source_opacity)
                && entry.sigma_x_bits == 0
                && entry.sigma_y_bits == 0
                && entry.target.format == self.window_gpu.config.format
                && entry.device_generation == self.device_generation
        });
        if compatible
            && let Some(entry) = self.effect_cache.get_mut(&layer)
            && entry.source_generation == generation
        {
            entry.last_used_frame = frame;
            self.counters.effect_stage_cache_hits += 1;
            return Ok(Some(CachedEffect {
                origin: source.origin,
                width: source.width,
                height: source.height,
            }));
        }
        let update = self.effect_update(layer, footprint.as_ref()).filter(|u| {
            compatible && u.damage.area() < u64::from(source.width) * u64::from(source.height)
        });
        let target = if let Some(u) = update {
            self.take_update_target(u)
        } else {
            if let Some(previous) = self.effect_cache.remove(&layer) {
                self.remove_effect_cache_bytes(previous.bytes);
                self.offscreen_target_pool.recycle(previous.target);
            }
            if let Some(target) =
                self.offscreen_target_pool
                    .take(source.width, source.height, self.config.format)
            {
                self.counters.effect_texture_pool_hits += 1;
                target
            } else {
                self.counters.effect_texture_pool_misses += 1;
                self.counters.effect_texture_creations += 1;
                self.create_offscreen_target(
                    source.width,
                    source.height,
                    "incular color matrix result",
                )
            }
        };
        let source_view = self
            .offscreen_cache
            .get(&layer)
            .expect("source cache for color filter")
            .target
            .color_view
            .clone();
        self.run_color_matrix_pass(
            &source_view,
            &target,
            filter,
            source_opacity,
            update.map(|u| u.damage),
        )?;
        let bind_group =
            self.create_composite_bind_group(&target, "incular color matrix bind group");
        let bytes = target.bytes();
        self.effect_cache.insert(
            layer,
            EffectCacheEntry {
                target,
                bind_group,
                width: source.width,
                height: source.height,
                scale_factor_bits: scale.to_bits(),
                source_generation: generation,
                sigma_x_bits: 0,
                sigma_y_bits: 0,
                matrix_bits,
                stage_bits: stage_bits(filter, source_opacity),
                device_generation: self.device_generation,
                last_used_frame: frame,
                bytes,
                downsample_factor: 1,
                revision: next_texture_revision(),
                backdrop_signature: None,
                footprint,
            },
        );
        self.add_effect_cache_bytes(bytes);
        self.counters.effect_stage_cache_misses += 1;
        self.counters.effect_stage_rerenders += 1;
        self.counters.color_matrix_passes += 1;
        Ok(Some(CachedEffect {
            origin: source.origin,
            width: source.width,
            height: source.height,
        }))
    }

    pub(super) fn lower_drop_shadow_group(
        &mut self,
        group: LayerGroup<'_>,
        shadow: DropShadowEffect,
        transform: Transform,
    ) -> Result<Vec<DrawBatch>, RendererError> {
        let LayerGroup {
            scale,
            layer,
            bounds,
            parent_clip,
            ..
        } = group;
        let mask;
        let shadow_group = if shadow.glyph_clear_mask {
            // A clear glyph cannot create alpha in a transparent offscreen;
            // build the shadow from its opaque mask, then lower the real
            // commands back into the original destination in painter order.
            mask = incular_rendering::expand_pictures(group.commands)
                .filter_map(|command| match command {
                    PaintCommand::ClearGlyphRun { run } => Some(PaintCommand::GlyphRun {
                        run: run.clone(),
                        color: Color::WHITE,
                    }),
                    PaintCommand::PushTransform { .. }
                    | PaintCommand::PopTransform
                    | PaintCommand::PushClip { .. }
                    | PaintCommand::PushClipRectDifference { .. }
                    | PaintCommand::PushClipRRect { .. }
                    | PaintCommand::PushClipOval { .. }
                    | PaintCommand::PushClipPath { .. }
                    | PaintCommand::PopClip => Some(command.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            LayerGroup {
                commands: &mask,
                ..group
            }
        } else {
            group
        };
        let Some(source) = self.lower_source_group(shadow_group)? else {
            if shadow.glyph_clear_mask && !shadow.shadow_only {
                let mut batches = Vec::new();
                self.lower_commands_into(
                    group.commands,
                    scale,
                    transform,
                    parent_clip,
                    &mut batches,
                )?;
                return Ok(batches);
            }
            return Ok(Vec::new());
        };
        self.counters.effect_chain_compilations += 1;
        let active_origin = self.target_origin;
        let blur = GaussianBlur::new(shadow.sigma_x, shadow.sigma_y);
        let shadow_batch = if blur.sigma_x <= f32::EPSILON && blur.sigma_y <= f32::EPSILON {
            DrawBatch::Shadow {
                clip: parent_clip,
                layer,
                instance: composite_instance_with_color(
                    Placed::new(source.origin + shadow.offset, source.width, source.height),
                    Placed::new(active_origin, self.target_width, self.target_height),
                    scale,
                    1.,
                    shadow.color,
                    true,
                ),
            }
        } else {
            let Some(effect) = self.render_blur(
                scale,
                layer,
                bounds,
                blur,
                source,
                Some(shadow_group.commands),
                BlurProfile::Gaussian,
                incular_painting::TileMode::Decal,
                None,
                None,
                None,
            )?
            else {
                return Ok(Vec::new());
            };
            let mut instance = composite_instance_with_color(
                Placed::new(effect.origin + shadow.offset, effect.width, effect.height),
                Placed::new(active_origin, self.target_width, self.target_height),
                scale,
                1.,
                shadow.color,
                true,
            );
            if self.effect_cache[&layer].target.format == COVERAGE_FORMAT {
                // The composite reads coverage from the red channel.
                instance.options[2] = 1.;
            }
            DrawBatch::Shadow {
                clip: parent_clip,
                layer,
                instance,
            }
        };
        let mut batches = vec![shadow_batch];
        if shadow.shadow_only {
            return Ok(batches);
        }
        if shadow.glyph_clear_mask {
            self.lower_commands_into(group.commands, scale, transform, parent_clip, &mut batches)?;
        } else {
            batches.push(DrawBatch::Offscreen {
                clip: parent_clip,
                layer,
                instance: composite_instance(
                    Placed::new(source.origin, source.width, source.height),
                    Placed::new(active_origin, self.target_width, self.target_height),
                    scale,
                    1.,
                ),
            });
        }
        Ok(batches)
    }

    /// Where the blur of `source_bounds` lands in the active target: its
    /// logical origin and physical size, or `None` when it covers no pixel.
    pub(super) fn blur_effect_placement(
        &self,
        source_bounds: Rect,
        blur: GaussianBlur,
        scale: f32,
    ) -> Result<Option<CachedEffect>, RendererError> {
        let effect_bounds = blur_bounds(source_bounds, blur.sigma_x, blur.sigma_y);
        let active_origin = self.target_origin;
        let left = ((effect_bounds.origin.x - active_origin.x) * scale).floor();
        let top = ((effect_bounds.origin.y - active_origin.y) * scale).floor();
        let right =
            ((effect_bounds.origin.x + effect_bounds.size.width - active_origin.x) * scale).ceil();
        let bottom =
            ((effect_bounds.origin.y + effect_bounds.size.height - active_origin.y) * scale).ceil();
        let width_f = right - left;
        let height_f = bottom - top;
        let limit = self.device.limits().max_texture_dimension_2d;
        if width_f <= 0. || height_f <= 0. {
            return Ok(None);
        }
        if width_f > limit as f32 || height_f > limit as f32 {
            return Err(RendererError::OffscreenTargetTooLarge {
                width: width_f.min(u32::MAX as f32) as u32,
                height: height_f.min(u32::MAX as f32) as u32,
                limit,
            });
        }
        Ok(Some(CachedEffect {
            origin: Offset::new(
                active_origin.x + left / scale,
                active_origin.y + top / scale,
            ),
            width: width_f as u32,
            height: height_f as u32,
        }))
    }

    /// Blurs the offscreen cache entry of `layer` (`source`, the group's
    /// content) into the effect cache entry of `layer`.
    #[expect(
        clippy::too_many_arguments,
        reason = "blur inputs mirror the layer and effect cache key"
    )]
    pub(super) fn render_blur(
        &mut self,
        scale: f32,
        layer: incular_painting::LayerId,
        source_bounds: Rect,
        blur: GaussianBlur,
        source: CachedSource,
        shadow_commands: Option<&[PaintCommand]>,
        profile: BlurProfile,
        tile_mode: incular_painting::TileMode,
        sample_bounds: Option<&incular_painting::BlurSampleBounds>,
        exact_windows: Option<[usize; 2]>,
        axes: Option<[[f32; 2]; 2]>,
    ) -> Result<Option<CachedEffect>, RendererError> {
        let support = if let Some([x, y]) = axes {
            GaussianBlur::new(
                blur.sigma_x * x[0].abs() + blur.sigma_y * y[0].abs(),
                blur.sigma_x * x[1].abs() + blur.sigma_y * y[1].abs(),
            )
        } else {
            blur
        };
        let sigma_x_physical = normalize_sigma(blur.sigma_x * scale);
        let sigma_y_physical = normalize_sigma(blur.sigma_y * scale);
        let physical_source = [source.width as f32, source.height as f32];
        let sigma = [sigma_x_physical, sigma_y_physical];
        // Bounded blur filters a padded snapshot at one common resolution.
        let bounded_sigma = (sample_bounds.is_some()
            && axes.is_none()
            && source_bounds.origin == source.origin
            && source_bounds.size.width * scale == physical_source[0]
            && source_bounds.size.height * scale == physical_source[1])
            .then(|| sigma.map(bounded_blur_sigma))
            .filter(|[x, y]| {
                choose_blur_downsample_factor(x.max(*y)) <= MAX_BOUNDED_FOUR_TAP_FACTOR
            });
        let bounded_snapshot = bounded_sigma.is_some();
        let bounded_factor =
            bounded_sigma.map_or(1, |[x, y]| choose_blur_downsample_factor(x.max(y)));
        let bounded_radii =
            bounded_sigma.map(|sigmas| sigmas.map(|sigma| (sigma - 0.5).max(0.) * 3_f32.sqrt()));
        let placement = if let Some([x, y]) = bounded_radii {
            let padded_extent = |size: u32, radius: f32| {
                let pad = radius.ceil() as u32;
                if pad == 0 {
                    size
                } else {
                    (size + 2 * pad).next_multiple_of(bounded_factor)
                }
            };
            let width = padded_extent(source.width, x);
            let height = padded_extent(source.height, y);
            let padding = Offset::new(
                (width - source.width) as f32 * 0.5,
                (height - source.height) as f32 * 0.5,
            );
            let limit = self.device.limits().max_texture_dimension_2d;
            if width > limit || height > limit {
                return Err(RendererError::OffscreenTargetTooLarge {
                    width,
                    height,
                    limit,
                });
            }
            Some(CachedEffect {
                origin: source.origin - Offset::new(padding.x / scale, padding.y / scale),
                width,
                height,
            })
        } else {
            self.blur_effect_placement(source_bounds, support, scale)?
        };
        let Some(CachedEffect {
            origin: effect_origin,
            width,
            height,
        }) = placement
        else {
            return Ok(None);
        };
        let source_origin = [
            (source.origin.x - effect_origin.x) * scale,
            (source.origin.y - effect_origin.y) * scale,
        ];
        let effect_size = [width as f32, height as f32];
        let working = PixelRect::full(
            width.div_ceil(bounded_factor),
            height.div_ceil(bounded_factor),
        );
        let working_size = [working.width as f32, working.height as f32];
        let sample_step = [
            effect_size[0] / working_size[0],
            effect_size[1] / working_size[1],
        ];
        let profile = if profile.is_rectangle() {
            let sigma = sigma_x_physical;
            let source_is_pixel_aligned = source_bounds.origin == source.origin
                && source_bounds.size.width * scale == physical_source[0]
                && source_bounds.size.height * scale == physical_source[1];
            if source_is_pixel_aligned
                && sigma == sigma_y_physical
                && (2. ..=128.).contains(&sigma)
                && sample_bounds.is_none()
                && tile_mode == incular_painting::TileMode::Decal
            {
                let pad = (6. * sigma).ceil() as u32 / 2;
                // The fast mask needs a center strip beyond both blur
                // edges. Smaller rectangles use the discrete coverage plan.
                if (profile == BlurProfile::RectangleMask
                    && source.width.min(source.height) >= 2 * pad + 3)
                    || coverage_mask_window(sigma).is_some()
                {
                    profile
                } else {
                    BlurProfile::CoverageMask
                }
            } else {
                profile.without_rectangle()
            }
        } else {
            profile
        };
        let downsample_factor = if bounded_snapshot {
            bounded_factor
        } else if profile.is_rectangle() || exact_windows.is_some() {
            1
        } else {
            choose_blur_downsample_factor(sigma_x_physical.max(sigma_y_physical))
        };
        let bounded = if let Some(bounds) = sample_bounds {
            let Some(local_from_world) = bounds.stage.inverse() else {
                return Ok(None);
            };
            let (mask_origin, mask_size, input_origin) = if bounded_snapshot {
                (effect_origin, working_size, source_origin)
            } else {
                (source.origin, physical_source, [0.; 2])
            };
            let local_from_device = local_from_world
                .then(Transform::translation(mask_origin))
                .then(Transform::scale(1. / scale));
            let mut params = bounded_source_params(
                BlurMaskBounds {
                    local_from_device,
                    rect: bounds.rect,
                },
                input_origin,
                physical_source,
                mask_size,
            );
            if bounded_snapshot {
                params.mode = 17;
                params.direction = sample_step;
            }
            Some(params)
        } else {
            None
        };
        let tile_mode = if bounded.is_some() {
            incular_painting::TileMode::Decal
        } else {
            tile_mode
        };
        let mut matrix_bits = [0; 20];
        if let Some(params) = &bounded {
            for (bits, weight) in matrix_bits.iter_mut().zip(params.weights) {
                *bits = weight.to_bits();
            }
        }
        if bounded_snapshot {
            matrix_bits[12..16].copy_from_slice(&[
                source_origin[0].to_bits(),
                source_origin[1].to_bits(),
                source.width,
                source.height,
            ]);
        }
        if exact_windows.is_some() {
            matrix_bits[..2].copy_from_slice(&source_origin.map(f32::to_bits));
        }
        if let Some(axes) = axes {
            for (bits, coordinate) in matrix_bits[..4].iter_mut().zip(axes.into_iter().flatten()) {
                *bits = coordinate.to_bits();
            }
        }
        if bounded.is_none() && axes.is_none() && exact_windows.is_none() {
            matrix_bits[12..16].copy_from_slice(&[
                source_origin[0].to_bits(),
                source_origin[1].to_bits(),
                source.width,
                source.height,
            ]);
        }
        let stage_bits = [
            tile_mode as u32,
            u32::from(bounded.is_some()),
            profile as u32,
            u32::from(exact_windows.is_some()),
            u32::from(axes.is_some()),
            u32::from(bounded_snapshot),
            0,
        ];
        // A shadow composite reads only alpha, so a plain shadow blur keeps
        // single-channel coverage. Directional, exact-window and bounded
        // blurs keep the colour chain.
        let coverage = shadow_commands.is_some()
            && axes.is_none()
            && exact_windows.is_none()
            && bounded.is_none()
            && !bounded_snapshot;
        let format = if coverage {
            COVERAGE_FORMAT
        } else {
            self.window_gpu.config.format
        };
        let frame = self.counters.frames;
        let footprint = self.offscreen_cache[&layer].footprint.clone();
        let source_revision = self.offscreen_cache[&layer].revision;
        // This stage has no matrix. Use its otherwise empty key space for
        // the exact mask, not a hash. Do not let a source-generation hit
        // bypass a change in device-pixel placement.
        let card = shadow_commands.filter(|_| coverage).and_then(|commands| {
            let local = self.offscreen_cache[&layer].source_translation?;
            card_mask(commands, local, source, source_origin)
        });
        if let Some(bits) = card {
            matrix_bits = bits;
        }
        let compatible = self.effect_cache.get(&layer).is_some_and(|entry| {
            entry.backdrop_signature.is_none()
                && entry.width == width
                && entry.height == height
                && entry.scale_factor_bits == scale.to_bits()
                && entry.sigma_x_bits == sigma_x_physical.to_bits()
                && entry.sigma_y_bits == sigma_y_physical.to_bits()
                && entry.downsample_factor == downsample_factor
                && entry.stage_bits == stage_bits
                && entry.matrix_bits == matrix_bits
                && entry.target.format == format
                && entry.device_generation == self.device_generation
        });
        if compatible
            && let Some(entry) = self.effect_cache.get_mut(&layer)
            && (card.is_some() || entry.source_generation == source_revision)
        {
            entry.last_used_frame = frame;
            self.counters.blur_cache_hits += 1;
            self.counters.effect_stage_cache_hits += 1;
            if shadow_commands.is_some() {
                self.counters.drop_shadow_blur_reuses += 1;
            }
            return Ok(Some(CachedEffect {
                origin: effect_origin,
                width,
                height,
            }));
        }
        let source_view = self
            .offscreen_cache
            .get(&layer)
            .expect("source cache for effect")
            .target
            .color_view
            .clone();
        // The effect's own pixels are the common frame. For a
        // full-resolution tiled blur the horizontal pass must keep only
        // the source rows: the vertical pass extends those rows with
        // the original period, not the period of the expanded halo.
        let effect = PixelRect::full(width, height);
        let input = if bounded_snapshot {
            working
        } else if downsample_factor == 1 && tile_mode != incular_painting::TileMode::Decal {
            PixelRect {
                y: source_origin[1].round().max(0.) as u32,
                height: source.height,
                ..effect
            }
        } else {
            effect
        };
        let mut passes = self.begin_effect_passes();
        passes.coverage = coverage;
        let masked = if let Some(params) = &bounded {
            let [width, height] = if bounded_snapshot {
                [working.width, working.height]
            } else {
                [source.width, source.height]
            };
            let target = self.take_effect_temp(width, height);
            if let Err(error) = self.record_effect_pass(
                &mut passes,
                &source_view,
                &target.color_view,
                params,
                false,
            ) {
                self.submit_effect_passes(passes);
                self.recycle_effect_temp(target);
                return Err(error);
            }
            if bounded_factor > 1 {
                self.counters.blur_downsample_passes += 1;
            }
            Some(target)
        } else {
            None
        };
        let masked_view = masked.as_ref().map(|target| target.color_view.clone());
        passes.last_input = masked;
        let job = BlurJob {
            source: masked_view.as_ref().unwrap_or(&source_view),
            source_origin: if bounded_snapshot {
                [0.; 2]
            } else {
                source_origin
            },
            source_size: if bounded_snapshot {
                working_size
            } else {
                physical_source
            },
            input,
            output: if bounded_snapshot { working } else { effect },
            sigma: bounded_sigma.map_or(sigma, |[x, y]| [x / sample_step[0], y / sample_step[1]]),
            kernel_radii: bounded_radii.map(|[x, y]| {
                [
                    (x / sample_step[0]).round() as u32,
                    (y / sample_step[1]).round() as u32,
                ]
            }),
            profile,
            tile_mode,
            opaque_normalization: masked_view.is_some(),
            downsample_factor: if bounded_snapshot {
                1
            } else {
                downsample_factor
            },
        };
        let blurred = if let Some(axes) = axes {
            self.encode_directional_blur(&mut passes, &job, axes, [width, height])
        } else if let Some(windows) = exact_windows {
            self.encode_exact_coverage_blur(&mut passes, &job, windows)
        } else {
            let update = if compatible
                && bounded.is_none()
                && profile == BlurProfile::Gaussian
                && source_origin.iter().all(|&v| v >= 0. && v.is_finite())
            {
                self.effect_update(layer, footprint.as_ref())
                    .map(|u| u.translated(source_origin))
            } else {
                None
            };
            self.encode_blur(&mut passes, &job, update)
        };
        let blurred = blurred.and_then(|(target, mut temps)| {
            if bounded_factor == 1 {
                return Ok((target, temps));
            }
            let expanded = self.take_effect_temp(width, height);
            let result = self.record_effect_pass(
                &mut passes,
                &target.color_view,
                &expanded.color_view,
                &resample_params(
                    [0.; 2],
                    working_size,
                    effect_size,
                    sample_step.map(f32::recip),
                    1,
                    sampling_code(incular_painting::TileMode::Clamp),
                ),
                false,
            );
            temps.push(target);
            if let Err(error) = result {
                for temp in temps.into_iter().chain([expanded]) {
                    self.recycle_effect_temp(temp);
                }
                return Err(error);
            }
            self.counters.blur_upsample_passes += 1;
            Ok((expanded, temps))
        });
        self.submit_effect_passes(passes);
        let (final_target, temps) = blurred?;
        for temp in temps {
            self.recycle_effect_temp(temp);
        }
        self.counters.effect_stage_cache_misses += 1;
        self.counters.effect_stage_rerenders += 1;
        self.store_blur_effect(
            layer,
            final_target,
            scale,
            source_revision,
            [sigma_x_physical, sigma_y_physical],
            downsample_factor,
        );
        let entry = self.effect_cache.get_mut(&layer).expect("stored blur");
        entry.stage_bits = stage_bits;
        entry.matrix_bits = matrix_bits;
        entry.footprint = footprint;
        Ok(Some(CachedEffect {
            origin: effect_origin,
            width,
            height,
        }))
    }

    /// Replaces the effect cache entry of `layer` with `target`, a blur's
    /// result.
    pub(super) fn store_blur_effect(
        &mut self,
        layer: incular_painting::LayerId,
        target: OffscreenTarget,
        scale: f32,
        generation: u64,
        sigma: [f32; 2],
        downsample_factor: u32,
    ) {
        if let Some(previous) = self.effect_cache.remove(&layer) {
            self.remove_effect_cache_bytes(previous.bytes);
            self.offscreen_target_pool.recycle(previous.target);
        }
        self.counters.blur_cache_misses += 1;
        let bind_group =
            self.create_composite_bind_group(&target, "incular retained blur bind group");
        let bytes = target.bytes();
        let (width, height) = (target.width, target.height);
        self.effect_cache.insert(
            layer,
            EffectCacheEntry {
                target,
                bind_group,
                width,
                height,
                scale_factor_bits: scale.to_bits(),
                source_generation: generation,
                sigma_x_bits: sigma[0].to_bits(),
                sigma_y_bits: sigma[1].to_bits(),
                matrix_bits: [0; 20],
                stage_bits: [0; 7],
                device_generation: self.device_generation,
                last_used_frame: self.counters.frames,
                bytes,
                downsample_factor,
                revision: next_texture_revision(),
                backdrop_signature: None,
                footprint: None,
            },
        );
        self.add_effect_cache_bytes(bytes);
    }

    /// Blurs along projected local axes. A wide kernel is prefiltered only
    /// along its active axis before taking wider-spaced Gaussian samples.
    pub(super) fn encode_directional_blur(
        &mut self,
        passes: &mut EffectPasses,
        job: &BlurJob<'_>,
        axes: [[f32; 2]; 2],
        viewport: [u32; 2],
    ) -> Result<(OffscreenTarget, Vec<OffscreenTarget>), RendererError> {
        let steps = job.sigma.map(choose_blur_downsample_factor);
        let mut temps = Vec::new();
        let mut pass = |renderer: &mut Self,
                        source: &TargetView,
                        origin: [f32; 2],
                        size: [f32; 2],
                        output: PixelRect,
                        index: usize,
                        normalize: bool| {
            let step = steps[index];
            let axis = axes[index];
            let sampling = sampling_code(job.tile_mode);
            let prefilter = if step > 1 {
                let [x, y] = directional_blur_margin(job.sigma[index], axis, step);
                let rect = output.expanded(x, y, 1, viewport[0], viewport[1]);
                let target = renderer.take_effect_temp(rect.width, rect.height);
                let mut params = resample_params(
                    [origin[0] - rect.x as f32, origin[1] - rect.y as f32],
                    size,
                    [rect.width as f32, rect.height as f32],
                    axis,
                    13,
                    sampling,
                );
                params.radius = step;
                renderer.record_effect_pass(passes, source, &target.color_view, &params, true)?;
                Some((target, rect))
            } else {
                None
            };
            let (source, origin, size) = match prefilter.as_ref() {
                Some((target, rect)) => (
                    &target.color_view,
                    [rect.x as f32, rect.y as f32],
                    [rect.width as f32, rect.height as f32],
                ),
                None => (source, origin, size),
            };
            let kernel =
                renderer.blur_kernel(job.sigma[index] / step as f32, step, job.profile, None);
            let target = renderer.take_effect_temp(output.width, output.height);
            renderer.record_effect_pass(
                passes,
                source,
                &target.color_view,
                &blur_params(
                    [origin[0] - output.x as f32, origin[1] - output.y as f32],
                    size,
                    [output.width as f32, output.height as f32],
                    axis.map(|component| component * step as f32),
                    &kernel,
                    sampling,
                    normalize,
                ),
                true,
            )?;
            if index == 0 {
                renderer.counters.blur_horizontal_passes += 1;
            } else {
                renderer.counters.blur_vertical_passes += 1;
            }
            if let Some((prefiltered, _)) = prefilter {
                temps.push(prefiltered);
            }
            Ok::<_, RendererError>(target)
        };

        self.counters.blur_output_texels += job.output.area();
        if job.sigma.iter().any(|sigma| *sigma <= f32::EPSILON) {
            let index = usize::from(job.sigma[0] <= f32::EPSILON);
            let output = pass(
                self,
                job.source,
                job.source_origin,
                job.source_size,
                job.output,
                index,
                job.opaque_normalization,
            )?;
            return Ok((output, temps));
        }
        let [x, y] = directional_blur_margin(job.sigma[1], axes[1], steps[1]);
        let mid = job.output.expanded(x, y, 1, viewport[0], viewport[1]);
        let intermediate = pass(
            self,
            job.source,
            job.source_origin,
            job.source_size,
            mid,
            0,
            false,
        )?;
        let output = pass(
            self,
            &intermediate.color_view,
            [mid.x as f32, mid.y as f32],
            [mid.width as f32, mid.height as f32],
            job.output,
            1,
            job.opaque_normalization,
        )?;
        temps.push(intermediate);
        Ok((output, temps))
    }

    /// Records the passes of `job` into `passes`: at full resolution a
    /// horizontal pass over the output columns and every input row, then a
    /// vertical pass into the output; downsampled, a box downsample of the
    /// input, both passes at low resolution and a bilinear upsample into the
    /// output. Returns the output target and the temporaries to recycle
    /// once the passes are submitted.
    pub(super) fn encode_blur(
        &mut self,
        passes: &mut EffectPasses,
        job: &BlurJob<'_>,
        update: Option<super::effect_damage::Update>,
    ) -> Result<(OffscreenTarget, Vec<OffscreenTarget>), RendererError> {
        let BlurJob {
            source,
            source_origin,
            source_size,
            input,
            output,
            sigma,
            kernel_radii,
            profile,
            tile_mode,
            opaque_normalization,
            downsample_factor: factor,
        } = *job;
        let sampling_mode = sampling_code(tile_mode);
        let patch = update.and_then(|u| job.scissors(u));

        // The passes that read the colour source keep only its alpha when
        // the chain blurs coverage.
        let source_sampling = if passes.coverage {
            sampling_mode | COVERAGE_OUTPUT
        } else {
            sampling_mode
        };
        self.counters.blur_output_texels +=
            patch.as_ref().map_or(output.area(), |p| p.output.area());
        if profile.is_rectangle() {
            let mut params = rectangle_mask_params(
                [
                    source_origin[0] - output.x as f32,
                    source_origin[1] - output.y as f32,
                ],
                source_size,
                [output.width as f32, output.height as f32],
                sigma[0],
                profile == BlurProfile::RectangleCoverageMask,
            );
            params.sampling_mode |= source_sampling & COVERAGE_OUTPUT;
            let final_target = self.take_pass_temp(passes, output.width, output.height);
            self.record_effect_pass(passes, source, &final_target.color_view, &params, false)?;
            return Ok((final_target, Vec::new()));
        }
        if factor <= 1 {
            let kernel_x =
                self.blur_kernel(sigma[0], 1, profile, kernel_radii.map(|radii| radii[0]));
            let kernel_y =
                self.blur_kernel(sigma[1], 1, profile, kernel_radii.map(|radii| radii[1]));
            let horizontal = self.take_pass_temp(passes, output.width, input.height);
            passes.scissor = patch.as_ref().map(|p| p.horizontal);
            self.counters.blur_horizontal_texels += passes.scissor.map_or(
                u64::from(output.width) * u64::from(input.height),
                super::effect_damage::PassScissors::area,
            );
            self.record_effect_pass(
                passes,
                source,
                &horizontal.color_view,
                &blur_params(
                    [
                        source_origin[0] - output.x as f32,
                        source_origin[1] - input.y as f32,
                    ],
                    source_size,
                    [output.width as f32, input.height as f32],
                    [1., 0.],
                    &kernel_x,
                    source_sampling,
                    false,
                ),
                true,
            )?;
            self.counters.blur_horizontal_passes += 1;
            passes.scissor = patch.as_ref().map(|p| p.vertical);
            self.counters.blur_vertical_texels += passes
                .scissor
                .map_or(output.area(), super::effect_damage::PassScissors::area);
            let final_target = if let Some(patch) = &patch {
                self.take_update_target(patch.update)
            } else {
                self.output_after_read(passes, output.width, output.height)
            };
            self.record_effect_pass(
                passes,
                &horizontal.color_view,
                &final_target.color_view,
                &blur_params(
                    [0., input.y as f32 - output.y as f32],
                    [output.width as f32, input.height as f32],
                    [output.width as f32, output.height as f32],
                    [0., 1.],
                    &kernel_y,
                    sampling_mode,
                    opaque_normalization,
                ),
                true,
            )?;
            self.counters.blur_vertical_passes += 1;
            return Ok((final_target, vec![horizontal]));
        }
        // Each kernel chooses its own source resolution. A wide vertical
        // kernel is not permission to average away horizontal texels.
        let factors = sigma.map(|sigma| choose_blur_downsample_factor(sigma).min(factor));
        let scales = factors.map(|factor| factor as f32);
        let low_width = input.width.div_ceil(factors[0]).max(1);
        let low_height = input.height.div_ceil(factors[1]).max(1);
        let low_size = [low_width as f32, low_height as f32];
        let downsample = self.take_pass_temp(passes, low_width, low_height);
        passes.scissor = patch.as_ref().map(|p| p.downsample);
        self.counters.blur_downsample_texels += passes.scissor.map_or(
            u64::from(low_width) * u64::from(low_height),
            super::effect_damage::PassScissors::area,
        );

        self.record_effect_pass(
            passes,
            source,
            &downsample.color_view,
            &resample_params(
                [
                    source_origin[0] - input.x as f32,
                    source_origin[1] - input.y as f32,
                ],
                source_size,
                low_size,
                scales,
                3,
                source_sampling,
            ),
            false,
        )?;
        self.counters.blur_downsample_passes += 1;
        let horizontal = self.output_after_read(passes, low_width, low_height);
        // Downsampling one axis does not change the convolution selected
        // for the axis that still runs at full source resolution.
        let axis_profile = |factor| {
            if factor == 1 {
                profile
            } else {
                BlurProfile::Gaussian
            }
        };
        let kernel_x = self.blur_kernel(
            sigma[0] / scales[0],
            factors[0],
            axis_profile(factors[0]),
            None,
        );
        let kernel_y = self.blur_kernel(
            sigma[1] / scales[1],
            factors[1],
            axis_profile(factors[1]),
            None,
        );
        passes.scissor = patch.as_ref().map(|p| p.horizontal);
        self.counters.blur_horizontal_texels += passes.scissor.map_or(
            u64::from(low_width) * u64::from(low_height),
            super::effect_damage::PassScissors::area,
        );
        self.record_effect_pass(
            passes,
            &downsample.color_view,
            &horizontal.color_view,
            &blur_params(
                [0., 0.],
                low_size,
                low_size,
                [1., 0.],
                &kernel_x,
                sampling_mode,
                false,
            ),
            true,
        )?;
        self.counters.blur_horizontal_passes += 1;
        passes.scissor = patch.as_ref().map(|p| p.vertical);
        self.counters.blur_vertical_texels += passes.scissor.map_or(
            u64::from(low_width) * u64::from(low_height),
            super::effect_damage::PassScissors::area,
        );
        // The downsample has exactly one reader. Its last use precedes
        // the vertical write in this encoder, even if the pool is full.
        let vertical = self
            .graph
            .alias_after_read(
                &mut Some(downsample),
                low_width,
                low_height,
                horizontal.format,
            )
            .unwrap_or_else(|| self.take_pass_temp(passes, low_width, low_height));
        self.record_effect_pass(
            passes,
            &horizontal.color_view,
            &vertical.color_view,
            &blur_params(
                [0., 0.],
                low_size,
                low_size,
                [0., 1.],
                &kernel_y,
                sampling_mode,
                opaque_normalization,
            ),
            true,
        )?;
        self.counters.blur_vertical_passes += 1;
        passes.scissor = patch.as_ref().map(|p| p.output);
        let final_target = if let Some(patch) = &patch {
            self.take_update_target(patch.update)
        } else {
            self.output_after_read(passes, output.width, output.height)
        };
        self.record_effect_pass(
            passes,
            &vertical.color_view,
            &final_target.color_view,
            &resample_params(
                [
                    (input.x as f32 - output.x as f32) / scales[0],
                    (input.y as f32 - output.y as f32) / scales[1],
                ],
                low_size,
                [output.width as f32, output.height as f32],
                scales.map(|scale| 1. / scale),
                1,
                sampling_mode,
            ),
            false,
        )?;
        self.counters.blur_upsample_passes += 1;
        Ok((final_target, vec![horizontal, vertical]))
    }

    fn encode_exact_coverage_blur(
        &mut self,
        passes: &mut EffectPasses,
        job: &BlurJob<'_>,
        windows: [usize; 2],
    ) -> Result<(OffscreenTarget, Vec<OffscreenTarget>), RendererError> {
        let output = [job.output.width as f32, job.output.height as f32];
        let horizontal = self.take_effect_temp(job.output.width, job.output.height);
        let target = self.take_effect_temp(job.output.width, job.output.height);
        self.counters.blur_output_texels += job.output.area();
        self.record_effect_pass(
            passes,
            job.source,
            &horizontal.color_view,
            &exact_coverage_params(
                job.source_origin,
                job.source_size,
                output,
                [1., 0.],
                windows[0],
            ),
            true,
        )?;
        self.counters.blur_horizontal_passes += 1;
        self.record_effect_pass(
            passes,
            &horizontal.color_view,
            &target.color_view,
            &exact_coverage_params([0.; 2], output, output, [0., 1.], windows[1]),
            true,
        )?;
        self.counters.blur_vertical_passes += 1;
        Ok((target, vec![horizontal]))
    }

    pub(super) fn take_effect_temp(&mut self, width: u32, height: u32) -> OffscreenTarget {
        self.take_effect_temp_in(self.config.format, width, height)
    }

    /// A temporary for a pass of `passes`: single-channel coverage when
    /// they blur a shadow, otherwise the window format.
    fn output_after_read(
        &mut self,
        passes: &mut EffectPasses,
        width: u32,
        height: u32,
    ) -> OffscreenTarget {
        let format = if passes.coverage {
            COVERAGE_FORMAT
        } else {
            self.config.format
        };
        self.graph
            .alias_after_read(&mut passes.last_input, width, height, format)
            .unwrap_or_else(|| self.take_effect_temp_in(format, width, height))
    }

    pub(super) fn take_pass_temp(
        &mut self,
        passes: &EffectPasses,
        width: u32,
        height: u32,
    ) -> OffscreenTarget {
        let format = if passes.coverage {
            COVERAGE_FORMAT
        } else {
            self.config.format
        };
        self.take_effect_temp_in(format, width, height)
    }

    fn take_effect_temp_in(
        &mut self,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> OffscreenTarget {
        if let Some(target) = self.offscreen_target_pool.take(width, height, format) {
            self.counters.effect_texture_pool_hits += 1;
            target
        } else {
            self.counters.effect_texture_pool_misses += 1;
            self.counters.effect_texture_creations += 1;
            self.counters.offscreen_color_texture_creations += 1;
            create_scene_target(
                &self.device,
                format,
                width,
                height,
                "incular transient blur target",
            )
        }
    }
    pub(super) fn recycle_effect_temp(&mut self, target: OffscreenTarget) {
        self.offscreen_target_pool.recycle(target);
    }
    pub(super) fn run_color_matrix_pass(
        &mut self,
        source: &wgpu::TextureView,
        destination: &OffscreenTarget,
        filter: ColorFilter,
        source_opacity: f32,
        scissor: Option<PixelRect>,
    ) -> Result<(), RendererError> {
        let ([stage, mode], color) = filter.stage().encoded();
        let params = GpuColorMatrixParams {
            matrix: filter.to_matrix(),
            stage: [stage, mode, source_opacity.to_bits(), 1],
            color,
        };
        // Parameters of their own: a shared buffer rewritten for the next
        // pass would change this one's before the frame is submitted.
        let bind_group = self.source_filter_bind_group(source, &self.color_matrix_sampler, params);
        let mut encoder = self.command_encoder();
        self.graph.transfer(source, &destination.color_view);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("incular color matrix pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &destination.color_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: if scissor.is_some() {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(self.color_matrix_pipeline.get()?);
            if let Some(r) = scissor {
                pass.set_scissor_rect(r.x, r.y, r.width, r.height);
            }
            self.counters.color_filter_texels += scissor
                .unwrap_or(PixelRect::full(destination.width, destination.height))
                .area();
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_vertex_buffer(0, self.mesh.slice(..));
            pass.draw(0..6, 0..1);
        }
        self.submit(encoder);
        Ok(())
    }
    pub(super) fn add_effect_cache_bytes(&mut self, bytes: usize) {
        self.counters.offscreen_cached_bytes =
            self.counters.offscreen_cached_bytes.saturating_add(bytes);
        self.counters.effect_cached_bytes = self.counters.effect_cached_bytes.saturating_add(bytes);
        self.counters.effect_chain_cached_bytes = self.counters.effect_cached_bytes;
        self.counters.effect_peak_bytes = self
            .counters
            .effect_peak_bytes
            .max(self.counters.effect_cached_bytes);
        self.counters.offscreen_peak_cached_bytes = self
            .counters
            .offscreen_peak_cached_bytes
            .max(self.counters.offscreen_cached_bytes);
    }
    pub(super) fn remove_effect_cache_bytes(&mut self, bytes: usize) {
        self.counters.offscreen_cached_bytes =
            self.counters.offscreen_cached_bytes.saturating_sub(bytes);
        self.counters.effect_cached_bytes = self.counters.effect_cached_bytes.saturating_sub(bytes);
        self.counters.effect_chain_cached_bytes = self.counters.effect_cached_bytes;
    }
    /// The kernel of a blur of `sigma` pixels: the centre weight, then the
    /// taps on one side merged into bilinear pairs (Impeller's
    /// `LerpHackKernelSamples`): taps k and k + 1 become one linear fetch at
    /// `(k w_k + (k+1) w_{k+1}) / (w_k + w_{k+1})` weighing their sum.
    fn blur_kernel(
        &mut self,
        sigma: f32,
        downsample_factor: u32,
        profile: BlurProfile,
        radius: Option<u32>,
    ) -> BlurKernel {
        let window = match (profile, radius) {
            (BlurProfile::CoverageMask, None) => coverage_mask_window(sigma),
            _ => None,
        };
        let sigma = quantize_blur_sigma(sigma);
        let key = BlurKernelKey {
            profile: if window.is_some() {
                BlurProfile::CoverageMask
            } else {
                BlurProfile::Gaussian
            },
            strength: window.map_or_else(|| sigma.to_bits(), |window| window as u32),
            downsample_factor,
            radius,
        };
        if let Some(kernel) = self.blur_kernel_cache.get(&key) {
            self.counters.blur_kernel_cache_hits += 1;
            return kernel.clone();
        }
        let kernel = if let Some(window) = window {
            pair_kernel_weights(&coverage_mask_weights(window))
        } else if let Some(radius) = radius {
            let mut weights = gaussian_kernel_weights(sigma);
            let center = weights.len() / 2;
            let radius = (radius as usize).min(center);
            let weights = &mut weights[center - radius..=center + radius];
            let sum: f32 = weights.iter().sum();
            for weight in &mut *weights {
                *weight /= sum;
            }
            pair_kernel_weights(weights)
        } else {
            paired_blur_kernel(sigma)
        };
        self.blur_kernel_cache.insert(key, kernel.clone());
        self.counters.blur_kernel_cache_misses += 1;
        self.counters.blur_kernel_uploads += 1;
        kernel
    }

    /// Starts recording effect passes into one encoder.
    pub(super) fn begin_effect_passes(&mut self) -> EffectPasses {
        EffectPasses {
            encoder: self.command_encoder(),
            last_input: None,
            coverage: false,
            scissor: None,
        }
    }

    /// Submits the recorded passes.
    pub(super) fn submit_effect_passes(&mut self, passes: EffectPasses) {
        self.submit(passes.encoder);
        if let Some(input) = passes.last_input {
            self.recycle_effect_temp(input);
        }
        self.counters.effect_pass_submissions += 1;
    }

    /// Records one full-target effect pass with `params`, in the next slot
    /// of the parameter ring: the blur pipeline, or the resample pipeline.
    /// A full ring is replaced by a larger one; the passes recorded against
    /// it keep it alive until they run.
    pub(super) fn record_effect_pass(
        &mut self,
        passes: &mut EffectPasses,
        source: &TargetView,
        destination: &wgpu::TextureView,
        params: &GpuBlurParams,
        blur: bool,
    ) -> Result<(), RendererError> {
        self.graph.transfer(source, destination);
        if self.effect_param_slot == self.effect_param_slots {
            self.effect_param_slots *= 2;
            self.blur_params = super::state::create_effect_params(
                &self.device,
                self.effect_param_stride * self.effect_param_slots,
            );
            self.effect_param_slot = 0;
        }
        let offset = self.effect_param_slot * self.effect_param_stride;
        self.effect_param_slot += 1;
        // Direct3D 11 keeps each slot in a constant buffer of its own,
        // which the pass binds when it is recorded: write it now.
        #[cfg(incular_d3d11)]
        self.queue
            .write_buffer(&self.blur_params, offset, bytemuck::bytes_of(params));
        #[cfg(not(incular_d3d11))]
        self.uploads.write_slot(
            &self.queue,
            &self.blur_params,
            offset,
            bytemuck::bytes_of(params),
            self.effect_param_stride as usize,
        );
        let sampler = match (params.mode, params.sampling_mode & 255) {
            (6, _) => &self.matrix_mip_sampler,
            (_, 2) => &self.tiled_blur_samplers[0],
            (_, 3) => &self.tiled_blur_samplers[1],
            _ => &self.blur_sampler,
        };
        let create = || {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("incular effect bind group"),
                layout: &self.blur_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.blur_params,
                            offset: 0,
                            size: wgpu::BufferSize::new(
                                std::mem::size_of::<GpuBlurParams>() as u64
                            ),
                        }),
                    },
                ],
            })
        };
        // Only the usual sampler is worth keeping a group for.
        let bind_group = if std::ptr::eq(sampler, &self.blur_sampler) {
            source.effect_group(&self.blur_params, create)
        } else {
            create()
        };
        let pipeline = match (blur, passes.coverage) {
            (true, false) => self.blur_pipeline.get()?,
            (false, false) => self.resample_pipeline.get()?,
            (true, true) => self.alpha_blur_pipeline.get()?,
            (false, true) => self.alpha_resample_pipeline.get()?,
        };
        let scissors = passes.scissor.take();
        {
            let mut pass = passes
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("incular gaussian pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: destination,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: if scissors.is_some() {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[offset as u32]);
            pass.set_vertex_buffer(0, self.mesh.slice(..));
            if let Some(scissors) = scissors {
                for r in std::iter::once(scissors.first).chain(scissors.second) {
                    pass.set_scissor_rect(r.x, r.y, r.width, r.height);
                    pass.draw(0..6, 0..1);
                }
            } else {
                pass.draw(0..6, 0..1);
            }
        }
        self.counters.filter_raster_draws +=
            1 + u64::from(scissors.is_some_and(|s| s.second.is_some()));
        self.counters.offscreen_render_passes += 1;
        Ok(())
    }
}

/// The paired kernel of a blur of `sigma` pixels, as the blur shader reads
/// it (see [`WgpuRenderer::blur_kernel`]).
pub(crate) fn paired_blur_kernel(sigma: f32) -> BlurKernel {
    pair_kernel_weights(&gaussian_kernel_weights(sigma))
}

// Coverage masks in the reference's generic path use two equal running
// boxes followed by a centered box. An even window adds one tap to the
// last box so the combined impulse response remains pixel-aligned.
fn coverage_mask_window(sigma: f32) -> Option<usize> {
    if !sigma.is_finite() || sigma < 2. {
        return None;
    }
    let window = (f64::from(sigma) * 0.75 * std::f64::consts::TAU.sqrt() + 0.5).floor() as usize;
    if window > MAX_BLUR_RADIUS {
        return None;
    }
    let support = window * 2 + (window | 1) - 2;
    (support / 2 <= MAX_BLUR_RADIUS).then_some(window)
}

fn exact_coverage_windows(blur: GaussianBlur, scale: f32) -> Option<[usize; 2]> {
    let window = |sigma: f32| {
        let physical = sigma * scale;
        if physical > MAX_EXACT_COVERAGE_SIGMA {
            return None;
        }
        coverage_mask_window(physical)
    };
    Some([window(blur.sigma_x)?, window(blur.sigma_y)?])
}

fn coverage_mask_impulse(window: usize) -> Vec<u32> {
    let mut impulse = vec![1u32];
    for width in [window, window, window | 1] {
        let mut sum = 0u32;
        impulse = (0..impulse.len() + width - 1)
            .map(|index| {
                sum += impulse.get(index).copied().unwrap_or(0);
                if index >= width {
                    sum -= impulse.get(index - width).copied().unwrap_or(0);
                }
                sum
            })
            .collect();
    }
    impulse
}

fn coverage_mask_weights(window: usize) -> Vec<f32> {
    let total = (window * window * (window | 1)) as f32;
    coverage_mask_impulse(window)
        .into_iter()
        .map(|weight| weight as f32 / total)
        .collect()
}

/// A uniform pixel-aligned rectangle can produce its complete coverage in
/// one pass. A small rectangle computes the covered fraction of a discrete
/// kernel from cumulative sums instead of taking one texture sample per tap.
fn rectangle_mask_params(
    source_origin: [f32; 2],
    source_size: [f32; 2],
    output_size: [f32; 2],
    sigma: f32,
    force_discrete: bool,
) -> GpuBlurParams {
    const ANALYTIC_RECTANGLE_MASK: u32 = 12;
    const DISCRETE_RECTANGLE_MASK: u32 = 13;
    let profile_size = (6. * sigma).ceil() as u32;
    if !force_discrete && source_size[0].min(source_size[1]) as u32 >= 2 * (profile_size / 2) + 3 {
        return resample_params(
            source_origin,
            source_size,
            output_size,
            [sigma, profile_size as f32],
            ANALYTIC_RECTANGLE_MASK,
            0,
        );
    }

    let window = coverage_mask_window(sigma).expect("discrete rectangle kernel fits");
    let impulse = coverage_mask_impulse(window);
    let total = (window * window * (window | 1)) as u64;
    let reciprocal = ((1u64 << 32) + total / 2) / total;
    // Load two exact 16-bit halves through the float uniform.
    let mut params = resample_params(
        source_origin,
        source_size,
        output_size,
        [(reciprocal & 0xffff) as f32, (reciprocal >> 16) as f32],
        DISCRETE_RECTANGLE_MASK,
        0,
    );
    params.radius = (impulse.len() / 2) as u32;
    let mut prefix = 0;
    for (slot, weight) in params.weights[1..].iter_mut().zip(impulse) {
        prefix += weight;
        *slot = prefix as f32;
    }
    params
}

fn pair_kernel_weights(full: &[f32]) -> BlurKernel {
    let radius = ((full.len().saturating_sub(1)) / 2).min(MAX_BLUR_RADIUS);
    let center = full.len() / 2;
    let mut weights = [0.; BLUR_WEIGHT_SLOTS];
    weights[0] = full[center];
    let mut pairs = 0;
    for first in (1..=radius).step_by(2) {
        let near = full[center + first];
        let far = if first < radius {
            full[center + first + 1]
        } else {
            0.
        };
        let total = near + far;
        let offset = if total > 0. {
            first as f32 + far / total
        } else {
            first as f32
        };
        pairs += 1;
        weights[pairs * 4..pairs * 4 + 4].copy_from_slice(&[first as f32, offset, near, far]);
    }
    BlurKernel {
        pairs: pairs as u32,
        weights,
    }
}

/// Effect passes being recorded into one encoder, and the next free slot of
/// the parameter ring.
pub(super) struct EffectPasses {
    pub(super) scissor: Option<super::effect_damage::PassScissors>,
    pub(super) encoder: super::frame_commands::CommandLease,
    // Ownership moved out of the capture table only at its final consumer.
    pub(super) last_input: Option<OffscreenTarget>,
    /// The passes blur a drop shadow's coverage: their temporaries are
    /// single-channel and the pass reading the colour source keeps alpha.
    coverage: bool,
}

/// One Gaussian blur, placed in a common frame of device pixels: where its
/// source texture lies, which pixels it reads and which it produces.
/// The chosen tile mode defines how samples outside the source are read.
#[derive(Clone, Copy)]
pub(super) struct BlurJob<'a> {
    pub(super) source: &'a TargetView,
    /// Frame position of the source's first texel.
    pub(super) source_origin: [f32; 2],
    pub(super) source_size: [f32; 2],
    /// The pixels the blur reads: `output` grown by the kernel's reach.
    pub(super) input: PixelRect,
    /// The pixels the blur produces, the size of its result.
    pub(super) output: PixelRect,
    /// Physical sigma per axis.
    pub(super) sigma: [f32; 2],
    pub(super) kernel_radii: Option<[u32; 2]>,
    pub(super) profile: BlurProfile,
    pub(super) tile_mode: incular_painting::TileMode,
    /// Unpremultiply after both Gaussian axes, matching Flutter's bounded blur.
    pub(super) opaque_normalization: bool,
    pub(super) downsample_factor: u32,
}

fn sampling_code(mode: incular_painting::TileMode) -> u32 {
    use incular_painting::TileMode;
    match mode {
        TileMode::Decal => 0,
        TileMode::Clamp => 1,
        TileMode::Repeated => 2,
        TileMode::Mirror => 3,
    }
}

fn exact_coverage_params(
    source_origin: [f32; 2],
    source_size: [f32; 2],
    output_size: [f32; 2],
    direction: [f32; 2],
    window: usize,
) -> GpuBlurParams {
    let impulse = coverage_mask_impulse(window);
    let divisor = window * window * (window | 1);
    let mut weights = [0.; BLUR_WEIGHT_SLOTS];
    weights[0] = divisor.div_ceil(2) as f32;
    for (dst, value) in weights[4..].iter_mut().zip(&impulse) {
        *dst = *value as f32;
    }
    GpuBlurParams {
        source_origin,
        source_size,
        output_size,
        direction,
        radius: (impulse.len() / 2) as u32,
        mode: EXACT_COVERAGE_MODE,
        sampling_mode: 0,
        _padding: ((1u64 << 32) as f64 / divisor as f64).round() as u32,
        weights,
    }
}

fn blur_params(
    source_origin: [f32; 2],
    source_size: [f32; 2],
    output_size: [f32; 2],
    direction: [f32; 2],
    kernel: &BlurKernel,
    sampling_mode: u32,
    opaque_normalization: bool,
) -> GpuBlurParams {
    GpuBlurParams {
        source_origin,
        source_size,
        output_size,
        direction,
        radius: kernel.pairs,
        mode: u32::from(opaque_normalization),
        sampling_mode,
        _padding: 0,
        weights: kernel.weights,
    }
}

/// Resample parameters: mode 1 samples bilinearly at `direction` source
/// pixels per output pixel, mode 3 box-averages `direction` x `direction`
/// source blocks.
fn resample_params(
    source_origin: [f32; 2],
    source_size: [f32; 2],
    output_size: [f32; 2],
    direction: [f32; 2],
    mode: u32,
    sampling_mode: u32,
) -> GpuBlurParams {
    GpuBlurParams {
        source_origin,
        source_size,
        output_size,
        direction,
        radius: 0,
        mode,
        sampling_mode,
        _padding: 0,
        weights: [0.; BLUR_WEIGHT_SLOTS],
    }
}

/// The cache-key bits of a color filter's stage.
fn stage_bits(filter: ColorFilter, source_opacity: f32) -> [u32; 7] {
    let ([stage, mode], color) = filter.stage().encoded();
    let [r, g, b, a] = color.map(f32::to_bits);
    [stage, mode, r, g, b, a, source_opacity.to_bits()]
}

// Impeller uses more than four prefilter taps at 1/8 and 1/16 resolution.
const MAX_BOUNDED_FOUR_TAP_FACTOR: u32 = 4;

// Flutter Impeller's ScaleSigma for Gaussian filters.
fn bounded_blur_sigma(sigma: f32) -> f32 {
    let sigma = sigma.min(500.);
    sigma * (1. - 0.0034 * sigma + 0.000_003_4 * sigma * sigma)
}

pub(super) fn bounded_source_params(
    bounds: BlurMaskBounds,
    source_origin: [f32; 2],
    source_size: [f32; 2],
    output_size: [f32; 2],
) -> GpuBlurParams {
    let [a, b, c, d, e, f] = bounds
        .local_from_device
        .coefficients()
        .map(|value| value as f32);
    let rect = bounds.rect;
    let mut weights = [0.; BLUR_WEIGHT_SLOTS];
    weights[..12].copy_from_slice(&[
        a,
        b,
        c,
        d,
        e,
        f,
        0.,
        0.,
        rect.origin.x,
        rect.origin.y,
        rect.origin.x + rect.size.width,
        rect.origin.y + rect.size.height,
    ]);
    GpuBlurParams {
        source_origin,
        source_size,
        output_size,
        direction: [1., 1.],
        radius: 0,
        mode: 5,
        sampling_mode: 0,
        _padding: 0,
        weights,
    }
}
