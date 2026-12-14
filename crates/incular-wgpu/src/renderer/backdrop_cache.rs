//! Reuse of backdrop-filter results across frames.
//!
//! A backdrop stage filters the part of its target painted before it. Run
//! naively it costs a capture copy, the filter passes and a split of the
//! target's render pass on every frame the window repaints, even when the
//! repaint was a spinner in another corner. This module names everything a
//! stage's result depends on in one signature; a stage whose signature is
//! the one its retained result was produced from draws that result again
//! and costs nothing.
//!
//! The signature covers, in painter order, each draw before the stage that
//! can touch the pixels the stage reads: its instance data, its clip, and
//! the identity of every texture it samples. Images and gradients are
//! immutable under their ids, glyph pages under their generation, and
//! retained layer textures under the revision stamped when they were
//! rendered. Stencil writes are pixel-local: each draw names its own
//! stencil reference, so only writes reaching the input can affect it.
//! A draw entirely outside the input cannot change it, which lets a
//! small animation elsewhere leave the glass above it alone.

#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use super::*;

/// Device pixels added around a draw's computed bounds: the analytic edge
/// ramp of a rounded rectangle and float rounding both stay inside it.
const BOUNDS_PAD: f32 = 3.;
const _: () = assert!(BOUNDS_PAD >= PATH_FRINGE);

/// What the destination path does at one `Backdrop` batch.
#[derive(Clone, Copy, Debug)]
pub(super) struct BackdropPlan {
    /// Identity of everything the stage's result depends on.
    pub(super) signature: u64,
    /// The retained result was produced from this signature.
    pub(super) reuse: bool,
    /// The stage copies the target: it takes the capture and some stage
    /// reading that capture has to run.
    pub(super) capture: bool,
    /// This stage records the final read of its source capture.
    pub(super) release: bool,
}

impl BackdropPlan {
    /// The stage neither reads nor writes anything this frame.
    pub(super) const fn is_idle(self) -> bool {
        self.reuse && !self.capture
    }
}

// Batch indices delimit the signature input, whereas plan indices
// schedule the copy and release. Each isolated target plans its own
// captures, even if a child and its parent use the same BackdropKey.
struct CaptureLifetime {
    end: usize,
    producer: usize,
    last_reader: Option<usize>,
}

impl WgpuRenderer {
    /// Plans every `Backdrop` batch of `batches`, in order. `clear` is what
    /// the target holds before the first batch.
    pub(super) fn plan_backdrops(
        &self,
        batches: &[DrawBatch],
        scale: f32,
        width: u32,
        height: u32,
        clear: wgpu::Color,
    ) -> Vec<BackdropPlan> {
        if !batches
            .iter()
            .any(|batch| matches!(batch, DrawBatch::Backdrop { .. }))
        {
            return Vec::new();
        }
        let glyph_generations = self.glyph_page_generations(batches);
        // Soft clip indices are local to this lowering. Include the table
        // once by digest for draws using it: identical scissors can hide
        // different clip curves, parents, or analytic scan data.
        #[cfg(not(incular_d3d11))]
        let soft_clips = {
            let mut hash = DefaultHasher::new();
            hash.write(bytemuck::cast_slice(&self.soft_clips));
            hash.finish()
        };
        #[cfg(incular_d3d11)]
        let soft_clips = 0;
        // Signatures of the stages planned so far: a later stage reading
        // an earlier one's composite depends on what that stage shows.
        let mut signatures = HashMap::new();
        let mut captures = HashMap::new();
        let mut plans = Vec::new();
        for (index, batch) in batches.iter().enumerate() {
            let DrawBatch::Backdrop {
                layer,
                sample,
                op,
                region,
                ..
            } = batch
            else {
                continue;
            };
            // A shared capture holds the target as it was when the first
            // stage of its key ran, not as it is here.
            let stage = plans.len();
            let capture = match sample {
                incular_painting::BackdropSample::Capture => Some(
                    captures
                        .entry(*layer)
                        .insert_entry(CaptureLifetime {
                            end: index,
                            producer: stage,
                            last_reader: None,
                        })
                        .into_mut(),
                ),
                incular_painting::BackdropSample::Shared(first) => captures.get_mut(first),
            };
            let end = capture.as_ref().map_or(index, |source| source.end);
            let mut hasher = DefaultHasher::new();
            (width, height, scale.to_bits(), self.device_generation).hash(&mut hasher);
            [clear.r, clear.g, clear.b, clear.a]
                .map(f64::to_bits)
                .hash(&mut hasher);
            // The filter's parameters are small plain values; their debug
            // form distinguishes every one of them.
            format!("{op:?}").hash(&mut hasher);
            hash_pixel_rect(&mut hasher, region.input);
            hash_pixel_rect(&mut hasher, region.output);
            let source = BackdropSource {
                region: region.input,
                scale,
                width,
                height,
                soft_clips,
                signatures: &signatures,
                glyph_generations: &glyph_generations,
            };
            for painted in &batches[..end] {
                self.hash_backdrop_source(&mut hasher, painted, &source);
            }
            let signature = hasher.finish();
            // Isolated backdrop groups repaint their texture during execution.
            // A later reader must not reuse a signature computed from its
            // previous-frame texture revision.
            let reads_source_group = batches[..end].iter().any(|earlier| {
                matches!(earlier, DrawBatch::Backdrop { group: Some(group), .. }
                    if group.bounds.touches(region.input))
            });
            let reuse = !reads_source_group
                && self.effect_cache.get(layer).is_some_and(|entry| {
                    entry.backdrop_signature == Some(signature)
                        && entry.device_generation == self.device_generation
                });
            signatures.insert(*layer, signature);
            plans.push(BackdropPlan {
                signature,
                reuse,
                capture: false,
                release: false,
            });
            // A cached producer may still owe a copy to a later reader.
            // Conversely a cached reader samples only its retained result;
            // it must not extend the lifetime past the last actual filter.
            if !reuse && let Some(source) = capture {
                plans[source.producer].capture = true;
                if let Some(previous) = source.last_reader.replace(stage) {
                    plans[previous].release = false;
                }
                plans[stage].release = true;
            }
        }
        plans
    }

    /// The atlas generation of every glyph page `batches` draw from. A page
    /// keeps its texels until it is retired, which advances its generation.
    fn glyph_page_generations(&self, batches: &[DrawBatch]) -> HashMap<u16, Option<u64>> {
        let mut pages: HashMap<u16, Option<u64>> = batches
            .iter()
            .filter_map(|batch| match batch {
                DrawBatch::Glyphs { page, .. } => Some((*page, None)),
                _ => None,
            })
            .collect();
        if pages.is_empty() {
            return pages;
        }
        let shared = self
            .shared
            .inner
            .resources
            .lock()
            .expect("shared resource lock");
        for (page, generation) in &mut pages {
            *generation = shared.glyph_atlas.page_generation(*page);
        }
        pages
    }

    /// Adds to `hasher` what `batch` contributes to the pixels of
    /// `source.region`: nothing when it cannot touch them.
    fn hash_backdrop_source(
        &self,
        hasher: &mut DefaultHasher,
        batch: &DrawBatch,
        source: &BackdropSource<'_>,
    ) {
        let region = source.region;
        let batch_header = |kind, clip| Header {
            kind,
            clip,
            soft_clips: source.soft_clips,
            written: false,
        };
        // A draw is confined to its clip's scissor.
        let visible = |clip: ClipState| {
            clip_device_region(clip, source.scale, source.width, source.height)
                .is_some_and(|scissor| pixel_rects_touch(scissor, region))
        };
        // Use the same device-space proof as draw reordering. A slot can
        // move after lowering; absent bounds and non-finite placements
        // must likewise remain in the signature.
        let path_touches = |key, instance: &GpuPathInstance| {
            instance.slot != 0
                || self.path_paint_bounds(key, instance).is_none_or(|bounds| {
                    !bounds.iter().all(|v| v.is_finite()) || bounds_touch(bounds, region)
                })
        };
        match batch {
            DrawBatch::Rectangles {
                clip, instances, ..
            } if visible(*clip) => {
                let mut header = batch_header(0, *clip);
                for instance in instances {
                    let rect = instance.rect;
                    let bounds = [
                        rect.origin.x * source.scale,
                        rect.origin.y * source.scale,
                        (rect.origin.x + rect.size.width) * source.scale,
                        (rect.origin.y + rect.size.height) * source.scale,
                    ];
                    if bounds_touch(bounds, region) {
                        header.write(hasher);
                        hasher.write(bytemuck::bytes_of(&logical_instance(
                            *instance,
                            source.width as f32,
                            source.height as f32,
                            source.scale,
                        )));
                    }
                }
            }
            DrawBatch::Glyphs {
                page,
                clip,
                clear,
                instances,
                ..
            } if visible(*clip) => {
                let mut header = batch_header(1, *clip);
                for instance in instances {
                    let bounds = quad_bounds(instance.rect, instance.affine, &instance.translation);
                    if instance.slot != 0 || bounds_touch(bounds, region) {
                        if header.write(hasher) {
                            page.hash(hasher);
                            clear.hash(hasher);
                            source.glyph_generations.get(page).hash(hasher);
                        }
                        hasher.write(bytemuck::bytes_of(instance));
                        if instance.slot != 0 {
                            self.slots.hash_placement(instance.slot, hasher);
                        }
                    }
                }
            }
            DrawBatch::Images {
                table,
                image,
                sampling,
                clip,
                instances,
                filter,
                ..
            } if visible(*clip) => {
                let mut header = batch_header(2, *clip);
                for instance in instances {
                    let bounds = quad_bounds(instance.rect, instance.affine, &instance.translation);
                    if instance.slot != 0 || bounds_touch(bounds, region) {
                        if header.write(hasher) {
                            image.hash(hasher);
                            table.hash(hasher);
                            sampling.hash(hasher);
                            filter.is_some().hash(hasher);
                            if let Some(filter) = filter {
                                hasher.write(bytemuck::bytes_of(&filter.params));
                            }
                        }
                        hasher.write(bytemuck::bytes_of(instance));
                        if instance.slot != 0 {
                            self.slots.hash_placement(instance.slot, hasher);
                        }
                    }
                }
            }
            DrawBatch::RoundedRects {
                clip,
                gradient,
                instances,
                ..
            } if visible(*clip) => {
                let mut header = batch_header(3, *clip);
                for instance in instances {
                    let bounds = quad_bounds(instance.rect, instance.affine, &instance.translation);
                    if instance.slot != 0 || bounds_touch(bounds, region) {
                        if header.write(hasher) {
                            gradient.hash(hasher);
                        }
                        hasher.write(bytemuck::bytes_of(instance));
                        if instance.slot != 0 {
                            self.slots.hash_placement(instance.slot, hasher);
                        }
                    }
                }
            }
            DrawBatch::Path {
                clip,
                key,
                gradient,
                instance,
                more,
                filter,
                ..
            } if visible(*clip) => {
                // A single instanced draw can span several glass panels.
                let mut header = batch_header(4, *clip);
                for item in std::iter::once(instance).chain(more) {
                    if filter.is_none() && !path_touches(*key, item) {
                        continue;
                    }
                    if header.write(hasher) {
                        key.hash(hasher);
                        gradient.hash(hasher);
                        filter.is_some().hash(hasher);
                        if let Some(filter) = filter {
                            filter.coverage_blend.hash(hasher);
                            filter.alpha_only.hash(hasher);
                            hasher.write(bytemuck::bytes_of(&filter.params));
                        }
                    }
                    hasher.write(bytemuck::bytes_of(item));
                    if item.slot != 0 {
                        self.slots.hash_placement(item.slot, hasher);
                    }
                }
            }
            DrawBatch::StencilRRect {
                clip,
                instance,
                increment,
            } if visible(*clip) => {
                let bounds = quad_bounds(instance.rect, instance.affine, &instance.translation);
                if instance.slot != 0
                    || !bounds.iter().all(|v| v.is_finite())
                    || bounds_touch(bounds, region)
                {
                    batch_header(5, *clip).write(hasher);
                    increment.hash(hasher);
                    hasher.write(bytemuck::bytes_of(instance));
                }
            }
            DrawBatch::StencilPath {
                clip,
                key,
                instance,
                more,
                increment,
            } if visible(*clip) => {
                let mut header = batch_header(6, *clip);
                for item in std::iter::once(instance).chain(more) {
                    if path_touches(*key, item) {
                        if header.write(hasher) {
                            increment.hash(hasher);
                            key.hash(hasher);
                        }
                        hasher.write(bytemuck::bytes_of(item));
                    }
                }
            }
            DrawBatch::Offscreen {
                clip,
                layer,
                instance,
            } if visible(*clip) && composite_touches(instance, source) => {
                batch_header(7, *clip).write(hasher);
                layer.hash(hasher);
                self.offscreen_cache
                    .get(layer)
                    .map(|entry| entry.revision)
                    .hash(hasher);
                hasher.write(bytemuck::bytes_of(instance));
            }
            DrawBatch::RetainedLayerImage {
                clip,
                key,
                instance,
            } if visible(*clip) && composite_touches(instance, source) => {
                batch_header(11, *clip).write(hasher);
                key.hash(hasher);
                self.retained_layer_images
                    .get(key)
                    .map(|entry| entry.revision)
                    .hash(hasher);
                hasher.write(bytemuck::bytes_of(instance));
            }
            DrawBatch::Filtered {
                clip,
                layer,
                instance,
            } if visible(*clip) && composite_touches(instance, source) => {
                batch_header(8, *clip).write(hasher);
                layer.hash(hasher);
                // A stage of this target shows what its signature names,
                // whether or not it runs this frame.
                if let Some(signature) = source.signatures.get(layer) {
                    (true, signature).hash(hasher);
                } else {
                    let revision = self.effect_cache.get(layer).map(|entry| entry.revision);
                    (false, revision).hash(hasher);
                }
                hasher.write(bytemuck::bytes_of(instance));
            }
            DrawBatch::Shadow {
                clip,
                layer,
                instance,
            } if visible(*clip) && composite_touches(instance, source) => {
                batch_header(9, *clip).write(hasher);
                layer.hash(hasher);
                self.effect_cache
                    .get(layer)
                    .map(|entry| entry.revision)
                    .or_else(|| self.offscreen_cache.get(layer).map(|entry| entry.revision))
                    .hash(hasher);
                hasher.write(bytemuck::bytes_of(instance));
            }
            DrawBatch::Blend {
                clip,
                layer,
                source: blend_source,
                mode,
                instance,
            } if visible(*clip) && composite_touches(instance, source) => {
                batch_header(10, *clip).write(hasher);
                layer.hash(hasher);
                mode.code().hash(hasher);
                match blend_source {
                    #[cfg(not(incular_d3d11))]
                    BlendSource::SolidRects(rects) => {
                        hasher.write(bytemuck::cast_slice(rects.as_ref()));
                        (3_u8, None)
                    }
                    BlendSource::Group => (
                        0_u8,
                        self.offscreen_cache.get(layer).map(|entry| entry.revision),
                    ),
                    BlendSource::Effect => match source.signatures.get(layer) {
                        Some(signature) => (2_u8, Some(*signature)),
                        None => (
                            1_u8,
                            self.effect_cache.get(layer).map(|entry| entry.revision),
                        ),
                    },
                }
                .hash(hasher);
                hasher.write(bytemuck::bytes_of(instance));
            }
            // Clipped away, outside the region, or a stage (which paints
            // through its `Filtered` composite).
            _ => {}
        }
    }
}

/// The pixels a stage reads and what identifies the textures drawn there.
struct BackdropSource<'a> {
    region: PixelRect,
    scale: f32,
    width: u32,
    height: u32,
    soft_clips: u64,
    signatures: &'a HashMap<incular_painting::LayerId, u64>,
    glyph_generations: &'a HashMap<u16, Option<u64>>,
}

/// A batch's kind and clip, written ahead of its first contributing draw so
/// a batch that contributes nothing leaves no trace.
struct Header {
    kind: u8,
    clip: ClipState,
    soft_clips: u64,
    written: bool,
}

impl Header {
    /// Writes the header once; true the time it is written.
    fn write(&mut self, hasher: &mut DefaultHasher) -> bool {
        if self.written {
            return false;
        }
        self.written = true;
        self.kind.hash(hasher);
        hash_clip(hasher, self.clip);
        let soft = self.clip.soft_index();
        soft.hash(hasher);
        if soft != 0 {
            self.soft_clips.hash(hasher);
        }
        true
    }
}

fn hash_clip(hasher: &mut DefaultHasher, clip: ClipState) {
    let rect_bits = |clip: ClipRect| {
        [
            clip.rect.origin.x,
            clip.rect.origin.y,
            clip.rect.size.width,
            clip.rect.size.height,
        ]
        .map(f32::to_bits)
    };
    match clip {
        ClipState::Unbounded => 0_u8.hash(hasher),
        ClipState::Rect(clip) => (1_u8, rect_bits(clip)).hash(hasher),
        ClipState::Stencil { rect, depth } => (2_u8, depth, rect.map(rect_bits)).hash(hasher),
        ClipState::Empty => 3_u8.hash(hasher),
    }
}

fn hash_pixel_rect(hasher: &mut DefaultHasher, rect: PixelRect) {
    (rect.x, rect.y, rect.width, rect.height).hash(hasher);
}

fn pixel_rects_touch(a: PixelRect, b: PixelRect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// Whether device bounds `[left, top, right, bottom]`, padded, reach into
/// `region`. Bounds that are not numbers count as reaching it.
pub(crate) fn bounds_touch(bounds: [f32; 4], region: PixelRect) -> bool {
    let [left, top, right, bottom] = bounds;
    !(right + BOUNDS_PAD < region.x as f32
        || left - BOUNDS_PAD > region.right() as f32
        || bottom + BOUNDS_PAD < region.y as f32
        || top - BOUNDS_PAD > region.bottom() as f32)
}

/// Whether a composite's quad, placed in clip space, reaches the region.
fn composite_touches(instance: &GpuCompositeInstance, source: &BackdropSource<'_>) -> bool {
    let device_x = |ndc: f32| (ndc + 1.) * 0.5 * source.width as f32;
    let device_y = |ndc: f32| (1. - ndc) * 0.5 * source.height as f32;
    if instance.options[0] < 0. {
        let [ux, uy, uw, _] = instance.rect;
        let [_, vx, vy, vw] = instance.alpha;
        let [x, y, w, _] = instance.color;
        let corners = [
            [x, y, w],
            [x + ux, y + uy, w + uw],
            [x + vx, y + vy, w + vw],
            [x + ux + vx, y + uy + vy, w + uw + vw],
        ];
        let mut bounds = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for [x, y, w] in corners {
            if w <= 0. {
                // A shape spanning the horizon cannot be bounded by the
                // four divided points. Include it conservatively.
                return true;
            }
            let (x, y) = (device_x(x / w), device_y(y / w));
            if !(x.is_finite() && y.is_finite()) {
                return true;
            }
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x);
            bounds[3] = bounds[3].max(y);
        }
        return bounds_touch(bounds, source.region);
    }
    let [x, y, width, height] = instance.rect;
    let (x0, x1) = (device_x(x), device_x(x + width));
    let (y0, y1) = (device_y(y), device_y(y + height));
    if x0.is_nan() || x1.is_nan() || y0.is_nan() || y1.is_nan() {
        return true;
    }
    bounds_touch(
        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)],
        source.region,
    )
}
