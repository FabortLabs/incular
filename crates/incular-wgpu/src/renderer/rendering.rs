use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

use super::frame_commands::CommandLease;

/// Staging capacity a stream keeps however little the last upload used.
pub(super) const STAGING_RETAIN_BYTES: usize = 256 * 1024;

fn glyph_bytes(count: usize, snapped: bool) -> usize {
    count
        * if snapped {
            size_of::<GpuSnappedGlyph>()
        } else {
            size_of::<GpuGlyphInstance>()
        }
}

/// Move past one non-empty batch without issuing draws. Shared by clip
/// planning and the empty pixel-scissor path so stream strides agree.
pub(super) fn advance_streams(batch: &DrawBatch, bases: &mut [u64; 6]) {
    match batch {
        DrawBatch::Rectangles { instances, .. } => {
            bases[0] += (instances.len() * std::mem::size_of::<GpuInstance>()) as u64;
        }
        DrawBatch::Glyphs {
            instances, snapped, ..
        } => {
            bases[1] += glyph_bytes(instances.len(), *snapped) as u64;
        }
        DrawBatch::Images { instances, .. } => {
            bases[2] += (instances.len() * std::mem::size_of::<GpuImageInstance>()) as u64;
        }
        DrawBatch::RoundedRects {
            gradient,
            instances,
            ..
        } => {
            bases[3] += rrect_batch_bytes(*gradient, instances.len());
        }
        DrawBatch::Path { more, .. } => {
            bases[4] += ((1 + more.len()) * std::mem::size_of::<GpuPathInstance>()) as u64;
        }
        DrawBatch::StencilPath { more, .. } => {
            bases[4] += ((1 + more.len()) * std::mem::size_of::<GpuPathInstance>()) as u64;
        }
        DrawBatch::StencilRRect { .. } => {
            bases[3] += std::mem::size_of::<GpuRRectInstance>() as u64;
        }
        DrawBatch::Offscreen { .. } | DrawBatch::RetainedLayerImage { .. } => {
            bases[5] += std::mem::size_of::<GpuCompositeInstance>() as u64;
        }
        DrawBatch::Filtered { .. } | DrawBatch::Shadow { .. } => {
            bases[5] += std::mem::size_of::<GpuCompositeInstance>() as u64;
        }
        DrawBatch::Blend { source, .. } => {
            bases[5] +=
                (source.instance_count() * std::mem::size_of::<GpuCompositeInstance>()) as u64;
        }
        DrawBatch::Backdrop { .. } => {}
    }
}

// Only the prefix of the upload shadow still present is considered
// known by append_stream. Staging itself is cleared on every fill.
fn shrink_stream(data: &mut Vec<u8>, target: usize) {
    data.truncate(target);
    data.shrink_to(target);
}

impl WgpuRenderer {
    /// The square and rounded pipelines for a rounded-rectangle batch: solid
    /// batches read compact instances.
    fn rrect_pipelines(
        &self,
        gradient: Option<GradientId>,
    ) -> (&DeferredPipeline, &DeferredPipeline) {
        if gradient.is_none() {
            (
                &self.solid_square_rect_pipeline,
                &self.solid_rounded_rect_pipeline,
            )
        } else {
            (&self.square_rect_pipeline, &self.rounded_rect_pipeline)
        }
    }
    fn glyph_pipeline(&self, clear: bool, snapped: bool) -> &DeferredPipeline {
        match (clear, snapped) {
            (true, true) => &self.snapped_clear_text_pipeline,
            (false, true) => &self.snapped_text_pipeline,
            (true, false) => &self.clear_text_pipeline,
            (false, false) => &self.text_pipeline,
        }
    }

    pub(super) fn ensure_rectangle_capacity(&mut self, required: usize) -> bool {
        if required <= self.instance_capacity {
            return false;
        }
        self.instance_capacity = required.next_power_of_two();
        self.instances = create_instance_buffer(&self.device, self.instance_capacity);
        self.counters.buffer_reallocations += 1;
        true
    }
    pub(super) fn ensure_image_capacity(&mut self, required: usize) -> bool {
        if required <= self.image_instance_capacity {
            return false;
        }
        self.image_instance_capacity = required.next_power_of_two();
        self.image_instances = create_image_buffer(&self.device, self.image_instance_capacity);
        true
    }
    pub(super) fn ensure_composite_capacity(&mut self, required: usize) -> bool {
        if required <= self.composite_instance_capacity {
            return false;
        }
        self.composite_instance_capacity = required.next_power_of_two();
        self.composite_instances =
            create_composite_buffer(&self.device, self.composite_instance_capacity);
        true
    }
    /// The buffer of instance stream `index`, in the order
    /// [`Self::upload_instance_data`] packs them.
    pub(super) fn stream_buffer(&self, index: usize) -> &wgpu::Buffer {
        match index {
            0 => &self.instances,
            1 => &self.glyph_instances,
            2 => &self.image_instances,
            3 => &self.rounded_rect_instances,
            4 => &self.path_instances,
            _ => &self.composite_instances,
        }
    }
    /// Replaces stream `index`'s buffer with one of at least `bytes`.
    /// Passes recorded against the old buffer keep it alive.
    fn resize_stream(&mut self, index: usize, bytes: usize) {
        fn count<T>(bytes: usize) -> usize {
            bytes.div_ceil(std::mem::size_of::<T>()).next_power_of_two()
        }
        let device = &self.device;
        match index {
            0 => {
                self.instance_capacity = count::<GpuInstance>(bytes);
                self.instances = create_instance_buffer(device, self.instance_capacity);
                self.counters.buffer_reallocations += 1;
            }
            1 => {
                // A pass can mix both strides. Size from the packed byte count,
                // using the smaller of the two geometric growth ladders so a
                // full affine stream never reserves more than before.
                let compact = glyph_bytes(count::<GpuSnappedGlyph>(bytes), true);
                let full = glyph_bytes(count::<GpuGlyphInstance>(bytes), false);
                self.glyph_instances = create_glyph_buffer(device, compact.min(full));
                self.counters.glyph_instance_buffer_reallocations += 1;
            }
            2 => {
                self.image_instance_capacity = count::<GpuImageInstance>(bytes);
                self.image_instances = create_image_buffer(device, self.image_instance_capacity);
            }
            3 => {
                self.rounded_rect_instance_capacity = count::<GpuRRectInstance>(bytes);
                self.rounded_rect_instances =
                    create_rrect_buffer(device, self.rounded_rect_instance_capacity);
            }
            4 => {
                self.path_instance_capacity = count::<GpuPathInstance>(bytes);
                self.path_instances =
                    create_path_instance_buffer(device, self.path_instance_capacity);
            }
            _ => {
                self.composite_instance_capacity = count::<GpuCompositeInstance>(bytes);
                self.composite_instances =
                    create_composite_buffer(device, self.composite_instance_capacity);
            }
        }
    }
    /// Give substantially oversized GPU streams back after the window
    /// goes idle. Keep at least twice the observed working set; unlike the
    /// CPU staging trim, this invalidates a GPU upload shadow and should
    /// never run just because an individual frame was small.
    pub(super) fn trim_gpu_instances(&mut self) -> usize {
        const GPU_STREAM_RETAIN_BYTES: usize = 64 * 1024;
        if !self.commands.fully_submitted() {
            return 0;
        }
        let mut released = 0;
        for index in 0..self.instance_gpu_last.len() {
            let used = self.instance_gpu_last[index].max(self.instance_gpu_peak[index]);
            let before = self.stream_buffer(index).size() as usize;
            if before <= 4 * GPU_STREAM_RETAIN_BYTES || used >= before / 4 {
                continue;
            }
            self.resize_stream(index, (used * 2).max(GPU_STREAM_RETAIN_BYTES));
            // The replacement starts empty. Commands already submitted own
            // their old buffer; do not keep it alive through the CPU shadow.
            self.instance_uploaded_to[index] = None;
            self.instance_uploaded[index].clear();
            self.instance_cursor[index] = Default::default();
            released += before - self.stream_buffer(index).size() as usize;
        }
        released
    }

    /// Writes `data` after everything stream `index` received since the
    /// last submission and returns its byte offset. A full buffer is
    /// replaced by a larger one rather than overwritten, so the frame still
    /// needs a single submission. `data` comes back empty when it became
    /// the record of what the buffer holds from its start.
    fn append_stream(&mut self, index: usize, data: &mut Vec<u8>) -> u64 {
        // Any pass, including an independent layer capture, can replace
        // the bytes a retained window frame would otherwise reuse.
        self.retained_instance_bytes = None;
        let buffer = self.stream_buffer(index);
        let mut offset = match &self.instance_cursor[index] {
            (Some(held), offset) if held == buffer => *offset,
            _ => 0,
        };
        if offset + data.len() as u64 > buffer.size() {
            self.resize_stream(index, (offset as usize + data.len()).max(data.len()));
            offset = 0;
        }
        let buffer = self.stream_buffer(index).clone();
        let end = offset + data.len() as u64;
        self.instance_staging_peak[index] = self.instance_staging_peak[index].max(data.len());
        self.instance_shadow_peak[index] = self.instance_shadow_peak[index].max(end as usize);
        self.instance_gpu_peak[index] = self.instance_gpu_peak[index].max(end as usize);
        let known = &mut self.instance_uploaded[index];
        if self.instance_uploaded_to[index].as_ref() != Some(&buffer) {
            debug_assert_eq!(offset, 0);
            known.clear();
            self.instance_uploaded_to[index] = Some(buffer.clone());
        }
        let dirty = super::instance_stream::update(known, offset as usize, data);
        if dirty.is_empty() {
            self.counters.instance_uploads_reused += 1;
        } else {
            self.counters.buffer_uploads += 1;
            self.counters.buffer_upload_bytes +=
                self.uploads
                    .write_changed(&self.queue, &buffer, known, dirty) as u64;
        }
        self.instance_cursor[index] = (Some(buffer), end);
        offset
    }

    /// Reuse the exact streams of the same retained batches. Buffer growth
    /// or a memory trim can invalidate the upload without an intervening draw.
    pub(super) fn reuse_window_instances(&mut self) -> bool {
        let Some(lengths) = self.retained_instance_bytes else {
            return false;
        };
        if lengths.iter().enumerate().any(|(index, &len)| {
            len != 0 && self.instance_uploaded_to[index].as_ref() != Some(self.stream_buffer(index))
        }) {
            return false;
        }
        for (index, len) in lengths.into_iter().enumerate() {
            if len != 0 {
                // Later passes in this submission must append after these draws.
                self.instance_cursor[index] = (self.instance_uploaded_to[index].clone(), len);
                self.instance_gpu_peak[index] = self.instance_gpu_peak[index].max(len as usize);
                self.counters.instance_uploads_reused += 1;
            }
        }
        true
    }

    /// Packs the instance streams of `batches` and uploads each after the
    /// earlier uploads of this frame. Returns where each stream starts, for
    /// [`Self::encode_batches`].
    pub(super) fn upload_instance_data(
        &mut self,
        batches: BatchSpan<'_>,
        scale: f32,
        width: u32,
        height: u32,
    ) -> [u64; 6] {
        // Draw order stays in `batches`. Pack each vertex stream in that same
        // order, then make one queue write per stream instead of one allocation
        // per draw batch. The staging vectors are retained across uploads, so
        // a steady frame packs without allocating.
        let mut streams = std::mem::take(&mut self.instance_staging);
        for stream in &mut streams {
            stream.clear();
        }
        for batch in batches.iter() {
            match batch {
                DrawBatch::Rectangles {
                    clip, instances, ..
                } if *clip != ClipState::Empty => {
                    for instance in instances {
                        streams[0].extend_from_slice(bytemuck::bytes_of(&logical_instance(
                            *instance,
                            width as f32,
                            height as f32,
                            scale,
                        )));
                    }
                }
                DrawBatch::Glyphs {
                    clip,
                    instances,
                    snapped,
                    ..
                } if *clip != ClipState::Empty => {
                    if *snapped {
                        streams[1].reserve(glyph_bytes(instances.len(), true));
                        for glyph in instances {
                            streams[1].extend_from_slice(bytemuck::bytes_of(
                                &GpuSnappedGlyph::from(glyph),
                            ));
                        }
                    } else {
                        streams[1].extend_from_slice(bytemuck::cast_slice(instances));
                    }
                }
                DrawBatch::Images {
                    clip, instances, ..
                } if *clip != ClipState::Empty => {
                    streams[2].extend_from_slice(bytemuck::cast_slice(instances));
                }
                DrawBatch::RoundedRects {
                    clip,
                    gradient,
                    instances,
                    ..
                } if *clip != ClipState::Empty => {
                    if gradient.is_some() {
                        streams[3].extend_from_slice(bytemuck::cast_slice(instances));
                    } else {
                        for instance in instances {
                            streams[3].extend_from_slice(bytemuck::bytes_of(
                                &GpuSolidRRectInstance::from(instance),
                            ));
                        }
                    }
                }
                DrawBatch::StencilRRect { clip, instance, .. } if *clip != ClipState::Empty => {
                    streams[3].extend_from_slice(bytemuck::bytes_of(instance));
                }
                DrawBatch::Path {
                    clip,
                    instance,
                    more,
                    ..
                } if *clip != ClipState::Empty => {
                    streams[4].extend_from_slice(bytemuck::bytes_of(instance));
                    streams[4].extend_from_slice(bytemuck::cast_slice(more));
                }
                DrawBatch::StencilPath {
                    clip,
                    instance,
                    more,
                    ..
                } if *clip != ClipState::Empty => {
                    streams[4].extend_from_slice(bytemuck::bytes_of(instance));
                    streams[4].extend_from_slice(bytemuck::cast_slice(more));
                }
                #[cfg(not(incular_d3d11))]
                DrawBatch::Blend {
                    clip,
                    instance,
                    source: BlendSource::SolidRects(rects),
                    ..
                } if *clip != ClipState::Empty => {
                    // Preserve the clipped snapshot origin and size from frame.rs.
                    let mut quad = *instance;
                    let precise = instance.options[3] == PRECISE_OPACITY_RESTORE;
                    for &[x, y, w, h, rgb, a] in rects.iter() {
                        quad.rect = [x, y, w, h];
                        if precise {
                            quad.options[3] = SOLID_RECT_RESTORE;
                            quad.options[0] = rgb;
                            quad.color[2] = a;
                        } else {
                            // Exact centers in the shared 256-texel UNORM8 ramp.
                            quad.options = [3., 0., 0., 0.];
                            let [r, g, b, _] = (rgb as u32).to_le_bytes();
                            quad.color = [r, g, b, a as u8].map(|v| (f32::from(v) + 0.5) / 256.);
                        }
                        streams[5].extend_from_slice(bytemuck::bytes_of(&quad));
                    }
                }
                DrawBatch::Offscreen { clip, instance, .. }
                | DrawBatch::RetainedLayerImage { clip, instance, .. }
                | DrawBatch::Filtered { clip, instance, .. }
                | DrawBatch::Shadow { clip, instance, .. }
                | DrawBatch::Blend { clip, instance, .. }
                    if *clip != ClipState::Empty =>
                {
                    streams[5].extend_from_slice(bytemuck::bytes_of(instance));
                }
                _ => {}
            }
        }
        let mut bases = [0; 6];
        for (index, data) in streams.iter_mut().enumerate() {
            if !data.is_empty() {
                bases[index] = self.append_stream(index, data);
            }
        }
        self.instance_staging = streams;
        bases
    }
    /// Uploads one composite instance after this frame's others and returns
    /// its byte range in the composite stream.
    pub(super) fn upload_composite_instance(
        &mut self,
        instance: &GpuCompositeInstance,
    ) -> std::ops::Range<u64> {
        let mut data = std::mem::take(&mut self.composite_upload);
        data.clear();
        data.extend_from_slice(bytemuck::bytes_of(instance));
        let start = self.append_stream(5, &mut data);
        self.composite_upload = data;
        start..start + std::mem::size_of::<GpuCompositeInstance>() as u64
    }
    /// Staging needs the largest individual pass; the shadow must cover
    /// all passes up to a submission. Trim independently so many small
    /// passes cannot pin a large staging allocation from an earlier frame.
    pub(super) fn plan_instance_trims(&mut self) {
        for ((data, peak), pending) in self
            .instance_staging
            .iter_mut()
            .chain(&mut self.instance_uploaded)
            .zip(
                self.instance_staging_peak
                    .iter_mut()
                    .chain(&mut self.instance_shadow_peak),
            )
            .zip(&mut self.pending_trim)
        {
            let used = std::mem::take(peak);
            *pending = 0;
            if data.capacity() > STAGING_RETAIN_BYTES && data.capacity() / 4 > used {
                let target = used.max(STAGING_RETAIN_BYTES);
                // Even with no spare frames, never defer large spikes. At
                // most twelve 1 MiB allocations can wait for idle/pressure.
                if data.capacity() > 4 * STAGING_RETAIN_BYTES {
                    shrink_stream(data, target);
                } else {
                    *pending = target;
                }
            }
        }
    }

    /// A scheduled pass may stop between streams. An explicit idle trim
    /// drains the bounded backlog without requesting a presentation.
    pub(super) fn trim_instance_staging(
        &mut self,
        mut schedule: Option<(PrefetchBudget<'_>, &mut super::frame_budget::Planner)>,
    ) -> usize {
        use super::frame_budget::Work;
        let mut released = 0;
        for (data, pending) in self
            .instance_staging
            .iter_mut()
            .chain(&mut self.instance_uploaded)
            .zip(&mut self.pending_trim)
        {
            if *pending == 0 {
                continue;
            }
            if let Some((budget, planner)) = &schedule
                && !budget.admits(planner.cost(Work::Trim))
            {
                break;
            }
            let before = data.capacity();
            let start = Instant::now();
            shrink_stream(data, std::mem::take(pending));
            released += before.saturating_sub(data.capacity());
            if let Some((_, planner)) = &mut schedule {
                planner.record(Work::Trim, start.elapsed());
            }
        }
        released
    }

    fn path_pipeline_for(&self, instance: &GpuPathInstance) -> &DeferredPipeline {
        if instance.options[2] != 0. {
            &self.convex_path_pipeline
        } else {
            &self.path_pipeline
        }
    }

    fn filtered_path_pipeline_for(&self, filter: &SourcePaintFilter) -> &DeferredPipeline {
        use incular_painting::PathCoverageBlend as Blend;
        if filter.alpha_only {
            return match filter.coverage_blend {
                Blend::Source => &self.add_alpha_path_pipeline,
                Blend::Clear | Blend::SourceIn => &self.erase_alpha_path_pipeline,
                Blend::SourceOut => &self.src_out_alpha_path_pipeline,
                _ => unreachable!("coverage blend has no alpha-only pass"),
            };
        }
        let mode = match filter.coverage_blend {
            Blend::SourceOver => return &self.filtered_path_pipeline,
            Blend::Clear | Blend::DestinationIn | Blend::DestinationOut => {
                return &self.erase_path_pipeline;
            }
            Blend::DestinationOver => BlendMode::DstOver,
            Blend::Source => BlendMode::Plus,
            Blend::SourceIn => return &self.src_in_rgb_path_pipeline,
            Blend::SourceAtop => BlendMode::SrcAtop,
            Blend::DestinationAtop => return &self.dst_atop_rgb_path_pipeline,
            Blend::Xor => BlendMode::Xor,
            Blend::SourceOut => return &self.src_out_rgb_path_pipeline,
            Blend::Plus => BlendMode::Plus,
            Blend::Screen => BlendMode::Screen,
            Blend::Modulate => BlendMode::Modulate,
        };
        let index = crate::pipelines::COVERED_PATH_BLEND_MODES
            .iter()
            .position(|candidate| *candidate == mode)
            .expect("covered path blend pipeline");
        &self.covered_path_blend_pipelines[index]
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "encode_batches takes the full frame target and batch state; bundling them would add a per-frame struct without simplifying callers"
    )]
    pub(super) fn encode_batches(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        stencil: Option<&StencilPass>,
        batches: BatchSpan<'_>,
        width: u32,
        height: u32,
        scale: f32,
        clear: wgpu::Color,
        destination_view: Option<&wgpu::TextureView>,
        load_existing: bool,
        bases: [u64; 6],
    ) -> Result<(u32, u32), RendererError> {
        // All windows share this upload batch. Submit it before any draw (or
        // pipeline error), so cached masks cannot be observed before their copy.
        self.shared.flush_glyph_uploads();
        if let Some(scratch) = stencil
            && matches!(scratch.ops.store, wgpu::StoreOp::Discard)
            && let Some(runs) =
                self.plan_clip_stacks(batches, scratch.size, width, height, scale, bases)
        {
            let mut total = (0, 0);
            for (index, run) in runs.into_iter().enumerate() {
                let (attachment, pending) = self.stack_attachment(run.key, scratch);
                let replay = if matches!(attachment.ops.load, wgpu::LoadOp::Load) {
                    &[][..]
                } else {
                    &run.masks
                };
                let result = self.encode_pass(
                    encoder,
                    color_view,
                    Some(&attachment),
                    run.content.into(),
                    replay,
                    width,
                    height,
                    scale,
                    clear,
                    destination_view,
                    load_existing || index != 0,
                    run.bases,
                )?;
                if let Some(entry) = pending {
                    self.clip_stacks.insert(entry);
                }
                self.counters.clip_stack_extra_passes += u64::from(index != 0);
                total.0 += result.0;
                total.1 += result.1;
            }
            return Ok(total);
        }
        self.encode_pass(
            encoder,
            color_view,
            stencil,
            batches,
            &[],
            width,
            height,
            scale,
            clear,
            destination_view,
            load_existing,
            bases,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "encode_batches takes the full frame target and batch state; bundling them would add a per-frame struct without simplifying callers"
    )]
    fn encode_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        stencil: Option<&StencilPass>,
        batches: BatchSpan<'_>,
        replay: &[super::clip_stacks::Replay<'_>],
        width: u32,
        height: u32,
        scale: f32,
        clear: wgpu::Color,
        destination_view: Option<&wgpu::TextureView>,
        load_existing: bool,
        bases: [u64; 6],
    ) -> Result<(u32, u32), RendererError> {
        self.graph.begin();
        if let Some(snapshot) = destination_view {
            self.graph.read(snapshot);
        }
        if let Some(mask) = stencil {
            self.graph.write(&mask.view);
        }
        self.graph.write(color_view);
        let stenciled = stencil.is_some();
        #[cfg(not(incular_d3d11))]
        let mut glyph_start = self
            .indirect_glyphs
            .begin(&self.glyph_instances)
            .then_some(bases[1]);
        // Fail before opening a profiler query/render pass. Successful lookups
        // below are then cache hits, and a failed contract leaves no open query.
        for batch in replay.iter().map(|m| m.batch).chain(batches.iter()) {
            // Resolve the same physical inputs as the draw below. Even
            // clipped draws may conservatively keep their producer live.
            let source = match batch {
                #[cfg(not(incular_d3d11))]
                DrawBatch::RetainedLayerImage {
                    key: RasterKey::Tile(mask),
                    ..
                } => Some(&mask.view),
                DrawBatch::RetainedLayerImage {
                    key: RasterKey::Layer(key),
                    ..
                } => self
                    .retained_layer_images
                    .get(key)
                    .map(|entry| &*entry.raster.target.color_view),
                DrawBatch::Shadow {
                    layer, instance, ..
                } if instance.options[2] != 1. => self
                    .offscreen_cache
                    .get(layer)
                    .map(|entry| &*entry.target.color_view),
                DrawBatch::Offscreen { layer, .. }
                | DrawBatch::Blend {
                    layer,
                    source: BlendSource::Group,
                    ..
                } => self
                    .offscreen_cache
                    .get(layer)
                    .map(|entry| &*entry.target.color_view),
                DrawBatch::Filtered { layer, .. }
                | DrawBatch::Shadow { layer, .. }
                | DrawBatch::Blend {
                    layer,
                    source: BlendSource::Effect,
                    ..
                } => self
                    .effect_cache
                    .get(layer)
                    .map(|entry| &*entry.target.color_view),
                #[cfg(not(incular_d3d11))]
                DrawBatch::Images {
                    image,
                    sampling: ImageSampling::LinearMipmap,
                    ..
                } => self
                    .image_cache
                    .get(image)
                    .and_then(|entry| entry.resource.mips.as_ref().map(|mips| &mips.view)),
                _ => None,
            };
            if let Some(view) = source {
                self.graph.read(view);
            }
            let pipeline = match batch {
                DrawBatch::Rectangles { .. } => &self.rectangle_pipeline,
                DrawBatch::Glyphs {
                    clear,
                    snapped,
                    clip,
                    instances,
                    ..
                } => {
                    #[cfg(not(incular_d3d11))]
                    if let Some(start) = &mut glyph_start
                        && *clip != ClipState::Empty
                    {
                        if *snapped
                            && instances.len() >= super::indirect_glyphs::MIN_BATCH
                            && let Some(scissor) = scissor_rect(*clip, width, height, scale)
                        {
                            self.indirect_glyphs
                                .plan(&self.slots, *start, instances, scissor);
                        }
                        *start += glyph_bytes(instances.len(), *snapped) as u64;
                    }
                    #[cfg(incular_d3d11)]
                    let _ = (clip, instances);
                    self.glyph_pipeline(*clear, *snapped)
                }
                DrawBatch::Images { binding, table, .. } => {
                    if table.is_some() {
                        &self
                            .table_pipeline
                            .as_ref()
                            .expect("table supported")
                            .pipeline
                    } else if binding.is_yuv() {
                        &self.yuv_image_pipeline
                    } else if binding.filter().is_some() {
                        &self.filtered_image_pipeline
                    } else {
                        &self.image_pipeline
                    }
                }
                DrawBatch::RoundedRects {
                    gradient,
                    instances,
                    ..
                } => {
                    let (square, rounded) = self.rrect_pipelines(*gradient);
                    if instances.iter().any(is_square_rect) {
                        square.get_for(stenciled)?;
                    }
                    if instances.iter().all(is_square_rect) {
                        continue;
                    }
                    rounded
                }
                DrawBatch::Path {
                    instance,
                    filter,
                    key,
                    ..
                } => {
                    if key.kind == PathMeshKind::VertexList {
                        &self.vertex_mesh_pipeline
                    } else if let Some(filter) = filter {
                        self.filtered_path_pipeline_for(filter)
                    } else {
                        self.path_pipeline_for(instance)
                    }
                }
                DrawBatch::StencilRRect {
                    increment: true, ..
                } => &self.stencil_rrect_increment_pipeline,
                DrawBatch::StencilRRect { .. } => &self.stencil_rrect_decrement_pipeline,
                DrawBatch::StencilPath {
                    increment: true, ..
                } => &self.stencil_path_increment_pipeline,
                DrawBatch::StencilPath { .. } => &self.stencil_path_decrement_pipeline,
                DrawBatch::Offscreen { .. }
                | DrawBatch::RetainedLayerImage { .. }
                | DrawBatch::Filtered { .. }
                | DrawBatch::Shadow { .. } => &self.composite_pipeline,
                DrawBatch::Blend { .. } if batch_reads_destination(batch) => &self.blend_pipeline,
                #[cfg(not(incular_d3d11))]
                DrawBatch::Blend {
                    source: BlendSource::SolidRects(_),
                    ..
                } => &self.composite_pipeline,
                DrawBatch::Blend { mode, .. } => {
                    let Some(pipeline) = self
                        .fixed_blend_pipelines
                        .get(porter_duff_pipeline_index(*mode))
                    else {
                        continue;
                    };
                    pipeline
                }
                DrawBatch::Backdrop { .. } => continue,
            };
            pipeline.get_for(stenciled)?;
        }
        #[cfg(not(incular_d3d11))]
        self.compact_glyphs(encoder);
        #[cfg(not(incular_d3d11))]
        let mut next_indirect = 0;
        let mut draw_calls = 0_u32;
        let mut text_draw_calls = 0_u32;
        let [
            mut rectangle_offset,
            mut glyph_offset,
            mut image_offset,
            mut rounded_offset,
            mut path_offset,
            mut composite_offset,
        ] = bases;
        // wgpu-profiler samples only the top-level compositor pass. Offscreen
        // effect passes remain attributable through their renderer counters
        // instead of consuming profiler scopes for every intermediate target.
        #[cfg(feature = "gpu-profiling")]
        let profiler_query = if self.profiler_next_pass {
            self.profiler_next_pass = false;
            Some(
                self.gpu_profiler
                    .begin_pass_query("incular retained compositor pass", encoder),
            )
        } else {
            None
        };
        #[cfg(not(feature = "gpu-profiling"))]
        let timestamp_writes = None;
        #[cfg(feature = "gpu-profiling")]
        let timestamp_writes = profiler_query
            .as_ref()
            .and_then(wgpu_profiler::GpuProfilerQuery::render_pass_timestamp_writes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("incular retained compositor pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: if load_existing {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(clear)
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: stencil.map(|attachment| {
                wgpu::RenderPassDepthStencilAttachment {
                    view: &attachment.view,
                    depth_ops: None,
                    stencil_ops: Some(attachment.ops),
                }
            }),
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // Direct3D 11 has no clip group: the slot table has a register of
        // its own, bound once per pass.
        #[cfg(incular_d3d11)]
        pass.set_bind_group(0, &self.slot_bind_group, &[]);
        // Consecutive batches mostly share their scissor, stencil reference
        // and the unit quad, so each is set only when it changes: a command
        // the pass does not record is one wgpu does not validate or replay.
        let mut bound_scissor = None;
        let mut bound_reference = None;
        let mut quad_bound = false;
        let mut mesh_bindings = super::mesh_arena::MeshBindings::default();
        #[cfg(not(incular_d3d11))]
        let clip_bindings = if self.soft_clips.is_empty() {
            self.no_soft_clip.clone()
        } else {
            let table = self.soft_clip_table.get_or_insert_with(|| {
                self.counters.soft_clip_table_allocations += 1;
                SoftClipTable::new(
                    &self.device,
                    &self.soft_clip_layout,
                    SoftClipTable::capacity_for(self.soft_clips.len()),
                    &self.slot_buffer,
                    &self.slot_page,
                )
            });
            if table.update(
                &self.device,
                &self.queue,
                &self.soft_clip_layout,
                &self.soft_clips,
                &mut self.counters.texture_upload_bytes,
            ) {
                self.counters.soft_clip_table_allocations += 1;
            }
            table.bindings.clone()
        };
        let mut pending = batches.iter().peekable();
        let mut masks = replay.iter();
        loop {
            let mask = masks.next();
            let Some(batch) = mask.map(|m| m.batch).or_else(|| pending.next()) else {
                break;
            };
            let clip = match batch {
                DrawBatch::Rectangles { clip, .. }
                | DrawBatch::Glyphs { clip, .. }
                | DrawBatch::Images { clip, .. }
                | DrawBatch::RoundedRects { clip, .. }
                | DrawBatch::Path { clip, .. }
                | DrawBatch::StencilRRect { clip, .. }
                | DrawBatch::StencilPath { clip, .. }
                | DrawBatch::Offscreen { clip, .. }
                | DrawBatch::RetainedLayerImage { clip, .. }
                | DrawBatch::Filtered { clip, .. }
                | DrawBatch::Shadow { clip, .. }
                | DrawBatch::Blend { clip, .. } => *clip,
                // Executed by the destination path before this pass.
                DrawBatch::Backdrop { .. } => ClipState::Empty,
            };
            if clip == ClipState::Empty {
                continue;
            }
            #[cfg(not(incular_d3d11))]
            if matches!(
                batch,
                DrawBatch::Rectangles { .. }
                    | DrawBatch::Glyphs { .. }
                    | DrawBatch::Images { .. }
                    | DrawBatch::RoundedRects { .. }
                    | DrawBatch::Path { .. }
                    | DrawBatch::Offscreen { .. }
                    | DrawBatch::RetainedLayerImage { .. }
                    | DrawBatch::Filtered { .. }
                    | DrawBatch::Shadow { .. }
            ) {
                pass.set_bind_group(
                    1,
                    &clip_bindings.group,
                    &[clip.soft_index() * clip_bindings.stride],
                );
            }
            let Some(scissor) = scissor_rect(clip, width, height, scale) else {
                let mut offsets = [
                    rectangle_offset,
                    glyph_offset,
                    image_offset,
                    rounded_offset,
                    path_offset,
                    composite_offset,
                ];
                advance_streams(batch, &mut offsets);
                [
                    rectangle_offset,
                    glyph_offset,
                    image_offset,
                    rounded_offset,
                    path_offset,
                    composite_offset,
                ] = offsets;
                self.counters.clip_culled_draws += 1;
                continue;
            };
            if bound_scissor != Some(scissor) {
                bound_scissor = Some(scissor);
                pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
            }
            if stenciled {
                let reference = u32::from(stencil_depth(clip));
                if bound_reference != Some(reference) {
                    bound_reference = Some(reference);
                    pass.set_stencil_reference(reference);
                }
            }
            match batch {
                DrawBatch::Rectangles { instances, .. } if !instances.is_empty() => {
                    let start = rectangle_offset;
                    rectangle_offset +=
                        (instances.len() * std::mem::size_of::<GpuInstance>()) as u64;
                    pass.set_pipeline(self.rectangle_pipeline.get_for(stenciled)?);
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(1, self.instances.slice(start..rectangle_offset));
                    pass.draw(0..6, 0..instances.len() as u32);
                    draw_calls += 1;
                    self.counters.draw_breakdown.rectangles += 1;
                }
                DrawBatch::Glyphs {
                    page,
                    snapped,
                    clear,
                    instances,
                    ..
                } if !instances.is_empty() => {
                    let start = glyph_offset;
                    glyph_offset += glyph_bytes(instances.len(), *snapped) as u64;
                    #[cfg(not(incular_d3d11))]
                    let indirect =
                        self.indirect_glyphs
                            .draw(&mut next_indirect, start, instances.len());
                    #[cfg(not(incular_d3d11))]
                    let direct = indirect.is_none();
                    #[cfg(incular_d3d11)]
                    let direct = true;
                    let drawn = direct.then(|| self.slots.reaching(instances, scissor));
                    if let Some(range) = &drawn {
                        self.counters.slot_instances_skipped +=
                            (instances.len() - range.len()) as u64;
                        if range.is_empty() {
                            continue;
                        }
                    }
                    let Some(atlas_page) = self.atlas_pages.get(*page) else {
                        continue;
                    };
                    pass.set_pipeline(self.glyph_pipeline(*clear, *snapped).get_for(stenciled)?);
                    pass.set_bind_group(0, &atlas_page.bind_group, &[]);
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    if let Some(range) = drawn {
                        pass.set_vertex_buffer(1, self.glyph_instances.slice(start..glyph_offset));
                        pass.draw(0..6, range);
                    }
                    #[cfg(not(incular_d3d11))]
                    if let Some(draw) = indirect {
                        draw.encode(&mut pass);
                    }
                    draw_calls += 1;
                    self.counters.draw_breakdown.text += 1;
                    text_draw_calls += 1;
                }
                DrawBatch::Images {
                    table,
                    image,
                    sampling,
                    instances,
                    binding,
                    ..
                } if !instances.is_empty() => {
                    let start = image_offset;
                    image_offset +=
                        (instances.len() * std::mem::size_of::<GpuImageInstance>()) as u64;
                    if let Some(key) = table {
                        let table_pipeline = self.table_pipeline.as_ref().expect("table supported");
                        pass.set_pipeline(table_pipeline.pipeline.get_for(stenciled)?);
                        #[cfg(incular_d3d11)]
                        let _ = key; // D3D11 never selects a table pipeline.
                        #[cfg(not(incular_d3d11))]
                        {
                            // Create only visible bindings, never an unbounded
                            // map of all combinations. Wgpu retains every group
                            // already recorded, even if replaced mid-pass.
                            const MAX_TABLES: usize = 64;
                            if self.image_tables.len() >= MAX_TABLES
                                && !self.image_tables.contains_key(key)
                            {
                                self.image_tables.clear();
                            }
                            let group = self.image_tables.entry(*key).or_insert_with(|| {
                                self.counters.image_table_creations += 1;
                                table_pipeline.bind(
                                    &self.device,
                                    &self.image_cache,
                                    &self.image_samplers[&ImageSampling::Linear],
                                    key,
                                )
                            });
                            pass.set_bind_group(0, &*group, &[]);
                        }
                        if table_pipeline.indexed {
                            self.counters.indexed_image_draws += 1;
                        } else {
                            self.counters.fixed_image_draws += 1;
                        }
                    } else {
                        let (pipeline, bind_group) = match binding {
                            ImageBinding::Filtered(filter) => {
                                (&self.filtered_image_pipeline, Some(&filter.binding))
                            }
                            ImageBinding::External(texture) => {
                                (&self.image_pipeline, Some(texture.bind_group(*sampling)))
                            }
                            ImageBinding::Cached => (
                                &self.image_pipeline,
                                self.image_bind_group(*image, *sampling),
                            ),
                        };
                        let pipeline = if binding.is_yuv() {
                            &self.yuv_image_pipeline
                        } else {
                            pipeline
                        };
                        let Some(bind_group) = bind_group else {
                            continue;
                        };
                        pass.set_pipeline(pipeline.get_for(stenciled)?);
                        pass.set_bind_group(0, bind_group, &[]);
                    }
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(1, self.image_instances.slice(start..image_offset));
                    pass.draw(0..6, 0..instances.len() as u32);
                    draw_calls += 1;
                    self.counters.draw_breakdown.images += 1;
                    self.counters.image_binds += 1;
                    self.counters.image_draw_calls += 1;
                }
                DrawBatch::RoundedRects {
                    gradient,
                    instances,
                    ..
                } if !instances.is_empty() => {
                    let start = rounded_offset;
                    rounded_offset += rrect_batch_bytes(*gradient, instances.len());
                    let drawn = self.slots.reaching(instances, scissor);
                    self.counters.slot_instances_skipped += (instances.len() - drawn.len()) as u64;
                    if drawn.is_empty() {
                        continue;
                    }
                    pass.set_bind_group(0, self.gradient_bind_group(*gradient), &[]);
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(
                        1,
                        self.rounded_rect_instances.slice(start..rounded_offset),
                    );
                    let (square_pipeline, rounded_pipeline) = self.rrect_pipelines(*gradient);
                    // Square instances skip the rounded distance fields: each
                    // run of one kind is a draw, in painter order.
                    let mut run_start = drawn.start as usize;
                    let mut runs = 0;
                    while run_start < drawn.end as usize {
                        let square = is_square_rect(&instances[run_start]);
                        let run_end = run_start
                            + instances[run_start..drawn.end as usize]
                                .iter()
                                .take_while(|instance| is_square_rect(instance) == square)
                                .count();
                        let pipeline = if square {
                            square_pipeline
                        } else {
                            rounded_pipeline
                        };
                        pass.set_pipeline(pipeline.get_for(stenciled)?);
                        pass.draw(0..6, run_start as u32..run_end as u32);
                        draw_calls += 1;
                        runs += 1;
                        run_start = run_end;
                    }
                    self.counters.draw_breakdown.rounded_rects += runs;
                }
                DrawBatch::Path {
                    clip: run_clip,
                    key,
                    gradient,
                    instance,
                    more,
                    filter,
                    ..
                } => {
                    // Repeated icons, glyph-like shapes and convex scans lower
                    // to adjacent batches over one cached mesh. Their
                    // instances are contiguous in the path stream, so the run
                    // is one instanced draw; instance order keeps their paint
                    // order. A run shares one pipeline: no source filter, and
                    // all convex scans or all plain meshes.
                    let mut count = 1 + more.len() as u32;
                    if filter.is_none() {
                        let convex = instance.options[2] != 0.;
                        while let Some(DrawBatch::Path {
                            clip,
                            key: next,
                            gradient: next_gradient,
                            filter: None,
                            instance: next_instance,
                            more: next_more,
                            ..
                        }) = pending.peek()
                            && clip == run_clip
                            && next == key
                            && next_gradient == gradient
                            && (next_instance.options[2] != 0.) == convex
                        {
                            count += 1 + next_more.len() as u32;
                            pending.next();
                        }
                    }
                    let start = path_offset;
                    path_offset += u64::from(count) * std::mem::size_of::<GpuPathInstance>() as u64;
                    if let Some(mesh) = self.gpu_path_cache.get_mut(key) {
                        mesh.last_used_frame = self.mesh_arena.epoch;
                    } else {
                        continue;
                    }
                    let gradient_bind_group = self.gradient_bind_group(*gradient);
                    let Some(mesh) = self.gpu_path_cache.get(key) else {
                        continue;
                    };
                    if key.kind == PathMeshKind::VertexList {
                        pass.set_pipeline(self.vertex_mesh_pipeline.get_for(stenciled)?);
                        pass.set_bind_group(0, gradient_bind_group, &[]);
                    } else if let Some(filter) = filter {
                        pass.set_pipeline(
                            self.filtered_path_pipeline_for(filter).get_for(stenciled)?,
                        );
                        pass.set_bind_group(0, &filter.binding, &[]);
                    } else {
                        pass.set_pipeline(self.path_pipeline_for(instance).get_for(stenciled)?);
                        pass.set_bind_group(0, gradient_bind_group, &[]);
                    }
                    let (indices, base) = mesh_bindings.bind(
                        &self.mesh_arena,
                        mesh,
                        &mut pass,
                        &mut quad_bound,
                        &mut self.counters,
                    );
                    pass.set_vertex_buffer(1, self.path_instances.slice(start..path_offset));
                    pass.draw_indexed(indices, base, 0..count);
                    draw_calls += 1;
                    self.counters.draw_breakdown.paths += 1;
                    self.counters.path_draw_calls += 1;
                    self.counters.path_instances_merged += u64::from(count - 1);
                    self.counters.path_triangles +=
                        u64::from(count) * u64::from(mesh.index_count / 3);
                }
                DrawBatch::StencilRRect { increment, .. } => {
                    let len = size_of::<GpuRRectInstance>() as u64;
                    let start = mask.map_or(rounded_offset, |m| m.offset);
                    if mask.is_none() {
                        rounded_offset += len;
                    }
                    pass.set_pipeline(if *increment {
                        self.stencil_rrect_increment_pipeline.get_for(stenciled)?
                    } else {
                        self.stencil_rrect_decrement_pipeline.get_for(stenciled)?
                    });
                    pass.set_bind_group(0, self.gradient_bind_group(None), &[]);
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(
                        1,
                        self.rounded_rect_instances.slice(start..start + len),
                    );
                    pass.draw(0..6, 0..1);
                    draw_calls += 1;
                    self.counters.draw_breakdown.clip_masks += 1;
                    self.counters.stencil_mask_draws += 1;
                }
                DrawBatch::StencilPath {
                    key,
                    increment,
                    more,
                    ..
                } => {
                    let count = 1 + more.len() as u32;
                    let len = u64::from(count) * size_of::<GpuPathInstance>() as u64;
                    let start = mask.map_or(path_offset, |m| m.offset);
                    if mask.is_none() {
                        path_offset += len;
                    }
                    let Some(mesh) = self.gpu_path_cache.get_mut(key) else {
                        continue;
                    };
                    mesh.last_used_frame = self.mesh_arena.epoch;
                    pass.set_pipeline(if *increment {
                        self.stencil_path_increment_pipeline.get_for(stenciled)?
                    } else {
                        self.stencil_path_decrement_pipeline.get_for(stenciled)?
                    });
                    // The stencil mask is the path's own mesh: its indices
                    // address `mesh.vertices`, never the shared unit quad.
                    let (indices, base) = mesh_bindings.bind(
                        &self.mesh_arena,
                        mesh,
                        &mut pass,
                        &mut quad_bound,
                        &mut self.counters,
                    );
                    pass.set_bind_group(0, self.gradient_bind_group(None), &[]);
                    pass.set_vertex_buffer(1, self.path_instances.slice(start..start + len));
                    pass.draw_indexed(indices, base, 0..count);
                    draw_calls += 1;
                    self.counters.draw_breakdown.clip_masks += 1;
                    self.counters.stencil_mask_draws += 1;
                }
                DrawBatch::Offscreen { .. } | DrawBatch::RetainedLayerImage { .. } => {
                    let start = composite_offset;
                    composite_offset += std::mem::size_of::<GpuCompositeInstance>() as u64;
                    let bind_group = match batch {
                        #[cfg(not(incular_d3d11))]
                        DrawBatch::RetainedLayerImage {
                            key: RasterKey::Tile(mask),
                            ..
                        } => Some(&mask.bind_group),
                        DrawBatch::RetainedLayerImage {
                            key: RasterKey::Layer(key),
                            ..
                        } => self
                            .retained_layer_images
                            .get(key)
                            .map(|entry| &entry.bind_group),
                        DrawBatch::Offscreen { layer, .. } => {
                            self.offscreen_cache.get_mut(layer).map(|entry| {
                                entry.last_used_frame = self.counters.frames;
                                &entry.bind_group
                            })
                        }
                        _ => unreachable!(),
                    };
                    let Some(bind_group) = bind_group else {
                        continue;
                    };
                    pass.set_pipeline(self.composite_pipeline.get_for(stenciled)?);
                    pass.set_bind_group(0, bind_group, &[]);
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(
                        1,
                        self.composite_instances.slice(
                            start..start + std::mem::size_of::<GpuCompositeInstance>() as u64,
                        ),
                    );
                    pass.draw(0..6, 0..1);
                    draw_calls += 1;
                    self.counters.draw_breakdown.layers += 1;
                    self.counters.offscreen_composite_draws += 1;
                }
                DrawBatch::Filtered { layer, .. } => {
                    let start = composite_offset;
                    composite_offset += std::mem::size_of::<GpuCompositeInstance>() as u64;
                    if let Some(entry) = self.effect_cache.get_mut(layer) {
                        entry.last_used_frame = self.counters.frames;
                    } else {
                        continue;
                    }
                    let Some(entry) = self.effect_cache.get(layer) else {
                        continue;
                    };
                    pass.set_pipeline(self.composite_pipeline.get_for(stenciled)?);
                    pass.set_bind_group(0, &entry.bind_group, &[]);
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(
                        1,
                        self.composite_instances.slice(
                            start..start + std::mem::size_of::<GpuCompositeInstance>() as u64,
                        ),
                    );
                    pass.draw(0..6, 0..1);
                    draw_calls += 1;
                    self.counters.draw_breakdown.layers += 1;
                    self.counters.offscreen_composite_draws += 1;
                }
                DrawBatch::Shadow {
                    layer, instance, ..
                } => {
                    let start = composite_offset;
                    composite_offset += std::mem::size_of::<GpuCompositeInstance>() as u64;
                    let frame = self.counters.frames;
                    // A blurred shadow reads its coverage blur; an unblurred
                    // one reads the source, even beside a stale blur.
                    let entry = if instance.options[2] == 1. {
                        self.effect_cache
                            .get_mut(layer)
                            .map(|entry| (&mut entry.last_used_frame, &entry.bind_group))
                    } else {
                        self.offscreen_cache
                            .get_mut(layer)
                            .map(|entry| (&mut entry.last_used_frame, &entry.bind_group))
                    };
                    let Some((last_used_frame, bind_group)) = entry else {
                        continue;
                    };
                    *last_used_frame = frame;
                    pass.set_pipeline(self.composite_pipeline.get_for(stenciled)?);
                    pass.set_bind_group(0, bind_group, &[]);
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(
                        1,
                        self.composite_instances.slice(
                            start..start + std::mem::size_of::<GpuCompositeInstance>() as u64,
                        ),
                    );
                    pass.draw(0..6, 0..1);
                    draw_calls += 1;
                    self.counters.draw_breakdown.layers += 1;
                    self.counters.drop_shadow_composites += 1;
                }
                DrawBatch::Blend {
                    layer,
                    source,
                    mode,
                    instance,
                    ..
                } => {
                    let start = composite_offset;
                    let count = source.instance_count();
                    composite_offset +=
                        (count * std::mem::size_of::<GpuCompositeInstance>()) as u64;
                    #[cfg(not(incular_d3d11))]
                    if matches!(source, BlendSource::SolidRects(_))
                        && !batch_reads_destination(batch)
                    {
                        pass.set_pipeline(self.composite_pipeline.get_for(stenciled)?);
                        pass.set_bind_group(0, &self.opacity_ramp.bind_group, &[]);
                        pass.set_bind_group(
                            1,
                            &clip_bindings.group,
                            &[clip.soft_index() * clip_bindings.stride],
                        );
                        if !quad_bound {
                            quad_bound = true;
                            pass.set_vertex_buffer(0, self.mesh.slice(..));
                        }
                        pass.set_vertex_buffer(
                            1,
                            self.composite_instances.slice(start..composite_offset),
                        );
                        pass.draw(0..6, 0..count as u32);
                        self.counters.opacity_disjoint_rect_folds += 1;
                        self.counters.draw_breakdown.layers += 1;
                        draw_calls += 1;
                        continue;
                    }
                    let frame = self.counters.frames;
                    let (source_bind_group, source_view) = match source {
                        #[cfg(not(incular_d3d11))]
                        BlendSource::SolidRects(_) => {
                            // Binding zero must be populated but is never sampled.
                            let Some(snapshot) = destination_view else {
                                continue;
                            };
                            (None, snapshot)
                        }
                        BlendSource::Group => {
                            let Some(entry) = self.offscreen_cache.get_mut(layer) else {
                                continue;
                            };
                            entry.last_used_frame = frame;
                            (Some(&entry.bind_group), &*entry.target.color_view)
                        }
                        BlendSource::Effect => {
                            let Some(entry) = self.effect_cache.get_mut(layer) else {
                                continue;
                            };
                            entry.last_used_frame = frame;
                            (Some(&entry.bind_group), &*entry.target.color_view)
                        }
                    };
                    if !batch_reads_destination(batch) {
                        let Some(pipeline) = self
                            .fixed_blend_pipelines
                            .get(porter_duff_pipeline_index(*mode))
                        else {
                            continue;
                        };
                        pass.set_pipeline(pipeline.get_for(stenciled)?);
                        pass.set_bind_group(
                            0,
                            source_bind_group.expect("fixed blend requires a texture"),
                            &[],
                        );
                        if !quad_bound {
                            quad_bound = true;
                            pass.set_vertex_buffer(0, self.mesh.slice(..));
                        }
                        pass.set_vertex_buffer(
                            1,
                            self.composite_instances.slice(
                                start..start + std::mem::size_of::<GpuCompositeInstance>() as u64,
                            ),
                        );
                        pass.draw(0..6, 0..1);
                        self.counters.blend_fixed_function_draws += 1;
                        draw_calls += 1;
                        self.counters.draw_breakdown.layers += 1;
                        continue;
                    }
                    let Some(destination_view) = destination_view else {
                        continue;
                    };
                    let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("incular destination blend bind group"),
                        layout: &self.blend_bind_group_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(source_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(destination_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&self.blend_sampler),
                            },
                        ],
                    });
                    pass.set_pipeline(self.blend_pipeline.get_for(stenciled)?);
                    pass.set_bind_group(0, &bind_group, &[]);
                    #[cfg(not(incular_d3d11))]
                    pass.set_bind_group(
                        1,
                        &clip_bindings.group,
                        &[clip.soft_index() * clip_bindings.stride],
                    );
                    if !quad_bound {
                        quad_bound = true;
                        pass.set_vertex_buffer(0, self.mesh.slice(..));
                    }
                    pass.set_vertex_buffer(
                        1,
                        self.composite_instances.slice(start..composite_offset),
                    );
                    pass.draw(0..6, 0..count as u32);
                    if instance.options[3] == PRECISE_OPACITY_RESTORE {
                        #[cfg(not(incular_d3d11))]
                        let direct = matches!(source, BlendSource::SolidRects(_));
                        #[cfg(incular_d3d11)]
                        let direct = false;
                        if direct {
                            self.counters.opacity_disjoint_rect_folds += 1;
                        } else {
                            self.counters.offscreen_composite_draws += 1;
                        }
                    } else {
                        self.counters.blend_destination_read_draws += 1;
                    }
                    draw_calls += 1;
                    self.counters.draw_breakdown.layers += 1;
                }
                _ => {}
            }
        }
        drop(pass);
        #[cfg(feature = "gpu-profiling")]
        if let Some(query) = profiler_query {
            self.gpu_profiler.end_query(encoder, query);
            self.gpu_profiler.resolve_queries(encoder);
        }
        self.counters.draw_calls += u64::from(draw_calls);
        self.counters.text_draw_calls += u64::from(text_draw_calls);
        Ok((draw_calls, text_draw_calls))
    }
}

impl WgpuRenderer {
    /// Lends the frame's command encoder; see [`super::frame_commands`].
    pub(super) fn command_encoder(&mut self) -> CommandLease {
        self.commands.lease(&self.device)
    }

    /// Scheduling a cut is only safe after every encoder has returned.
    /// An outstanding lease could still reference pending upload slots.
    pub(super) fn submit(&mut self, encoder: CommandLease) {
        drop(encoder);
        if !self.commands.has_lease() && self.graph.ready() {
            self.flush_commands();
        }
    }

    /// Submits every queued command buffer in one queue submission, counted
    /// in [`GpuCounters::queue_submissions`]. The final prefix also
    /// includes the surface readback when requested and supported.
    /// Queue writes land before the submission that follows them, so
    /// until then each write needs bytes no queued pass reads: instance
    /// streams append and effect parameters take fresh ring slots, both
    /// starting over here.
    pub(super) fn flush_commands(&mut self) -> Option<wgpu::SubmissionIndex> {
        self.instance_cursor = Default::default();
        #[cfg(not(incular_d3d11))]
        self.indirect_glyphs.submitted();
        self.effect_param_slot = 0;
        self.graph.submitted();
        self.counters.queue_buffer_writes += self.uploads.flush(&self.queue);
        if self.commands.is_empty() {
            return None;
        }
        self.counters.queue_submissions += 1;
        let started = incular_core::time::Instant::now();
        #[cfg(not(incular_d3d11))]
        let submission = Some(self.queue.submit(self.commands.take()));
        #[cfg(incular_d3d11)]
        let submission = {
            self.queue.submit(self.commands.take());
            None
        };
        self.submit_us = self.submit_us.saturating_add(us_since(started));
        #[cfg(not(incular_d3d11))]
        for mip in self.pending_image_mips.drain(..) {
            self.shared
                .publish_image_mips(mip.id, &mip.source, mip.conversion);
        }
        submission
    }
}
