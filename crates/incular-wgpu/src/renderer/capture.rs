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
    #[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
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
        read_rgba8_texture(
            &self.device,
            &self.queue,
            &self.target._color,
            self.physical_size(),
            self.target.format,
            SurfaceAlphaRepresentation::Premultiplied,
        )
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

    /// Forgets which scene the surface shows, so the next [`Self::render`]
    /// draws and presents even an unchanged scene. Hosts call this when the
    /// platform may have discarded the window's pixels (an expose on an
    /// uncomposited X11 display, a window restored from occlusion).
    pub fn forget_presented_scene(&mut self) {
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
        if scene.display_list().has_layer_images() {
            self.prepare_retained_layer_images(scene.display_list().commands())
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
        let rasterized = self.raster_layer_image(scene);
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

        let target = rasterized.map_err(|error| error.to_string())?;
        Ok(self.owned_layer_image(target))
    }

    fn owned_layer_image(&self, target: OffscreenTarget) -> LayerGpuImage {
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
    #[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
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
            SlotFrame::baking(list.slot_table(), incular_core::time::Instant::now()),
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
            self.render_batches_into(&batches, scale, width, height, &output, label)?;
            return Ok(output);
        }
        let mut targets = DestinationTargets {
            first: output,
            second: None,
            width,
            height,
            last_used_frame: self.counters.frames,
        };
        let (current_first, ..) = self.render_destination_batches(
            &batches,
            scale,
            width,
            height,
            &mut targets,
            label,
            wgpu::Color::TRANSPARENT,
        )?;
        if current_first {
            if let Some(second) = targets.second.take() {
                self.offscreen_target_pool.recycle(second);
            }
            Ok(targets.first)
        } else {
            let output = targets
                .second
                .take()
                .expect("completed destination pass has a target");
            self.offscreen_target_pool.recycle(targets.first);
            Ok(output)
        }
    }

    #[cfg(incular_d3d11)]
    pub(super) fn capture_surface_texture(
        &self,
        texture: &wgpu::Texture,
    ) -> Result<CapturedFrame, String> {
        self.device
            .capture(texture, self.alpha_plan.representation())
            .map_err(|error| error.to_string())
    }

    #[cfg(not(incular_d3d11))]
    pub(super) fn capture_surface_texture(
        &self,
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
        read_rgba8_texture(
            &self.device,
            &self.queue,
            texture,
            (self.config.width, self.config.height),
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

#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
#[derive(Default)]
struct ReadbackReply {
    result: Option<Result<CapturedFrame, String>>,
    waker: Option<std::task::Waker>,
}

#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
type ReadbackJob = Box<dyn FnOnce() + Send>;

#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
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
fn read_rgba8_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    alpha_representation: crate::surface::SurfaceAlphaRepresentation,
) -> Result<CapturedFrame, String> {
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
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular RGBA8 readback"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("incular RGBA8 readback copy"),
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
    let submission = queue.submit(Some(encoder.finish()));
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
    let is_bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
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
        for pixel in row[..row_bytes].as_chunks::<4>().0 {
            let rgba = if is_bgra {
                [pixel[2], pixel[1], pixel[0], pixel[3]]
            } else {
                *pixel
            };
            rgba8.extend_from_slice(&alpha_representation.to_straight_rgba8(format, rgba));
        }
    }
    drop(mapped);
    buffer.unmap();
    Ok(CapturedFrame {
        width,
        height,
        rgba8,
    })
}

#[cfg(all(test, not(target_arch = "wasm32"), not(incular_d3d11)))]
mod follower_source_cache {
    use super::*;
    use incular_core::Color;
    use incular_rendering::{FollowerLayer, LayerAnchor, LayerLink, LayerTree};

    #[test]
    fn an_unchanged_effect_extent_does_not_reuse_a_follower_at_its_old_position() {
        let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
            Ok(renderer) => renderer,
            Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
                eprintln!("No GPU renderer for follower source cache: {error}");
                return;
            }
            Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
        };
        renderer.target_width = 100;
        renderer.target_height = 60;
        let area = Rect::from_origin_size(Offset::ZERO, Size::new(100., 60.));
        let tile = Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.));
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let target_parent = tree.create_transform(Transform::translation(Offset::new(12., 17.)));
        let link = LayerLink::new();
        let target = tree.create_leader(link.clone(), tile.size);
        let group = tree.create_opacity(128. / 255.);
        let follower = tree.create_follower(FollowerLayer {
            link,
            show_when_unlinked: false,
            offset: Offset::ZERO,
            target_anchor: LayerAnchor::TOP_LEFT,
            follower_anchor: LayerAnchor::TOP_LEFT,
            size: tile.size,
        });
        let mut picture = |rect, color| {
            let mut list = DisplayList::new();
            list.push(PaintCommand::Rect { rect, color });
            tree.create_picture(list, rect)
        };
        let black = picture(area, Color::BLACK);
        let white = picture(tile, Color::WHITE);
        tree.set_children(target_parent, vec![target]);
        tree.set_children(follower, vec![white]);
        tree.set_children(group, vec![black, follower]);
        tree.set_children(root, vec![target_parent, group]);
        tree.set_root(root);

        let raster = |renderer: &mut WgpuRenderer, tree: &mut LayerTree| {
            // Explicit screenshots normally isolate their caches from the
            // window. Keep the real lowering cache alive across these captures
            // so the test exercises reuse, not merely updated paint commands.
            let _ = tree.flatten();
            let scene = tree.record_offset_layer_for_image(root, area, 1.).unwrap();
            let target = renderer.raster_layer_image(&scene).unwrap();
            renderer.owned_layer_image(target).read_rgba8().unwrap()
        };
        let pixel = |image: &CapturedFrame, x: u32| {
            let byte = ((20 * image.width + x) * 4) as usize;
            <[u8; 4]>::try_from(&image.rgba8[byte..byte + 4]).unwrap()
        };
        let half_white = [255, 255, 255, 128];
        let half_black = [0, 0, 0, 128];
        let first = raster(&mut renderer, &mut tree);
        assert_eq!(
            (pixel(&first, 15), pixel(&first, 65)),
            (half_white, half_black)
        );
        let misses = renderer.counters.offscreen_group_cache_misses;
        let hits = renderer.counters.offscreen_group_cache_hits;
        assert_eq!(raster(&mut renderer, &mut tree).rgba8, first.rgba8);
        assert_eq!(renderer.counters.offscreen_group_cache_misses, misses);
        assert_eq!(renderer.counters.offscreen_group_cache_hits, hits + 1);

        tree.update_transform(target_parent, Transform::translation(Offset::new(62., 17.)));
        let moved = raster(&mut renderer, &mut tree);
        assert_eq!(
            (pixel(&moved, 15), pixel(&moved, 65)),
            (half_black, half_white)
        );
        assert_eq!(renderer.counters.offscreen_group_cache_misses, misses + 1);
        assert_eq!(raster(&mut renderer, &mut tree).rgba8, moved.rgba8);
        assert_eq!(renderer.counters.offscreen_group_cache_hits, hits + 2);
    }
}

#[cfg(all(test, target_os = "linux", not(incular_d3d11)))]
mod flattened_scene_tests {
    use super::*;
    use incular_core::{Color, Size};
    use incular_painting::{ColorFilter, ImageFilter, LayerTree, flutter_layer_opacity};

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
    }

    fn picture(tree: &mut LayerTree, bounds: Rect, argb: u32) -> incular_painting::LayerId {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::from_argb32(argb),
        });
        tree.create_picture(list, bounds)
    }

    #[test]
    fn a_flattened_unclipped_backdrop_fills_its_isolated_opacity_target() {
        let expected = include_bytes!(
            "../../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/parent-opacity-unclipped.rgba"
        );
        for (variant, mode) in [BlendMode::Src, BlendMode::Multiply]
            .into_iter()
            .enumerate()
        {
            let mut layers = LayerTree::new();
            let root = layers.create_transform(Transform::IDENTITY);
            let blue = picture(&mut layers, rect(0., 0., 16., 16.), 0xff0000ff);
            let opacity = layers.create_opacity(flutter_layer_opacity(0.5));
            let backdrop = layers.create_backdrop_filter(GaussianBlur::uniform(0.), mode, true);
            let red = ColorFilter::mode(Color::from_argb32(0x80ff0000), BlendMode::Src).unwrap();
            layers.update_backdrop_image_filter(backdrop, Some(ImageFilter::color(red)));
            let marker = rect(7., 6., 3., 4.);
            let green = picture(&mut layers, marker, 0xff00ff00);
            let yellow = picture(&mut layers, marker, 0xffffff00);
            layers.set_children(backdrop, vec![green]);
            layers.set_children(opacity, vec![backdrop, yellow]);
            layers.set_children(root, vec![blue, opacity]);
            layers.set_root(root);
            // Flatten directly, without OffsetLayer.toImage's extra cull rect.
            let scene = layers.flatten();
            assert!(
                !scene
                    .commands()
                    .iter()
                    .any(|op| matches!(op, PaintCommand::PushClip { .. }))
            );
            let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new_headless()) else {
                assert!(
                    std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none(),
                    "wgpu adapter required"
                );
                return;
            };
            renderer.target_width = 16;
            renderer.target_height = 16;
            let output = renderer
                .raster_display_list(&scene, 16, 16, 1., Transform::IDENTITY)
                .unwrap();
            let frame = renderer.owned_layer_image(output).read_rgba8().unwrap();
            let expected = &expected[variant * 1024..(variant + 1) * 1024];
            assert_eq!(frame.rgba8.len(), expected.len());
            let difference = frame
                .rgba8
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .enumerate()
                .find(|(_, (native, flutter))| native != flutter);
            assert_eq!(difference, None, "direct unbounded backdrop {mode:?}");
            let entry = renderer.offscreen_cache.get(&opacity).unwrap();
            assert_eq!((entry.width, entry.height), (16, 16));

            // Grow the target without replacing its layers or changing the
            // child pictures. The newly reachable destination also receives
            // the filter; the old backing cannot be reused as-is.
            renderer.target_width = 24;
            renderer.target_height = 20;
            let grown = renderer
                .raster_display_list(&scene, 24, 20, 1., Transform::IDENTITY)
                .unwrap();
            let grown = renderer.owned_layer_image(grown).read_rgba8().unwrap();
            let corner = (18 * 24 + 22) * 4;
            assert_eq!(grown.rgba8[corner..corner + 4], [255, 0, 0, 64]);
            let entry = renderer.offscreen_cache.get(&opacity).unwrap();
            assert_eq!((entry.width, entry.height), (24, 20));
        }
    }
    #[test]
    fn a_clipped_backdrop_preserves_its_receiving_rect_on_a_transparent_surface() {
        let expected = include_bytes!(
            "../../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/transparent-surface-clip.rgba"
        );
        for (variant, mode) in [BlendMode::SrcOver, BlendMode::Src].into_iter().enumerate() {
            let mut layers = LayerTree::new();
            let clip = layers.create_clip_rect(rect(3., 3., 10., 10.));
            let backdrop = layers.create_backdrop_filter(GaussianBlur::uniform(0.), mode, true);
            let red = ColorFilter::mode(Color::from_argb32(0x80ff0000), BlendMode::Src).unwrap();
            layers.update_backdrop_image_filter(backdrop, Some(ImageFilter::color(red)));
            let marker = picture(&mut layers, rect(7., 6., 3., 4.), 0xff00ff00);
            layers.set_children(backdrop, vec![marker]);
            layers.set_children(clip, vec![backdrop]);
            layers.set_root(clip);
            let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new_headless()) else {
                assert!(
                    std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none(),
                    "wgpu adapter required"
                );
                return;
            };
            for (step, (x, y, enabled)) in [
                (3., 3., true),
                (1., 4., true),
                (1., 4., false),
                (1., 4., true),
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(layers.update_clip(clip, rect(x, y, 10., 10.)), step == 1);
                assert_eq!(
                    layers.update_backdrop_filter(
                        backdrop,
                        GaussianBlur::uniform(0.),
                        mode,
                        enabled
                    ),
                    step >= 2,
                );
                let scene = layers.flatten();
                let (origin, width, height) =
                    if crate::compositor::commands_have_destination_blend(scene.commands()) {
                        crate::compositor::destination_composition_scope(&scene, 1., 16, 16)
                    } else {
                        (Offset::ZERO, 16, 16)
                    };
                renderer.begin_backdrop_frame();
                renderer.target_width = width;
                renderer.target_height = height;
                renderer.target_origin = origin;
                let output = renderer
                    .raster_display_list(
                        &scene,
                        width,
                        height,
                        1.,
                        Transform::translation(Offset::ZERO - origin),
                    )
                    .unwrap();
                let frame = renderer.owned_layer_image(output).read_rgba8().unwrap();
                let mut actual = [0; 1024];
                for y in 0..height as usize {
                    let w = width as usize * 4;
                    let start = ((y + origin.y as usize) * 16 + origin.x as usize) * 4;
                    actual[start..start + w].copy_from_slice(&frame.rgba8[y * w..(y + 1) * w]);
                }
                let base = (variant * 4 + step) * 1024;
                let expected = &expected[base..base + 1024];
                let first = actual
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .enumerate()
                    .find(|(_, (native, flutter))| native != flutter);
                assert_eq!(
                    first,
                    None,
                    "{mode:?} step {step} at composition scope {:?}",
                    (origin, width, height)
                );
                let expected_scope = if enabled {
                    (Offset::new(x, y), 10, 10)
                } else {
                    (Offset::ZERO, 16, 16)
                };
                assert_eq!((origin, width, height), expected_scope);
            }
        }
    }
}
