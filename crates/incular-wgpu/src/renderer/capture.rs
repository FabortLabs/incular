use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

/// An offscreen image whose raster work was submitted to wgpu. Dimensions
/// are available immediately; transferring pixels to the CPU waits for
/// the submitted work. Dropping the image releases its texture.
pub struct LayerGpuImage {
    pub(super) target: OffscreenTarget,
    ownership: Arc<AtomicUsize>,
    #[cfg(debug_assertions)]
    _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
    device: wgpu::Device,
    #[cfg(not(incular_d3d11))]
    queue: wgpu::Queue,
}

impl Drop for LayerGpuImage {
    fn drop(&mut self) {
        self.ownership.fetch_sub(1, Ordering::Relaxed);
    }
}

impl LayerGpuImage {
    #[must_use]
    pub const fn physical_size(&self) -> (u32, u32) {
        (self.target.width, self.target.height)
    }

    /// Waits for a native readback without blocking the caller's executor.
    /// Explicit asynchronous captures share a lazily created worker.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn read_rgba8_async(self) -> Result<CapturedFrame, String> {
        use std::{future::poll_fn, sync::Mutex, task::Poll};

        let reply = Arc::new(Mutex::new(ReadbackReply::default()));
        let worker_reply = reply.clone();
        readback_worker()?
            .send(Box::new(move || {
                let result = self.read_rgba8();
                let wake = {
                    let mut reply = worker_reply.lock().expect("readback reply lock");
                    reply.result = Some(result);
                    reply.waker.take()
                };
                if let Some(waker) = wake {
                    waker.wake();
                }
            }))
            .map_err(|_| "GPU readback worker stopped".to_owned())?;
        poll_fn(|context| {
            let mut reply = reply.lock().expect("readback reply lock");
            if let Some(result) = reply.result.take() {
                Poll::Ready(result)
            } else {
                reply.waker = Some(context.waker().clone());
                Poll::Pending
            }
        })
        .await
    }

    /// Browser readback waits on the map callback instead of polling the
    /// device with a blocking wait (which browsers cannot do).
    #[cfg(target_arch = "wasm32")]
    pub async fn read_rgba8_async(self) -> Result<CapturedFrame, String> {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("incular owned layer readback"),
            });
        let copy = record_readback(
            &self.device,
            &mut encoder,
            &self.target._color,
            self.physical_size(),
        )?;
        self.queue.submit(Some(encoder.finish()));
        let (sender, mut receiver) = futures_channel::oneshot::channel();
        copy.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        let started = incular_core::time::now();
        loop {
            // WebGPU resolves map callbacks on the event loop. WebGL may
            // also need a non-blocking device poll to deliver the callback.
            let _ = self.device.poll(wgpu::PollType::Poll);
            if let Some(result) = receiver
                .try_recv()
                .map_err(|_| "GPU capture mapping cancelled".to_owned())?
            {
                result.map_err(|error| format!("GPU capture mapping failed: {error:?}"))?;
                break;
            }
            if started.elapsed() >= Duration::from_secs(5) {
                return Err("GPU capture mapping timed out".into());
            }
            crate::picture_capture::yield_browser()
                .await
                .map_err(|error| error.to_string())?;
        }
        let mapped = copy
            .buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|error| format!("GPU capture mapping could not be read: {error:?}"))?;
        let row_bytes = copy.row_bytes as usize;
        let stride = copy.padded_row_bytes as usize;
        let capacity = row_bytes
            .checked_mul(copy.height as usize)
            .ok_or("capture output size overflowed")?;
        let mut rgba8 = Vec::with_capacity(capacity);
        let rows_per_turn = (256 * 1024 / row_bytes).max(1);
        let alpha = crate::surface::SurfaceAlphaRepresentation::Premultiplied;
        for (index, row) in mapped.chunks(stride).take(copy.height as usize).enumerate() {
            if index != 0 && index % rows_per_turn == 0 {
                crate::picture_capture::yield_browser()
                    .await
                    .map_err(|error| error.to_string())?;
            }
            append_readback_row(&mut rgba8, &row[..row_bytes], self.target.format, alpha);
        }
        drop(mapped);
        copy.buffer.unmap();
        Ok(CapturedFrame {
            width: copy.width,
            height: copy.height,
            rgba8,
        })
    }

    /// Reads canonical straight-alpha RGBA8 pixels after rendering completes.
    /// This blocking native operation can run separately from presentation.
    pub fn read_rgba8(&self) -> Result<CapturedFrame, String> {
        use crate::surface::SurfaceAlphaRepresentation;

        if cfg!(target_arch = "wasm32") {
            return Err("synchronous GPU capture readback is unavailable in browsers".into());
        }
        #[cfg(incular_d3d11)]
        return self
            .device
            .capture(
                &self.target._color,
                SurfaceAlphaRepresentation::Premultiplied,
            )
            .map_err(|error| error.to_string());
        #[cfg(not(incular_d3d11))]
        {
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("incular owned layer readback"),
                });
            let copy = record_readback(
                &self.device,
                &mut encoder,
                &self.target._color,
                self.physical_size(),
            )?;
            let submission = self.queue.submit(Some(encoder.finish()));
            resolve_readback(
                &self.device,
                copy,
                submission,
                self.target.format,
                SurfaceAlphaRepresentation::Premultiplied,
            )
        }
    }
}

impl WgpuRenderer {
    /// Drives wgpu-profiler's asynchronous query mappings without blocking.
    /// The profiler owns the query/readback buffers and returns the oldest
    /// completed scope tree when the GPU has finished it.
    #[cfg(feature = "gpu-profiling")]
    pub(super) fn pump_gpu_profiler(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
        let Some(results) = self
            .gpu_profiler
            .process_finished_frame(self.queue.get_timestamp_period())
        else {
            return;
        };
        let frame = self
            .profiler_frames
            .pop_front()
            .unwrap_or(self.counters.frames);
        if let Some(main_pass_us) = query_duration_us(&results, "incular retained compositor pass")
        {
            self.latest_gpu_timing = Some(GpuFrameTimings {
                frame,
                main_pass_us,
            });
        }
    }

    /// Schedules a readback of the next successfully rendered surface frame.
    /// The request is consumed by [`Self::render`], so ordinary frames do not
    /// pay for a GPU-to-CPU copy.
    pub fn request_capture(&mut self) {
        self.capture_requested = true;
    }

    /// Holds finished frames back while `gate` is armed. Give a gate only to
    /// a renderer that presents on another thread than the one opening it.
    pub fn set_present_gate(&mut self, gate: Arc<crate::PresentGate>) {
        self.present_gate = Some(gate);
    }

    /// The gate given to [`Self::set_present_gate`].
    #[must_use]
    pub const fn present_gate(&self) -> Option<&Arc<crate::PresentGate>> {
        self.present_gate.as_ref()
    }

    /// Forgets which scene the surface shows, so the next [`Self::render`]
    /// draws and presents even an unchanged scene. Hosts call this when the
    /// platform may have discarded the window's pixels (an expose on an
    /// uncomposited X11 display, a window restored from occlusion).
    pub fn forget_presented_scene(&mut self) {
        #[cfg(not(incular_d3d11))]
        self.scroll_reuse.invalidate();
        self.presented_scene = None;
    }

    /// Takes the most recent completed capture, if one was requested.
    pub fn take_capture(&mut self) -> Option<Result<CapturedFrame, String>> {
        self.last_capture.take()
    }

    /// Number of owned GPU layer-capture handles still alive for this
    /// renderer. A dropped handle releases ownership even if its queued
    /// GPU submission has not finished yet.
    #[must_use]
    pub fn owned_layer_image_count(&self) -> usize {
        self.owned_layer_images.load(Ordering::Relaxed)
    }

    /// Submits a retained layer image without configuring or presenting the
    /// window surface. Returns an owned GPU image without waiting for a
    /// GPU-to-CPU copy.
    pub fn submit_layer_image(
        &mut self,
        scene: &incular_painting::LayerImageScene,
    ) -> Result<LayerGpuImage, String> {
        if self.shared.inner.gpu.is_lost() {
            return Err(RendererError::DeviceLost.to_string());
        }
        let (width, height) = scene.physical_size();
        let scale = scene.pixel_ratio() as f32;
        if !scale.is_finite() || scale <= 0. {
            return Err("layer image scale is not representable by the renderer".into());
        }
        let limit = self.device.limits().max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(RendererError::OffscreenTargetTooLarge {
                width,
                height,
                limit,
            }
            .to_string());
        }
        let format = self.config.format;
        if !matches!(
            format,
            wgpu::TextureFormat::Rgba8Unorm
                | wgpu::TextureFormat::Rgba8UnormSrgb
                | wgpu::TextureFormat::Bgra8Unorm
                | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            return Err("layer image capture requires an RGBA8-compatible target".into());
        }
        let _recording = self.shared.start_recording();
        // The image's passes go in a submission of their own: it swaps
        // the clip table and caches the frame's recorded passes may read.
        self.flush_commands();
        if scene.display_list().has_layer_images() {
            self.prepare_retained_layer_images(
                scene.display_list().commands(),
                scene.display_list().slot_table().is_none().then_some(
                    super::layer_images::LayerImageVisibility {
                        transform: Transform::IDENTITY,
                        scale,
                        width,
                        height,
                    },
                ),
            )
            .map_err(|error| error.to_string())?;
        }
        let saved_target = (self.target_width, self.target_height, self.target_origin);
        let saved_scope = self.backdrop_scope;
        self.next_backdrop_scope += 1;
        self.backdrop_scope = self.next_backdrop_scope;
        self.target_width = width;
        self.target_height = height;
        self.target_origin = Offset::ZERO;
        #[cfg(not(incular_d3d11))]
        let saved_soft_clips = std::mem::take(&mut self.soft_clips);

        // Layer addresses and generation counters are local to their
        // LayerTree. A snapshot can come from another tree or crop, so
        // never read from or mutate the active window's layer caches.
        let saved_sources = std::mem::take(&mut self.offscreen_cache);
        let saved_canvas_group_count = std::mem::take(&mut self.canvas_group_count);
        let saved_effects = std::mem::take(&mut self.effect_cache);
        let saved_backdrop_captures = std::mem::take(&mut self.backdrop_captures);
        let saved_backdrop_targets = std::mem::take(&mut self.backdrop_capture_targets);
        let saved_backdrop_regions = std::mem::take(&mut self.backdrop_capture_regions);
        let saved_bytes = (
            self.counters.offscreen_cached_bytes,
            self.counters.effect_cached_bytes,
            self.counters.effect_chain_cached_bytes,
        );
        let rasterized = self.with_batch_scratch(|renderer| renderer.raster_layer_image(scene));
        // Submitted before the clip table and caches are restored, and
        // before the caller can read the image back.
        self.flush_commands();
        self.canvas_group_count = saved_canvas_group_count;
        // Submitted GPU work owns the temporary textures until it is
        // finished. Recycle allocations for later submissions, not their
        // contents, and restore the foreground caches even on failure.
        for (_, entry) in std::mem::replace(&mut self.offscreen_cache, saved_sources) {
            self.offscreen_target_pool.recycle(entry.target);
        }
        for (_, entry) in std::mem::replace(&mut self.effect_cache, saved_effects) {
            self.offscreen_target_pool.recycle(entry.target);
        }
        for (_, (target, _)) in
            std::mem::replace(&mut self.backdrop_capture_targets, saved_backdrop_targets)
        {
            self.offscreen_target_pool.recycle(target);
        }
        self.backdrop_captures = saved_backdrop_captures;
        self.backdrop_capture_regions = saved_backdrop_regions;
        (
            self.counters.offscreen_cached_bytes,
            self.counters.effect_cached_bytes,
            self.counters.effect_chain_cached_bytes,
        ) = saved_bytes;
        #[cfg(not(incular_d3d11))]
        {
            self.soft_clips = saved_soft_clips;
        }
        (self.target_width, self.target_height, self.target_origin) = saved_target;
        self.backdrop_scope = saved_scope;
        self.shared.flush_glyph_uploads();
        self.frame_pinned_glyph_pages.clear();
        self.shared.release_glyph_frame_protection();

        // A capture-only renderer also needs to age its mesh pages.
        self.evict_unused_path_meshes();
        if !self.preparing_nested {
            self.settle_view_budget(true);
        }
        let target = rasterized.map_err(|error| error.to_string())?;
        Ok(self.owned_layer_image(target))
    }

    pub(super) fn owned_layer_image(&self, target: OffscreenTarget) -> LayerGpuImage {
        self.owned_layer_images.fetch_add(1, Ordering::Relaxed);
        LayerGpuImage {
            target,
            ownership: self.owned_layer_images.clone(),
            #[cfg(debug_assertions)]
            _allocation: incular_core::memory::allocations::ObjectLifetime::new_if_observed(
                "rendering",
                "LayerGpuImage",
            ),
            device: self.device.clone(),
            #[cfg(not(incular_d3d11))]
            queue: self.queue.clone(),
        }
    }

    /// Submits and reads a layer image in one native operation.
    pub fn capture_layer_image(
        &mut self,
        scene: &incular_painting::LayerImageScene,
    ) -> Result<CapturedFrame, String> {
        if cfg!(target_arch = "wasm32") {
            return Err("synchronous GPU capture readback is unavailable in browsers".into());
        }
        self.submit_layer_image(scene)?.read_rgba8()
    }

    /// Submits a retained layer image and resolves once its native pixels
    /// have been read, without waiting on the application's UI executor.
    pub fn capture_layer_image_async(
        &mut self,
        scene: &incular_painting::LayerImageScene,
    ) -> impl std::future::Future<Output = Result<CapturedFrame, String>> + use<> {
        let image = self.submit_layer_image(scene);
        async move { image?.read_rgba8_async().await }
    }

    fn raster_layer_image(
        &mut self,
        scene: &incular_painting::LayerImageScene,
    ) -> Result<OffscreenTarget, RendererError> {
        let (width, height) = scene.physical_size();
        self.raster_display_list(
            scene.display_list(),
            width,
            height,
            scene.pixel_ratio() as f32,
            Transform::IDENTITY,
        )
    }

    fn raster_display_list(
        &mut self,
        list: &DisplayList,
        width: u32,
        height: u32,
        scale: f32,
        world_to_target: Transform,
    ) -> Result<OffscreenTarget, RendererError> {
        // The image shows its slots where they are now; the window's slot
        // table does not reach it.
        let window_slots = std::mem::replace(
            &mut self.slots,
            SlotFrame::baking(list.slot_table(), incular_core::time::now()),
        );
        let window_slot = std::mem::take(&mut self.lowering_slot);
        let batches = self.lower_commands(
            list.commands(),
            scale,
            world_to_target,
            ClipState::Unbounded,
        );
        self.slots = window_slots;
        self.lowering_slot = window_slot;
        let batches = batches?;
        let label = "incular retained boundary image";
        let output = self.create_offscreen_target(width, height, label);
        if !batches.iter().any(batch_reads_destination) {
            let result = self.render_batches_into(&batches, scale, width, height, &output);
            crate::batch_vecs::recycle(batches);
            result?;
            return Ok(output);
        }
        let mut targets = DestinationTargets {
            first: output,
            second: None,
            width,
            height,
            last_used_frame: self.counters.frames,
        };
        let result = self.render_destination_batches(
            &batches,
            scale,
            width,
            height,
            &mut targets,
            wgpu::Color::TRANSPARENT,
        );
        crate::batch_vecs::recycle(batches);
        result?;
        if let Some(second) = targets.second.take() {
            self.offscreen_target_pool.recycle(second);
        }
        Ok(targets.first)
    }

    #[cfg(incular_d3d11)]
    pub(super) fn capture_surface_texture(
        &mut self,
        texture: &wgpu::Texture,
    ) -> Result<CapturedFrame, String> {
        self.flush_commands();
        self.device
            .capture(texture, self.alpha_plan.representation())
            .map_err(|error| error.to_string())
    }

    #[cfg(not(incular_d3d11))]
    pub(super) fn capture_surface_texture(
        &mut self,
        texture: &wgpu::Texture,
    ) -> Result<CapturedFrame, String> {
        if !self.capture_supported {
            return Err(
                "the surface does not support COPY_SRC or is not an RGBA8-compatible format".into(),
            );
        }
        // Readback completes on a later browser task; this call must not block.
        if cfg!(target_arch = "wasm32") {
            return Err("synchronous GPU capture readback is unavailable in browsers".into());
        }
        // Record the terminal surface read on the frame encoder. The
        // owned layer path above may run on another thread after the
        // renderer is gone, so it still has its own queue submission.
        let mut encoder = self.command_encoder();
        let copy = record_readback(
            &self.device,
            &mut encoder,
            texture,
            (self.config.width, self.config.height),
        )?;
        drop(encoder);
        let submission = self.flush_commands().expect("surface copy is recorded");
        resolve_readback(
            &self.device,
            copy,
            submission,
            self.config.format,
            self.alpha_plan.representation(),
        )
    }

    #[must_use]
    pub fn gpu_timing_supported(&self) -> bool {
        cfg!(feature = "gpu-profiling")
            && self
                .device
                .features()
                .contains(wgpu::Features::TIMESTAMP_QUERY)
    }

    /// Latest asynchronously-resolved GPU timing, when supported.
    #[must_use]
    pub const fn gpu_frame_timings(&self) -> Option<GpuFrameTimings> {
        self.latest_gpu_timing
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct ReadbackReply {
    result: Option<Result<CapturedFrame, String>>,
    waker: Option<std::task::Waker>,
}

#[cfg(not(target_arch = "wasm32"))]
type ReadbackJob = Box<dyn FnOnce() + Send>;

#[cfg(not(target_arch = "wasm32"))]
fn readback_worker() -> Result<&'static std::sync::mpsc::Sender<ReadbackJob>, String> {
    use std::sync::{OnceLock, mpsc};

    static WORKER: OnceLock<Result<mpsc::Sender<ReadbackJob>, String>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<ReadbackJob>();
            std::thread::Builder::new()
                .name("incular-image-readback".into())
                .spawn(move || {
                    while let Ok(job) = receiver.recv() {
                        job();
                    }
                })
                .map_err(|error| {
                    format!("could not start the GPU image readback worker: {error}")
                })?;
            Ok(sender)
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[cfg(not(incular_d3d11))]
struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    row_bytes: u32,
    padded_row_bytes: u32,
}

#[cfg(not(incular_d3d11))]
fn record_readback(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    (width, height): (u32, u32),
) -> Result<Readback, String> {
    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| "capture row size overflowed".to_owned())?;
    let padded_row_bytes = row_bytes
        .checked_add(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT - 1)
        .ok_or_else(|| "capture padded row size overflowed".to_owned())?
        / wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer_size = u64::from(padded_row_bytes)
        .checked_mul(u64::from(height))
        .ok_or_else(|| "capture buffer size overflowed".to_owned())?;
    if buffer_size > device.limits().max_buffer_size {
        return Err("capture readback exceeds the device buffer limit".into());
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular RGBA8 readback"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row_bytes),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    Ok(Readback {
        buffer,
        width,
        height,
        row_bytes,
        padded_row_bytes,
    })
}

#[cfg(not(incular_d3d11))]
fn resolve_readback(
    device: &wgpu::Device,
    copy: Readback,
    submission: wgpu::SubmissionIndex,
    format: wgpu::TextureFormat,
    alpha_representation: crate::surface::SurfaceAlphaRepresentation,
) -> Result<CapturedFrame, String> {
    let Readback {
        buffer,
        width,
        height,
        row_bytes,
        padded_row_bytes,
    } = copy;
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(5)),
        })
        .map_err(|error| format!("GPU capture readback timed out: {error}"))?;
    receiver
        .recv_timeout(Duration::from_secs(5))
        .map_err(|error| format!("GPU capture mapping did not complete: {error}"))?
        .map_err(|error| format!("GPU capture mapping failed: {error:?}"))?;
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|error| format!("GPU capture mapping could not be read: {error:?}"))?;
    let mut rgba8 = Vec::with_capacity(
        usize::try_from(row_bytes)
            .ok()
            .and_then(|row| {
                usize::try_from(height)
                    .ok()
                    .and_then(|height| row.checked_mul(height))
            })
            .ok_or_else(|| "capture output size overflowed".to_owned())?,
    );
    let padded_row_bytes = usize::try_from(padded_row_bytes)
        .map_err(|_| "capture row size does not fit in usize".to_owned())?;
    let row_bytes = usize::try_from(row_bytes)
        .map_err(|_| "capture row size does not fit in usize".to_owned())?;
    for row in mapped.chunks(padded_row_bytes).take(height as usize) {
        append_readback_row(&mut rgba8, &row[..row_bytes], format, alpha_representation);
    }
    drop(mapped);
    buffer.unmap();
    Ok(CapturedFrame {
        width,
        height,
        rgba8,
    })
}

#[cfg(not(incular_d3d11))]
fn append_readback_row(
    output: &mut Vec<u8>,
    row: &[u8],
    format: wgpu::TextureFormat,
    alpha: crate::surface::SurfaceAlphaRepresentation,
) {
    let is_bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    for pixel in row.as_chunks::<4>().0 {
        let rgba = if is_bgra {
            [pixel[2], pixel[1], pixel[0], pixel[3]]
        } else {
            *pixel
        };
        output.extend_from_slice(&alpha.to_straight_rgba8(format, rgba));
    }
}
