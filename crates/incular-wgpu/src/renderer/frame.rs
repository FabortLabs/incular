use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::surface::configure_surface;

/// Per-frame counts over one lowered batch list, gathered in a single pass.
/// Clip-gated counts skip batches clipped to `ClipState::Empty`.
#[derive(Default)]
struct FrameTally {
    rectangles: usize,
    glyphs: usize,
    images: usize,
    rounded: usize,
    paths: usize,
    stencil_masks: usize,
    composites: usize,
    needs_stencil: bool,
    has_destination_blend: bool,
    reads_destination_in_blend: bool,
}

/// A constant unbounded hard rectangle over the exact fresh target has
/// the same opaque working-space bytes as the attachment clear. Restrict
/// to the normalized eight-bit formats and integer device edges; no
/// antialias, transforms/slots, blending or partial-history assumptions.
fn first_opaque_fill(
    batches: &[DrawBatch],
    scale: f32,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> Option<wgpu::Color> {
    // Native D3D11 has a different clear path. Keep its established draw
    // until that backend has a byte-exact clear/readback proof as well.
    if cfg!(incular_d3d11)
        || !matches!(
            format,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
        )
    {
        return None;
    }
    let DrawBatch::Rectangles {
        clip: ClipState::Unbounded,
        instances,
        ..
    } = batches.first()?
    else {
        return None;
    };
    let first = instances.first()?;
    if first.color.alpha != 255
        || first.rect.origin != Offset::ZERO
        || first.rect.size.width * scale != width as f32
        || first.rect.size.height * scale != height as f32
    {
        return None;
    }
    let [r, g, b, _] = incular_painting::working_rgba(first.color);
    Some(wgpu::Color {
        r: f64::from(r),
        g: f64::from(g),
        b: f64::from(b),
        a: 1.,
    })
}

impl FrameTally {
    fn of(batches: &[DrawBatch]) -> Self {
        let mut tally = Self::default();
        for batch in batches {
            tally.record(batch);
        }
        tally
    }

    fn record(&mut self, batch: &DrawBatch) {
        self.needs_stencil |= matches!(
            batch,
            DrawBatch::StencilRRect { .. } | DrawBatch::StencilPath { .. }
        );
        self.has_destination_blend |= batch_reads_destination(batch);
        self.reads_destination_in_blend |= matches!(
            batch,
            DrawBatch::Blend { instance, .. }
                if instance.options[3] != PRECISE_OPACITY_RESTORE
        ) && batch_reads_destination(batch);
        match batch {
            DrawBatch::Rectangles {
                clip, instances, ..
            } if *clip != ClipState::Empty => {
                self.rectangles += instances.len();
            }
            DrawBatch::Glyphs {
                clip, instances, ..
            } if *clip != ClipState::Empty => self.glyphs += instances.len(),
            DrawBatch::Images {
                clip, instances, ..
            } if *clip != ClipState::Empty => self.images += instances.len(),
            DrawBatch::RoundedRects {
                clip, instances, ..
            } if *clip != ClipState::Empty => self.rounded += instances.len(),
            DrawBatch::StencilRRect { clip, .. } if *clip != ClipState::Empty => {
                self.rounded += 1;
                self.stencil_masks += 1;
            }
            DrawBatch::StencilPath { clip, more, .. } if *clip != ClipState::Empty => {
                self.paths += 1 + more.len();
                self.stencil_masks += 1;
            }
            DrawBatch::Path { clip, more, .. } if *clip != ClipState::Empty => {
                self.paths += 1 + more.len();
            }
            DrawBatch::Offscreen { clip, .. }
            | DrawBatch::RetainedLayerImage { clip, .. }
            | DrawBatch::Filtered { clip, .. }
            | DrawBatch::Shadow { clip, .. }
                if *clip != ClipState::Empty =>
            {
                self.composites += 1;
            }
            DrawBatch::Blend { clip, source, .. } if *clip != ClipState::Empty => {
                self.composites += source.instance_count();
            }
            _ => {}
        }
    }
}

/// The texture a frame draws into: the window surface's next image, or the
/// owned target of a renderer without a surface.
pub(super) enum FrameTexture {
    Surface(wgpu::SurfaceTexture),
    Headless(wgpu::Texture),
}

impl FrameTexture {
    fn texture(&self) -> &wgpu::Texture {
        match self {
            Self::Surface(frame) => &frame.texture,
            Self::Headless(texture) => texture,
        }
    }
}

pub(super) enum SurfaceAcquisition {
    Ready {
        frame: FrameTexture,
        reconfigure_after_present: bool,
    },
    Deferred(FrameSkipReason),
}

impl WgpuRenderer {
    pub(super) fn acquire_surface_texture(&mut self) -> Result<SurfaceAcquisition, RendererError> {
        let Some(native) = &self.window_gpu.native else {
            return Ok(match &self.window_gpu.headless_frame {
                Some(texture) => SurfaceAcquisition::Ready {
                    frame: FrameTexture::Headless(texture.clone()),
                    reconfigure_after_present: false,
                },
                None => SurfaceAcquisition::Deferred(FrameSkipReason::UnconfiguredSurface),
            });
        };
        #[cfg(incular_d3d11)]
        native.surface.check_configuration()?;
        // A driver can terminate during native acquisition/reconfiguration;
        // this scope contains no application's external-texture callbacks.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let _startup_journal = self.shared.startup_guard();
        let acquired = native.surface.get_current_texture();
        // The status→disposition mapping has exactly one definition
        // (`SurfaceAcquisitionStatus::disposition`, also driven by headless
        // tests); this match only binds frame textures and performs the
        // single permitted inline recovery per attempt.
        #[cfg(incular_d3d11)]
        let status = SurfaceAcquisitionStatus::of_native(&acquired);
        #[cfg(not(incular_d3d11))]
        let status = SurfaceAcquisitionStatus::of(&acquired);
        match status.disposition() {
            AcquisitionDisposition::Present {
                reconfigure_after_present,
            } => {
                let frame = match acquired {
                    wgpu::CurrentSurfaceTexture::Success(frame) => frame,
                    #[cfg(not(incular_d3d11))]
                    wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                    // The classifier yields Present solely for the two
                    // frame-carrying results above; anything else is an
                    // internal mismatch. Fail loudly rather than present
                    // emptiness as success.
                    _ => return Err(RendererError::SurfaceAcquisitionMismatch),
                };
                Ok(SurfaceAcquisition::Ready {
                    frame: FrameTexture::Surface(frame),
                    reconfigure_after_present,
                })
            }
            AcquisitionDisposition::Deferred(reason) => {
                match status {
                    // Outdated surfaces reconfigure inline; the deferred
                    // attempt acquires fresh. Configuring while a
                    // SurfaceTexture is outstanding would panic, but none
                    // exists on this path.
                    SurfaceAcquisitionStatus::Outdated => {
                        configure_surface(&native.surface, &self.device, &self.config);
                        self.presented_scene = None;
                    }
                    SurfaceAcquisitionStatus::Lost => {
                        let surface = self.shared.create_surface(native.target.clone())?;
                        #[cfg(all(windows, feature = "dx12"))]
                        if let Some(native) = &mut self.window_gpu.native {
                            native.composition = None;
                        }
                        self.window_gpu
                            .native
                            .as_mut()
                            .expect("native after acquisition")
                            .surface = surface;
                        self.refresh_surface_alpha_plan()?;
                        let native = self.window_gpu.native.as_ref();
                        configure_surface(
                            &native.expect("native after recovery").surface,
                            &self.device,
                            &self.config,
                        );
                        self.window_gpu.presentation.surface_lost();
                        self.presented_scene = None;
                    }
                    SurfaceAcquisitionStatus::Ready
                    | SurfaceAcquisitionStatus::ReadySuboptimal
                    | SurfaceAcquisitionStatus::Timeout
                    | SurfaceAcquisitionStatus::Occluded
                    | SurfaceAcquisitionStatus::Validation => {}
                }
                Ok(SurfaceAcquisition::Deferred(reason))
            }
            // A backend validation failure signals an error worth attending
            // to: fail through the error channel, never as empty success.
            AcquisitionDisposition::Failed => Err(RendererError::SurfaceValidation),
        }
    }

    pub(super) fn ensure_presentation_target(&mut self) {
        if self.presentation_target.as_ref().is_some_and(|target| {
            target.width == self.config.width
                && target.height == self.config.height
                && target.format == self.config.format
        }) {
            return;
        }
        self.presentation_target = Some(create_scene_target(
            &self.device,
            self.config.format,
            self.config.width,
            self.config.height,
            "incular native presentation scene target",
        ));
        self.counters.surface_present_target_creations += 1;
        self.counters.surface_present_cached_bytes = self
            .presentation_target
            .as_ref()
            .map_or(0, OffscreenTarget::bytes);
    }

    pub(super) fn present_straight_alpha_target(
        &mut self,
        target: &OffscreenTarget,
        frame_view: &wgpu::TextureView,
    ) -> Result<u32, RendererError> {
        self.ensure_composite_capacity(1);
        let instance = composite_instance(
            Placed::new(Offset::ZERO, self.config.width, self.config.height),
            Placed::new(Offset::ZERO, self.config.width, self.config.height),
            1.0,
            1.0,
        );
        let instance = self.upload_composite_instance(&instance);
        let bind_group = self
            .create_composite_bind_group(target, "incular straight-alpha presentation bind group");
        let mut encoder = self.command_encoder();
        self.graph.transfer(&target.color_view, frame_view);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("incular straight-alpha presentation pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: frame_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(self.straight_alpha_present_pipeline.get()?);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_vertex_buffer(0, self.mesh.slice(..));
        pass.set_vertex_buffer(1, self.composite_instances.slice(instance));
        pass.draw(0..6, 0..1);
        drop(pass);
        self.submit(encoder);
        self.counters.surface_present_conversion_passes += 1;
        Ok(1)
    }

    pub(super) fn ensure_destination_targets(&mut self, width: u32, height: u32) {
        let frame = self.counters.frames;
        if let Some(targets) = self
            .destination_targets
            .as_mut()
            .filter(|targets| targets.width == width && targets.height == height)
        {
            targets.last_used_frame = frame;
            self.counters.blend_target_reuses += 1;
            return;
        }
        self.destination_targets = Some(DestinationTargets {
            first: self.create_offscreen_target(
                width,
                height,
                "incular destination composition target A",
            ),
            second: None,
            width,
            height,
            last_used_frame: frame,
        });
        self.counters.blend_intermediate_target_creations += 1;
        self.note_destination_target_bytes();
    }

    /// Records what the frame destination targets hold now.
    pub(super) fn note_destination_target_bytes(&mut self) {
        let bytes = self
            .destination_targets
            .as_ref()
            .map_or(0, DestinationTargets::bytes);
        self.counters.blend_intermediate_cached_bytes = bytes;
        self.counters.blend_intermediate_peak_bytes =
            self.counters.blend_intermediate_peak_bytes.max(bytes);
    }

    /// The alternate target of a destination-reading composition, taken
    /// from the pool (or created) by the first blend that needs it.
    fn destination_alternate(&mut self, targets: &mut DestinationTargets) -> OffscreenTarget {
        if let Some(second) = &targets.second {
            return second.clone();
        }
        let second = if let Some(target) =
            self.offscreen_target_pool
                .take(targets.width, targets.height, self.config.format)
        {
            target
        } else {
            self.counters.blend_intermediate_target_creations += 1;
            self.create_offscreen_target(
                targets.width,
                targets.height,
                "incular destination composition target B",
            )
        };
        targets.second = Some(second.clone());
        second
    }

    /// Releases the destination-read ping-pong pair once no blend has used it
    /// for [`DESTINATION_TARGET_MAX_UNUSED_FRAMES`]: two full-size targets
    /// should not outlive the one transition or overlay that needed them.
    pub(super) fn evict_unused_destination_targets(&mut self) {
        let frame = self.counters.frames;
        if self.destination_targets.as_ref().is_some_and(|targets| {
            frame.saturating_sub(targets.last_used_frame) > DESTINATION_TARGET_MAX_UNUSED_FRAMES
        }) {
            self.destination_targets = None;
            self.counters.blend_intermediate_cached_bytes = 0;
        }
    }

    /// Copies `region` of `source` to the same place in `destination`.
    fn copy_color_region(
        &mut self,
        source: &OffscreenTarget,
        destination: &OffscreenTarget,
        region: PixelRect,
    ) {
        let origin = wgpu::Origin3d {
            x: region.x,
            y: region.y,
            z: 0,
        };
        let mut encoder = self.command_encoder();
        self.graph
            .transfer(&source.color_view, &destination.color_view);
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &source._color,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &destination._color,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: region.width,
                height: region.height,
                depth_or_array_layers: 1,
            },
        );
        self.submit(encoder);
    }

    pub(super) fn prepare_batch_capacity(&mut self, batches: BatchSpan<'_>) {
        self.ensure_rectangle_capacity(batches.count(count_rectangles));
        self.ensure_image_capacity(batches.count(count_images));
        self.ensure_composite_capacity(batches.count(count_composites));
        let rounded = batches.count(count_rounded);
        if rounded > self.rounded_rect_instance_capacity {
            self.rounded_rect_instance_capacity = rounded.next_power_of_two();
            self.rounded_rect_instances =
                create_rrect_buffer(&self.device, self.rounded_rect_instance_capacity);
        }
        let paths = batches.count(count_paths);
        if paths > self.path_instance_capacity {
            self.path_instance_capacity = paths.next_power_of_two();
            self.path_instances =
                create_path_instance_buffer(&self.device, self.path_instance_capacity);
        }
    }

    /// The stencil state that is active after `segment`, given the masks
    /// `active_start` open where it began.  Each ping-pong pass of a
    /// destination-promoted frame starts with a cleared stencil attachment,
    /// so masks pushed before a pass boundary have to be replayed ahead of
    /// the next painter segment.  The replay list contains only increment
    /// operations; balanced decrements in the segment itself still update
    /// the new pass's state normally.
    pub(super) fn advance_stencils(active: &mut Vec<DrawBatch>, segment: &[DrawBatch]) {
        for batch in segment {
            match batch {
                DrawBatch::StencilRRect {
                    increment: true, ..
                }
                | DrawBatch::StencilPath {
                    increment: true, ..
                } => active.push(batch.clone()),
                DrawBatch::StencilRRect {
                    increment: false, ..
                }
                | DrawBatch::StencilPath {
                    increment: false, ..
                } => {
                    let _ = active.pop();
                }
                _ => {}
            }
        }
    }

    /// Renders an ordered stream that contains destination-reading blend
    /// batches using two sampleable composition targets.  Every segment is
    /// painted into the first target.  Before a blend draw, the pixels it can
    /// cover are copied to the alternate target, and the blend shader samples
    /// them there.  This keeps the read and write textures distinct while
    /// preserving painter order and clip/stencil state, and a small blend
    /// never copies the rest of the frame.
    pub(super) fn render_destination_batches(
        &mut self,
        batches: &[DrawBatch],
        scale: f32,
        width: u32,
        height: u32,
        targets: &mut DestinationTargets,
        clear: wgpu::Color,
    ) -> Result<(u32, u32, u32), RendererError> {
        let mut first_pass = true;
        let mut segment_start = 0_usize;
        let mut draw_calls = 0_u32;
        let mut text_draw_calls = 0_u32;
        let mut passes = 0_u32;
        let mut active_stencils = Vec::new();
        let mut plans = self
            .plan_backdrops(batches, scale, width, height, clear)
            .into_iter();

        for (index, batch) in batches.iter().enumerate() {
            if !batch_reads_destination(batch) {
                continue;
            }
            let plan = if let DrawBatch::Backdrop { layer, group, .. } = batch {
                let plan = plans.next().expect("one plan per backdrop");
                if plan.is_idle() {
                    // Nothing the stage reads changed: its retained result is
                    // drawn by the `Filtered` batch that follows, and the
                    // pass is not split here.
                    self.counters.backdrop_results_reused += 1;
                    if let Some(entry) = self.effect_cache.get_mut(layer) {
                        entry.last_used_frame = self.counters.frames;
                    }
                    if let Some(group) = group {
                        self.render_backdrop_restore_group(*layer, group, scale)?;
                    }
                    continue;
                }
                Some(plan)
            } else {
                None
            };
            // The masks open at the previous boundary, then this segment's
            // own batches: borrowed in place, never copied.
            let painted = &batches[segment_start..index];
            // A load with no draws has no consumer-visible effect. Active
            // stencils are replayed by the actual blend or next segment;
            // the first clear, including before a snapshot, is mandatory.
            if first_pass || !painted.is_empty() {
                let segment = BatchSpan::new(&active_stencils, painted);
                let current = &targets.first;
                self.prepare_batch_capacity(segment);
                let bases = self.upload_instance_data(segment, scale, width, height);
                self.prepare_image_bind_groups(segment);
                let current_view = current.color_view.clone();
                let current_stencil =
                    self.offscreen_stencil(targets.width, targets.height, segment);
                let mut encoder = self.command_encoder();
                let (draws, text) = self.encode_batches(
                    &mut encoder,
                    &current_view,
                    current_stencil.as_ref(),
                    segment,
                    width,
                    height,
                    scale,
                    clear,
                    None,
                    !first_pass,
                    bases,
                )?;
                self.submit(encoder);
                draw_calls += draws;
                text_draw_calls += text;
                passes += 1;
                first_pass = false;
                Self::advance_stencils(&mut active_stencils, painted);
            }

            if let (
                DrawBatch::Backdrop {
                    layer,
                    sample,
                    op,
                    region,
                    group,
                },
                Some(plan),
            ) = (batch, plan)
            {
                // The target as painted so far is the backdrop. A later
                // batch restores the filtered copy or the isolated group.
                let current = targets.first.clone();
                self.execute_backdrop(
                    *layer,
                    *sample,
                    op.clone(),
                    *region,
                    plan,
                    &current,
                    width,
                    height,
                    scale,
                )?;
                if let Some(group) = group {
                    self.render_backdrop_restore_group(*layer, group, scale)?;
                }
                segment_start = index + 1;
                continue;
            }

            #[cfg(not(incular_d3d11))]
            if let DrawBatch::Blend { clip, instance, .. } = batch
                && instance.options[3] == PRECISE_OPACITY_RESTORE
            {
                let current = targets.first.clone();
                let (draws, text, copied) = self.render_precise_opacity_restore(
                    batch,
                    *clip,
                    *instance,
                    &active_stencils,
                    &current,
                    scale,
                )?;
                draw_calls += draws;
                text_draw_calls += text;
                passes += u32::from(copied);
                segment_start = index + 1;
                continue;
            }

            let Some(region) = blend_region(batch, scale, width, height) else {
                segment_start = index + 1;
                continue;
            };
            let current = targets.first.clone();
            let alternate = self.destination_alternate(targets);
            self.copy_color_region(&current, &alternate, region);
            let blend_segment = BatchSpan::new(&active_stencils, std::slice::from_ref(batch));
            self.prepare_batch_capacity(blend_segment);
            let bases = self.upload_instance_data(blend_segment, scale, width, height);
            self.prepare_image_bind_groups(blend_segment);
            let current_view = current.color_view.clone();
            let alternate_view = alternate.color_view.clone();
            let current_stencil =
                self.offscreen_stencil(targets.width, targets.height, blend_segment);
            let mut encoder = self.command_encoder();
            let (draws, text) = self.encode_batches(
                &mut encoder,
                &current_view,
                current_stencil.as_ref(),
                blend_segment,
                width,
                height,
                scale,
                wgpu::Color::TRANSPARENT,
                Some(&alternate_view),
                true,
                bases,
            )?;
            self.submit(encoder);
            draw_calls += draws;
            text_draw_calls += text;
            passes += 1;
            segment_start = index + 1;
        }

        if !first_pass && segment_start == batches.len() {
            return Ok((draw_calls, text_draw_calls, passes));
        }
        let trailing = BatchSpan::new(&active_stencils, &batches[segment_start..]);
        let current = &targets.first;
        self.prepare_batch_capacity(trailing);
        let bases = self.upload_instance_data(trailing, scale, width, height);
        self.prepare_image_bind_groups(trailing);
        let current_view = current.color_view.clone();
        let current_stencil = self.offscreen_stencil(targets.width, targets.height, trailing);
        let mut encoder = self.command_encoder();
        let (draws, text) = self.encode_batches(
            &mut encoder,
            &current_view,
            current_stencil.as_ref(),
            trailing,
            width,
            height,
            scale,
            clear,
            None,
            !first_pass,
            bases,
        )?;
        self.submit(encoder);
        draw_calls += draws;
        text_draw_calls += text;
        passes += 1;
        Ok((draw_calls, text_draw_calls, passes))
    }

    /// Renders the byte-exact restoration in place. Only the receiving
    /// device pixels are copied out; neighboring content stays in the
    /// original target and no full-frame ping-pong texture is needed.
    #[cfg(not(incular_d3d11))]
    fn render_precise_opacity_restore(
        &mut self,
        batch: &DrawBatch,
        clip: ClipState,
        instance: GpuCompositeInstance,
        stencils: &[DrawBatch],
        current: &OffscreenTarget,
        scale: f32,
    ) -> Result<(u32, u32, bool), RendererError> {
        let (width, height) = (self.target_width, self.target_height);
        let Some(visible) = clip_device_region(clip, scale, width, height) else {
            return Ok((0, 0, false));
        };
        // These quads come from a device-rounded offscreen allocation.
        let [x, y, w, h] = instance.rect;
        let dx = |x: f32| (((x + 1.) * 0.5 * width as f32).round()) as u32;
        let dy = |y: f32| (((1. - y) * 0.5 * height as f32).round()) as u32;
        let x0 = dx(x).max(visible.x);
        let y0 = dy(y).max(visible.y);
        let x1 = dx(x + w).min(visible.right());
        let y1 = dy(y + h).min(visible.bottom());
        if x1 <= x0 || y1 <= y0 {
            return Ok((0, 0, false));
        }
        let (copy_width, copy_height) = (x1 - x0, y1 - y0);
        let snapshot = self.take_effect_temp(copy_width, copy_height);
        let mut batch = batch.clone();
        let DrawBatch::Blend { instance, .. } = &mut batch else {
            unreachable!("an opacity restore is a blend");
        };
        instance.color = [x0 as f32, y0 as f32, 0., 0.];
        instance.options[1] = copy_width as f32;
        instance.options[2] = copy_height as f32;
        let span = BatchSpan::new(stencils, std::slice::from_ref(&batch));
        self.prepare_batch_capacity(span);
        let bases = self.upload_instance_data(span, scale, width, height);
        self.prepare_image_bind_groups(span);
        let stencil = self.offscreen_stencil(current.width, current.height, span);
        let mut encoder = self.command_encoder();
        self.graph
            .transfer(&current.color_view, &snapshot.color_view);
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &current._color,
                mip_level: 0,
                origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &snapshot._color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: copy_width,
                height: copy_height,
                depth_or_array_layers: 1,
            },
        );
        let rendered = self.encode_batches(
            &mut encoder,
            &current.color_view,
            stencil.as_ref(),
            span,
            width,
            height,
            scale,
            wgpu::Color::TRANSPARENT,
            Some(&snapshot.color_view),
            true,
            bases,
        );
        if rendered.is_ok() {
            self.submit(encoder);
            self.counters.opacity_restore_destination_texels +=
                u64::from(copy_width) * u64::from(copy_height);
        }
        self.recycle_effect_temp(snapshot);
        rendered.map(|(draws, text)| (draws, text, true))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "composition present threads the target, placement and parent size explicitly"
    )]
    pub(super) fn present_composition_target(
        &mut self,
        target: &OffscreenTarget,
        frame_view: &wgpu::TextureView,
        target_origin: Offset,
        target_width: u32,
        target_height: u32,
        parent_width: u32,
        parent_height: u32,
        scale: f32,
    ) -> Result<u32, RendererError> {
        self.ensure_composite_capacity(1);
        let instance = composite_instance(
            Placed::new(target_origin, target_width, target_height),
            Placed::new(Offset::ZERO, parent_width, parent_height),
            scale,
            1.,
        );
        let instance = self.upload_composite_instance(&instance);
        let bind_group = self.create_composite_bind_group(
            target,
            "incular destination composition presentation bind group",
        );
        let mut encoder = self.command_encoder();
        self.graph.transfer(&target.color_view, frame_view);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("incular destination composition presentation pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: frame_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(self.composite_pipeline.get_for(false)?);
        #[cfg(not(incular_d3d11))]
        pass.set_bind_group(1, &self.no_soft_clip.group, &[0]);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_vertex_buffer(0, self.mesh.slice(..));
        pass.set_vertex_buffer(1, self.composite_instances.slice(instance));
        pass.draw(0..6, 0..1);
        drop(pass);
        self.submit(encoder);
        Ok(1)
    }
    pub fn render(
        &mut self,
        list: &DisplayList,
        scale_factor: f64,
    ) -> Result<FrameOutcome, RendererError> {
        self.render_with_budget(
            list,
            scale_factor,
            PrefetchBudget::for_surface(self.window_gpu.native.is_some()),
        )
    }

    /// Presents as in [`Self::render`], yielding optional glyph and image preparation
    /// to the host's deadline and any queued frames.
    pub fn render_with_budget(
        &mut self,
        list: &DisplayList,
        scale_factor: f64,
        budget: PrefetchBudget<'_>,
    ) -> Result<FrameOutcome, RendererError> {
        // Only a run loop empties a thread's autorelease pool by itself, and
        // the compositor thread has none: what Metal and Core Animation
        // autorelease in a frame would stay until the app ends.
        #[cfg(target_vendor = "apple")]
        return objc2::rc::autoreleasepool(|_| self.render_frame(list, scale_factor, budget));
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            let result = self.render_frame(list, scale_factor, budget);
            if matches!(result, Ok(FrameOutcome::Presented(_))) {
                self.shared.note_startup_presented();
            } else if let Err(error) = &result
                && self.shared.try_alternate_startup_backend(error, false)
            {
                // Give up this device deliberately. Both native hosts
                // already replace a lost context without replacing app
                // state, windows, focus or runtime/simulation waiters.
                self.shared.gpu().lose();
                return Err(RendererError::DeviceLost);
            }
            result
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
        self.render_frame(list, scale_factor, budget)
    }

    fn render_frame(
        &mut self,
        list: &DisplayList,
        scale_factor: f64,
        budget: PrefetchBudget<'_>,
    ) -> Result<FrameOutcome, RendererError> {
        #[cfg(not(incular_d3d11))]
        if self.scroll_reuse.enabled {
            self.scroll_reuse.begin();
        }
        if self.shared.inner.gpu.is_lost() {
            #[cfg(not(incular_d3d11))]
            self.scroll_reuse.invalidate();
            // Recording on it would only collect validation errors.
            return Err(RendererError::DeviceLost);
        }
        let _recording = self.shared.start_recording();
        let prior = self.counters.frames;
        let result = self.with_batch_scratch(|renderer| {
            #[cfg(all(windows, feature = "dx12"))]
            let result = renderer.render_with_native_animation(list, scale_factor);
            #[cfg(not(all(windows, feature = "dx12")))]
            let result = renderer.render_composited(list, scale_factor, None);
            result
        });
        // Passes a failed frame recorded still run: caches may already
        // name the targets they fill.
        self.flush_commands();
        // A failed/skipped frame may already have admitted shared glyph masks.
        // Make their uploads observable to other windows and release CPU staging.
        self.shared.flush_glyph_uploads();
        if result.is_err() {
            self.frame_pinned_glyph_pages.clear();
            self.shared.release_glyph_frame_protection();
        }
        if !matches!(
            result,
            Ok(FrameOutcome::Presented(_) | FrameOutcome::Unchanged)
        ) && self.shared.inner.gpu.is_lost()
        {
            // Whatever went wrong, only a new device helps.
            #[cfg(not(incular_d3d11))]
            self.scroll_reuse.invalidate();
            return Err(RendererError::DeviceLost);
        }
        #[cfg(not(incular_d3d11))]
        if self.scroll_reuse.enabled {
            match &result {
                Ok(outcome) => self.scroll_reuse.finish(outcome),
                Err(_) => {
                    self.scroll_reuse.invalidate();
                }
            }
        }
        let outcome = result?;
        match &outcome {
            FrameOutcome::Presented(stats) => {
                debug_assert!(stats.presented);
                self.window_gpu.presentation.record_present();
            }
            FrameOutcome::Unchanged => self.window_gpu.presentation.record_unchanged(),
            FrameOutcome::Skipped(_) => {
                self.window_gpu.presentation.record_skipped();
            }
        }
        if !matches!(outcome, FrameOutcome::Skipped(_)) {
            self.run_frame_tail(list, normalized_scale(scale_factor), budget);
        }
        if prior != self.counters.frames {
            self.settle_view_budget(true);
        }
        Ok(outcome)
    }
    pub(super) fn with_batch_scratch<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let Some(scratch) = self.batch_scratch.take() else {
            // A nested capture on the active renderer uses the same pool.
            return f(self);
        };
        let scope = crate::batch_vecs::ScratchScope::enter(scratch);
        let result = f(self);
        self.batch_scratch = Some(scope.finish());
        result
    }

    pub(super) fn render_composited(
        &mut self,
        list: &DisplayList,
        scale_factor: f64,
        detached: Option<wgpu::SurfaceTexture>,
    ) -> Result<FrameOutcome, RendererError> {
        // Includes source retirement for this scene in the frame's counters.
        let before = self.counters;
        self.release_opacity_sources(list.retired_opacity_sources());
        // These entries refer only to the previously submitted display list.
        // Reuse the allocations, never their pixels or occurrence identity.
        let canvas_group_count = std::mem::take(&mut self.canvas_group_count);
        for index in 0..canvas_group_count {
            let layer = incular_painting::LayerId::canvas_group(index);
            self.release_opacity_sources(&[layer]);
            if let Some(entry) = self.effect_cache.remove(&layer) {
                self.remove_effect_cache_bytes(entry.bytes);
                self.offscreen_target_pool.recycle(entry.target);
            }
        }
        if !self.retained_layer_images.is_empty() {
            self.retained_layer_images
                .retain(|_, image| image.is_live());
        }
        if !self.window_gpu.presentation.configured {
            // Still driven but presenting nothing (zero-size surface): no
            // frame advances, so age eviction cannot run — but stale shared
            // generations can still be released safely here.
            self.reclaim_stale_textures();
            return Ok(FrameOutcome::Skipped(FrameSkipReason::UnconfiguredSurface));
        }
        let scale = normalized_scale(scale_factor);
        // The surface already shows this exact scene at this scale: skip
        // lowering, uploads, encoding and presentation entirely. That holds
        // for retained layer images too, which are immutable recordings. A
        // capture needs a frame to read back, so it always renders.
        let slots = list.slot_table();
        let scene = list.revision().map(|revision| {
            (
                revision,
                scale,
                slots.map(incular_painting::SlotTable::revision),
            )
        });
        if scene.is_some() && scene == self.presented_scene && !self.capture_requested {
            return Ok(FrameOutcome::Unchanged);
        }
        // Until this frame presents, the surface's contents are not known.
        self.presented_scene = None;
        let lowered = LoweredScene {
            revision: list.revision(),
            scale,
            width: self.config.width,
            height: self.config.height,
            textures: self.shared.texture_eviction_revision(),
        };
        // Only ordinary window passes retain a lowering. Its immutable
        // commands were already checked, including all nested pictures.
        // Reinstall the key only after the frame succeeds.
        let same_lowering = self.slots.key.take() == Some(lowered);
        let promote_destination = !same_lowering
            && list.may_read_destination()
            && commands_have_destination_blend(list.commands());
        let (target_origin, target_width, target_height) =
            if promote_destination && self.background_color.alpha == 0 {
                destination_composition_scope(
                    list,
                    scale,
                    self.scene_origin,
                    self.config.width,
                    self.config.height,
                )
            } else {
                (self.scene_origin, self.config.width, self.config.height)
            };
        self.target_width = target_width;
        self.target_height = target_height;
        self.target_origin = target_origin;
        let prepare_started = incular_core::time::Instant::now();
        // The scene only moved or faded slots since the last lowering: draw
        // its batches again with a new slot table.
        let reuse = same_lowering && self.slots.prepare(slots, scale, prepare_started);
        let mut batches = if reuse {
            self.counters.slot_table_frames += 1;
            std::mem::take(&mut self.slots.batches)
        } else {
            #[cfg(not(incular_d3d11))]
            self.soft_clips.clear();
            self.offscreen_target_pool.begin_frame(
                self.counters.frames,
                self.config.width as usize * self.config.height as usize * 4,
            );
            self.begin_backdrop_frame();
            if list.has_layer_images() {
                self.prepare_retained_layer_images(
                    list.commands(),
                    slots
                        .is_none()
                        .then_some(super::layer_images::LayerImageVisibility {
                            transform: Transform::translation(Offset::new(
                                -target_origin.x,
                                -target_origin.y,
                            )),
                            scale,
                            width: target_width,
                            height: target_height,
                        }),
                )?;
            }
            if let Some(sources) = &mut self.draw_sources {
                sources.clear();
            }
            self.slots.begin_lowering(slots, prepare_started);
            self.lowering_slot = 0;
            self.glyph_prefetch.begin_lowering();
            let batches = self.lower_commands(
                list.commands(),
                scale,
                Transform::translation(Offset::new(-target_origin.x, -target_origin.y)),
                ClipState::Unbounded,
            );
            self.glyph_prefetch.end_lowering();
            self.lowering_slot = 0;
            self.slots.prepare_lowered(slots, scale, prepare_started);
            batches?
        };
        #[cfg(not(incular_d3d11))]
        self.ensure_slot_page();
        self.counters.slot_table_upload_bytes += self.slots.write(
            &mut self.uploads,
            &self.queue,
            &self.slot_buffer,
            #[cfg(not(incular_d3d11))]
            &self.slot_page,
        );
        let mut tally = FrameTally::of(&batches);
        // Only a new full direct window pass. Its batches will be recycled
        // rather than kept with a slot table, and no destination/stencil
        // signatures or draw-source attribution can observe the elision.
        let folded_clear = if !reuse
            && slots.is_none()
            && self.slots.lowered.len() <= 1
            && !promote_destination
            && !tally.has_destination_blend
            && !tally.needs_stencil
            && target_origin == self.scene_origin
            && target_width == self.config.width
            && target_height == self.config.height
            && self.draw_sources.is_none()
        {
            first_opaque_fill(
                &batches,
                scale,
                target_width,
                target_height,
                self.config.format,
            )
        } else {
            None
        };
        let mut omit_prefix = 0;
        if folded_clear.is_some() {
            let DrawBatch::Rectangles { instances, .. } = &mut batches[0] else {
                unreachable!("proved first fill")
            };
            tally.rectangles -= 1;
            if instances.len() == 1 {
                omit_prefix = 1;
            } else {
                // Keep later rectangles in order and preserve a conservative
                // bound. This fresh, direct-only batch is not retained.
                instances.remove(0);
            }
        }
        let retained = if tally.stencil_masks == 2 && !tally.has_destination_blend {
            self.enclosing_mask(&batches, target_width, target_height, scale)
        } else {
            None
        };
        // Trim only this frame's borrowed span. The retained scene still
        // needs the complete mask pair if its attachment is later evicted.
        let draws = if let Some((mask, hit)) = &retained {
            let omitted = 1 + usize::from(*hit);
            tally.stencil_masks -= omitted;
            tally.paths -= omitted * mask.instances();
            &batches[usize::from(*hit)..batches.len() - 1]
        } else {
            &batches[omit_prefix..]
        };
        let FrameTally {
            rectangles,
            glyphs,
            images,
            rounded,
            paths,
            stencil_masks,
            composites,
            needs_stencil,
            has_destination_blend,
            reads_destination_in_blend,
        } = tally;
        let path_draws_this_frame = paths;
        let rectangle_reallocated = self.ensure_rectangle_capacity(rectangles);
        let glyph_allocations = self.counters.glyph_instance_buffer_reallocations;
        let image_reallocated = self.ensure_image_capacity(images);
        let _composite_reallocated = self.ensure_composite_capacity(composites);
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
        let frame_batches = BatchSpan::from(draws);
        // A reused lowering changes only the slot uniforms. An enclosing
        // stencil cache can omit different draws, so keep packing that case.
        let frame_bases = if reuse && retained.is_none() && self.reuse_window_instances() {
            [0; 6]
        } else {
            let remember = retained.is_none()
                && self.slots.lowered.len() > 1
                && self.instance_cursor.iter().all(|(_, end)| *end == 0);
            let bases = self.upload_instance_data(
                frame_batches,
                scale,
                self.target_width,
                self.target_height,
            );
            self.retained_instance_bytes =
                remember.then(|| self.instance_cursor.each_ref().map(|(_, end)| *end));
            bases
        };
        let glyph_reallocated =
            self.counters.glyph_instance_buffer_reallocations != glyph_allocations;
        self.prepare_image_bind_groups(frame_batches);
        let prepare_us = us_since(prepare_started);
        let encode_started = incular_core::time::Instant::now();
        self.submit_us = 0;
        #[cfg(feature = "gpu-profiling")]
        {
            self.profiler_next_pass = self.gpu_timing_supported();
        }
        let (frame, reconfigure_after_present) = match detached {
            Some(frame) => (FrameTexture::Surface(frame), false),
            None => match self.acquire_surface_texture()? {
                SurfaceAcquisition::Ready {
                    frame,
                    reconfigure_after_present,
                } => (frame, reconfigure_after_present),
                SurfaceAcquisition::Deferred(reason) => {
                    return Ok(FrameOutcome::Skipped(reason));
                }
            },
        };
        let view = frame
            .texture()
            .create_view(&wgpu::TextureViewDescriptor::default());
        let presentation_target = if self.alpha_plan.requires_straight_alpha_conversion() {
            self.ensure_presentation_target();
            self.presentation_target.clone()
        } else {
            None
        };
        let scene_view = presentation_target
            .as_ref()
            .map_or(&view, |target| &*target.color_view)
            .clone();
        // The presentation target is surface-sized, so it shares the window
        // stencil, allocated only when this frame draws clip masks straight
        // into the scene. A destination-promoted frame clips in its own
        // composition targets and never touches the window stencil.
        let scene_stencil = (needs_stencil && !has_destination_blend)
            .then(|| self.window_stencil_pass(retained.as_ref()));
        // Backdrop filters copy what they read out of the target, and only
        // a blend that samples the destination needs a second texture to
        // write into. A frame with backdrops alone therefore composes in
        // place, in the scene target itself, when that target can be copied
        // from and the composition covers it: no surface-sized intermediate
        // and no pass to present it.
        let composes_in_place = has_destination_blend
            && !reads_destination_in_blend
            && target_origin == self.scene_origin
            && target_width == self.config.width
            && target_height == self.config.height
            && (presentation_target.is_some()
                || self.config.usage.contains(wgpu::TextureUsages::COPY_SRC));
        let (mut draw_calls, _text_draw_calls) = if composes_in_place {
            let first = presentation_target
                .clone()
                .unwrap_or_else(|| OffscreenTarget {
                    _color: frame.texture().clone(),
                    color_view: TargetView::transient(view.clone()),
                    width: target_width,
                    height: target_height,
                    format: self.config.format,
                });
            let mut targets = DestinationTargets {
                first,
                second: None,
                width: target_width,
                height: target_height,
                last_used_frame: self.counters.frames,
            };
            let (draws, text, passes) = self.render_destination_batches(
                &batches,
                scale,
                target_width,
                target_height,
                &mut targets,
                self.scene_background_clear(),
            )?;
            // The first pass is the frame's own; the rest are the extra
            // passes each backdrop boundary starts.
            self.counters.offscreen_render_passes += u64::from(passes.saturating_sub(1));
            (draws, text)
        } else if has_destination_blend {
            // A destination-read blend promotes only this composition scope;
            // ordinary SrcOver frames continue through the direct surface
            // path above.
            self.ensure_destination_targets(target_width, target_height);
            let mut targets = self
                .destination_targets
                .take()
                .expect("destination targets after ensure");
            let rendered = self.render_destination_batches(
                &batches,
                scale,
                target_width,
                target_height,
                &mut targets,
                self.scene_background_clear(),
            );
            let (draws, text, passes) = match rendered {
                Ok(result) => result,
                Err(error) => {
                    self.destination_targets = Some(targets);
                    return Err(error);
                }
            };
            self.counters.full_frame_intermediate_passes += 1;
            self.counters.offscreen_render_passes += u64::from(passes);
            let final_target = targets.first.clone();
            self.destination_targets = Some(targets);
            self.note_destination_target_bytes();
            let present_draw = self.present_composition_target(
                &final_target,
                &scene_view,
                target_origin - self.scene_origin,
                target_width,
                target_height,
                self.config.width,
                self.config.height,
                scale,
            )?;
            (draws + present_draw, text)
        } else {
            let mut encoder = self.command_encoder();
            #[cfg(not(incular_d3d11))]
            let result = if self.scroll_reuse.enabled
                && slots.is_some()
                && retained.is_none()
                && scene_stencil.is_none()
                && presentation_target.is_none()
                && !reconfigure_after_present
                && target_origin == self.scene_origin
            {
                self.encode_scroll_frame(
                    &mut encoder,
                    frame.texture(),
                    &scene_view,
                    &mut batches,
                    list,
                    lowered,
                    reuse,
                    scale,
                    target_width,
                    target_height,
                    frame_bases,
                )?
            } else {
                self.encode_batches(
                    &mut encoder,
                    &scene_view,
                    scene_stencil.as_ref(),
                    frame_batches,
                    target_width,
                    target_height,
                    scale,
                    folded_clear.unwrap_or_else(|| self.scene_background_clear()),
                    None,
                    false,
                    frame_bases,
                )?
            };
            #[cfg(incular_d3d11)]
            let result = self.encode_batches(
                &mut encoder,
                &scene_view,
                scene_stencil.as_ref(),
                frame_batches,
                target_width,
                target_height,
                scale,
                folded_clear.unwrap_or_else(|| self.scene_background_clear()),
                None,
                false,
                frame_bases,
            )?;
            self.submit(encoder);
            result
        };
        if let Some(target) = presentation_target.as_ref() {
            draw_calls += self.present_straight_alpha_target(target, &view)?;
        }
        // Drawing has now been lowered, including any application-owned
        // GpuTextureSource calls. Only mark the final native GPU submission
        // and presentation -- never run application code inside this lease.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let startup_journal = self.shared.startup_guard();
        // External consumer: the presented surface is never an alias
        // candidate. Native synchronous capture joins this final prefix.
        self.graph.begin();
        self.graph.read(&view);
        if self.capture_requested {
            self.last_capture = Some(self.capture_surface_texture(frame.texture()));
            self.capture_requested = false;
        }
        // Also runs when capture is unsupported or recording failed.
        self.flush_commands();
        if let Some((mask, _)) = retained {
            self.window_gpu
                .stencil
                .as_mut()
                .expect("direct stencil pass")
                .coverage = Some(mask);
        }
        if let Some(gate) = &self.present_gate {
            gate.pass(|| {
                #[cfg(incular_d3d11)]
                self.queue.start();
            });
        }
        let present_started = incular_core::time::Instant::now();
        match frame {
            #[cfg(incular_d3d11)]
            FrameTexture::Surface(frame) => self.queue.present(frame)?,
            #[cfg(not(incular_d3d11))]
            FrameTexture::Surface(frame) => self.queue.present(frame),
            // Nothing to present; the readback above, if any, has the pixels.
            FrameTexture::Headless(_) => {}
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        drop(startup_journal);
        let present_us = us_since(present_started);
        if reconfigure_after_present {
            #[cfg(not(incular_d3d11))]
            self.scroll_reuse.invalidate();
            if let Some(native) = &self.window_gpu.native {
                configure_surface(&native.surface, &self.device, &self.config);
            }
        } else {
            // A frame of a running slot animation is not the scene at rest.
            self.presented_scene =
                scene.filter(|_| !slots.is_some_and(|table| table.is_animating(prepare_started)));
        }
        #[cfg(feature = "gpu-profiling")]
        if self.gpu_timing_supported() {
            // wgpu-profiler drops the newest pending frame when its bounded
            // queue is full; mirror that bookkeeping for the frame ids kept
            // alongside the profiler results.
            if self.profiler_frames.len() >= 3 {
                self.profiler_frames.pop_back();
            }
            self.gpu_profiler
                .end_frame()
                .map_err(|error| RendererError::GpuProfiler(error.to_string()))?;
            self.profiler_frames
                .push_back(self.counters.frames.saturating_add(1));
            self.pump_gpu_profiler();
        }
        // Encoding is the frame's recording time; submitting is the time in
        // `queue.submit` plus presentation. They no longer overlap, so
        // adding the phases counts each microsecond once.
        let submit_us = self.submit_us.saturating_add(present_us);
        let encode_us = us_since(encode_started).saturating_sub(submit_us);
        // Keep the batches while a later frame could redraw them with only
        // the slot table changed.
        if scene.is_some()
            && !promote_destination
            && !has_destination_blend
            && !reconfigure_after_present
            && self.slots.lowered.len() > 1
        {
            crate::batch_vecs::recycle(std::mem::replace(&mut self.slots.batches, batches));
            self.slots.key = Some(lowered);
        } else {
            crate::batch_vecs::recycle(batches);
            self.slots.key = None;
        }
        // A redrawn frame used no resource the lowered one did not: the
        // resources age by lowered frames, so the kept batches stay valid.
        if !reuse {
            self.counters.frames += 1;
            // Report this frame's image use to the shared owner (batched,
            // generation-checked) and drop locally stale entries before the
            // age-based eviction below. Submitted work stays valid through the
            // wgpu lifetime contract.
            self.sync_shared_textures();
            // Frame-pinned atlas pages protected this frame's emitted batches
            // from shared eviction; submission is done, so release the pins.
            self.frame_pinned_glyph_pages.clear();
            self.shared.release_glyph_frame_protection();
            self.evict_unused_images();
            self.evict_unused_path_meshes();
            self.evict_unused_gradients();
            self.evict_offscreen_cache();
            self.offscreen_target_pool
                .evict_unused(self.counters.frames, OFFSCREEN_POOL_MAX_UNUSED_FRAMES);
            self.offscreen_stencils
                .evict_unused(self.counters.frames, OFFSCREEN_STENCIL_MAX_UNUSED_FRAMES);
            self.clip_stacks.expire(self.counters.frames);
            self.evict_unused_destination_targets();
            self.plan_instance_trims();
            self.picture_batches.end_frame(self.counters.frames);
        }
        self.uploads.presented();
        self.instance_gpu_last = std::mem::take(&mut self.instance_gpu_peak);
        self.idle_trim_at = Some(Instant::now() + IDLE_TRIM_DELAY);
        self.counters.rectangle_instances += rectangles as u64;
        self.counters.glyph_instances += glyphs as u64;
        self.counters.image_instances += images as u64;
        let after = self.counters;
        let mut draw_breakdown = after.draw_breakdown.since(before.draw_breakdown);
        draw_breakdown.effects = (after.draw_calls - before.draw_calls)
            .max(u64::from(draw_calls))
            .saturating_sub(draw_breakdown.total());
        Ok(FrameOutcome::Presented(RenderStats {
            draw_calls: u32::try_from(draw_breakdown.total()).unwrap_or(u32::MAX),
            draw_breakdown,
            rectangle_instances: rectangles as u32,
            glyph_instances: glyphs as u32,
            image_instances: images as u32,
            buffer_reallocated: rectangle_reallocated,
            glyph_buffer_reallocated: glyph_reallocated,
            image_buffer_reallocated: image_reallocated,
            presented: true,
            rounded_rect_instances: rounded as u32 + stencil_masks as u32,
            path_draws: path_draws_this_frame as u32,
            render_passes: 1
                + (after.scroll_extra_passes - before.scroll_extra_passes) as u32
                + (after.clip_stack_extra_passes - before.clip_stack_extra_passes) as u32
                + (after.offscreen_render_passes - before.offscreen_render_passes) as u32
                + (after.surface_present_conversion_passes
                    - before.surface_present_conversion_passes) as u32,
            path_triangles: (after.path_triangles - before.path_triangles) as u32,
            upload_bytes: after.buffer_upload_bytes - before.buffer_upload_bytes,
            texture_upload_bytes: after.texture_upload_bytes - before.texture_upload_bytes,
            queue_submissions: (after.queue_submissions - before.queue_submissions) as u32,
            prepare_us,
            encode_us,
            submit_us,
            pipelines_created: (after.total_pipeline_creations()
                - before.total_pipeline_creations()) as u32,
        }))
    }
}

/// The pixels a blend that samples the destination can cover, and so read:
/// its quad within its clip, or `None` when no pixel is. The margin covers
/// rounding of the quad's edges and a filtered read at a pixel's center.
fn blend_region(batch: &DrawBatch, scale: f32, width: u32, height: u32) -> Option<PixelRect> {
    let DrawBatch::Blend { clip, instance, .. } = batch else {
        return None;
    };
    let visible = clip_device_region(*clip, scale, width, height)?;
    let [x, y, w, h] = instance.rect;
    let across = |x: f32| (x + 1.) * 0.5 * width as f32;
    let down = |y: f32| (1. - y) * 0.5 * height as f32;
    // Float casts saturate, so an edge outside the target lands on its rim.
    let x0 = ((across(x).floor() - 1.) as u32).max(visible.x.saturating_sub(1));
    let y0 = ((down(y).floor() - 1.) as u32).max(visible.y.saturating_sub(1));
    let x1 = ((across(x + w).ceil() + 1.) as u32).min((visible.right() + 1).min(width));
    let y1 = ((down(y + h).ceil() + 1.) as u32).min((visible.bottom() + 1).min(height));
    (x1 > x0 && y1 > y0).then(|| PixelRect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/clear_fold.rs"]
mod tests;
