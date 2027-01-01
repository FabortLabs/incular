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
use incular_core::fast_hash::FastHashMap;
use std::hash::{Hash, Hasher};

use super::*;
use crate::render_passes::EffectFootprint;
use incular_core::fast_hash::{FastHashSet, FastHasher};

mod index;
use index::{Contributor, SourceIndex};

/// Device pixels added around a draw's computed bounds: the analytic edge
/// ramp of a rounded rectangle and float rounding both stay inside it.
const BOUNDS_PAD: f32 = 3.;
const _: () = assert!(BOUNDS_PAD >= PATH_FRINGE);

/// What the destination path does at one `Backdrop` batch.
#[derive(Clone, Debug)]
pub(super) struct BackdropPlan {
    /// Identity of everything the stage's result depends on.
    pub(super) signature: u64,
    pub(super) footprint: Option<EffectFootprint>,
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
    pub(super) const fn is_idle(&self) -> bool {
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
        #[cfg(test)]
        let allow_index = !FORCE_LINEAR.with(|flag| flag.get());
        #[cfg(not(test))]
        let allow_index = true;
        self.plan_backdrops_inner(batches, scale, width, height, clear, allow_index)
    }

    fn plan_backdrops_inner(
        &self,
        batches: &[DrawBatch],
        scale: f32,
        width: u32,
        height: u32,
        clear: wgpu::Color,
        allow_index: bool,
    ) -> Vec<BackdropPlan> {
        let mut readers = 0;
        let mut last_reader = 0;
        for (i, b) in batches.iter().enumerate() {
            if matches!(b, DrawBatch::Backdrop { .. }) {
                readers += 1;
                last_reader = i;
            }
        }
        if readers == 0 {
            return Vec::new();
        }
        let source_index = allow_index
            .then(|| SourceIndex::build(&batches[..last_reader], scale, width, height, readers))
            .flatten();
        let mut candidates = Vec::new();
        // Isolated groups are few: retain their original prefix ordinals
        // once instead of re-scanning every source batch for every reader.
        let source_groups: Vec<_> = batches[..last_reader]
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b {
                DrawBatch::Backdrop {
                    group: Some(group), ..
                } => Some((i, &group.bounds)),
                _ => None,
            })
            .collect();
        let glyph_generations = self.glyph_page_generations(batches);
        // Soft clip indices are local to this lowering. Include the table
        // once by digest for draws using it: identical scissors can hide
        // different clip curves, parents, or analytic scan data.
        #[cfg(not(incular_d3d11))]
        let soft_clips = {
            let mut hash = FastHasher::default();
            hash.write(bytemuck::cast_slice(&self.soft_clips));
            hash.finish()
        };
        #[cfg(incular_d3d11)]
        let soft_clips = 0;
        // Signatures of the stages planned so far: a later stage reading
        // an earlier one's composite depends on what that stage shows.
        let mut signatures = FastHashMap::default();
        let mut captures = FastHashMap::default();
        let mut plans = Vec::new();
        // One buffer for every stage: most stages keep their result and need
        // no footprint of their own.
        let mut draws = Vec::new();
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
            let mut hasher = FastHasher::default();
            (width, height, scale.to_bits(), self.device_generation).hash(&mut hasher);
            [clear.r, clear.g, clear.b, clear.a]
                .map(f64::to_bits)
                .hash(&mut hasher);
            // The filter's parameters are small plain values; their debug
            // form distinguishes every one of them.
            format!("{op:?}").hash(&mut hasher);
            hash_pixel_rect(&mut hasher, region.input);
            hash_pixel_rect(&mut hasher, region.output);
            // A reader sharing a capture samples in the producer's coordinate
            // system. A changed union can move its edges and thus its tile seam.
            let producer = match sample {
                incular_painting::BackdropSample::Capture => layer,
                incular_painting::BackdropSample::Shared(first) => first,
            };
            producer.hash(&mut hasher);
            hash_pixel_rect(
                &mut hasher,
                self.backdrop_capture_regions
                    .get(producer)
                    .copied()
                    .unwrap_or(region.input),
            );
            let source = BackdropSource {
                region: region.input,
                scale,
                width,
                height,
                soft_clips,
                signatures: &signatures,
                glyph_generations: &glyph_generations,
            };
            let selected = source_index
                .as_ref()
                .is_some_and(|index| index.candidates(region.input, end, &mut candidates))
                .then_some(candidates.as_slice());
            let space =
                self.collect_footprint(&mut hasher, &batches[..end], &source, &mut draws, selected);
            let signature = hasher.finish();
            // Isolated backdrop groups repaint their texture during execution.
            // A later reader must not reuse a signature computed from its
            // previous-frame texture revision.
            let reads_source_group =
                source_groups
                    .iter()
                    .take_while(|(i, _)| *i < end)
                    .any(|(_, bounds)| {
                        #[cfg(test)]
                        GROUP_INSPECTIONS.with(|count| count.set(count.get() + 1));
                        bounds.touches(region.input)
                    });
            let reuse = !reads_source_group
                && self.effect_cache.get(layer).is_some_and(|entry| {
                    entry.backdrop_signature == Some(signature)
                        && entry.device_generation == self.device_generation
                });
            signatures.insert(*layer, signature);
            plans.push(BackdropPlan {
                signature,
                // Only a stage that renders hands its footprint on.
                footprint: space
                    .filter(|_| !reuse && !reads_source_group)
                    .map(|space| EffectFootprint::new(space, &draws)),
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
    fn glyph_page_generations(&self, batches: &[DrawBatch]) -> FastHashMap<u16, Option<u64>> {
        let mut pages: FastHashMap<u16, Option<u64>> = batches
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

    pub(super) fn effect_footprint(
        &self,
        batches: &[DrawBatch],
        scale: f32,
        width: u32,
        height: u32,
        translation: Offset,
    ) -> Option<EffectFootprint> {
        // Nested captures write their backing texture during execution.
        if batches
            .iter()
            .any(|b| matches!(b, DrawBatch::Backdrop { .. }))
        {
            return None;
        }
        let mut hash = FastHasher::default();
        (
            width,
            height,
            scale.to_bits(),
            self.device_generation,
            translation.x.to_bits(),
            translation.y.to_bits(),
        )
            .hash(&mut hash);
        let source = BackdropSource {
            region: PixelRect::full(width, height),
            scale,
            width,
            height,
            #[cfg(not(incular_d3d11))]
            soft_clips: {
                let mut h = FastHasher::default();
                h.write(bytemuck::cast_slice(&self.soft_clips));
                h.finish()
            },
            #[cfg(incular_d3d11)]
            soft_clips: 0,
            signatures: &FastHashMap::default(),
            glyph_generations: &self.glyph_page_generations(batches),
        };
        let mut draws = Vec::new();
        self.collect_footprint(&mut hash, batches, &source, &mut draws, None)
            .map(|space| EffectFootprint::new(space, &draws))
    }

    /// Hashes every draw `source` reads into `hash` and leaves their stamps
    /// in `draws`. Returns the space they lie in, or `None` for a picture
    /// with too many draws to keep apart.
    fn collect_footprint(
        &self,
        hash: &mut FastHasher,
        batches: &[DrawBatch],
        source: &BackdropSource<'_>,
        draws: &mut Vec<(u64, PixelRect)>,
        selected: Option<&[Contributor]>,
    ) -> Option<u64> {
        let space = hash.finish();
        draws.clear();
        let mut fits = true;
        let mut record = |signature: u64, bounds| {
            #[cfg(test)]
            ACCEPTED_STAMPS.with(|count| count.set(count.get() + 1));
            signature.hash(hash);
            // Stop retaining individual stamps for very large pictures.
            // Their complete signature still drives whole-panel reuse.
            fits &= draws.len() < 4096;
            if fits {
                draws.push((signature, bounds));
            }
        };
        if let Some(mut selected) = selected {
            while let Some(first) = selected.first().copied() {
                let n = selected.partition_point(|c| c.batch == first.batch);
                let (group, rest) = selected.split_at(n);
                self.hash_backdrop_source(
                    &batches[first.batch as usize],
                    source,
                    (!first.whole()).then_some(group),
                    &mut record,
                );
                selected = rest;
            }
        } else {
            for batch in batches {
                self.hash_backdrop_source(batch, source, None, &mut record);
            }
        }
        fits.then_some(space)
    }

    fn hash_backdrop_source(
        &self,
        batch: &DrawBatch,
        source: &BackdropSource<'_>,
        rects: Option<&[Contributor]>,
        mut record: impl FnMut(u64, PixelRect),
    ) {
        #[cfg(test)]
        SOURCE_INSPECTIONS.with(|count| count.set(count.get() + 1));
        let hasher = &mut FastHasher::default();
        let mut emit = |hash: &FastHasher, clip, bounds: Option<[f32; 4]>| {
            let scissor = clip_device_region(clip, source.scale, source.width, source.height)
                .unwrap_or(source.region);
            let mut rect = intersect(scissor, source.region).unwrap_or(source.region);
            if let Some([left, top, right, bottom]) =
                bounds.filter(|b| b.iter().all(|x| x.is_finite()))
            {
                // Casting rounds down here: it truncates, and clamps
                // negative edges to the target's.
                let x = (left - BOUNDS_PAD) as u32;
                let y = (top - BOUNDS_PAD) as u32;
                let width = ((right + BOUNDS_PAD).ceil() as u32).saturating_sub(x);
                let height = ((bottom + BOUNDS_PAD).ceil() as u32).saturating_sub(y);
                rect = intersect(
                    rect,
                    PixelRect {
                        x,
                        y,
                        width,
                        height,
                    },
                )
                .unwrap_or(rect);
            }
            record(hash.finish(), rect);
        };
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
        let composite = |hasher: &mut FastHasher, instance: &GpuCompositeInstance| {
            hasher.write(bytemuck::bytes_of(instance));
            if instance.slot != 0 {
                self.slots.hash_placement(instance.slot, hasher);
            }
        };
        match batch {
            DrawBatch::Rectangles {
                clip, instances, ..
            } if visible(*clip) => {
                let mut header = batch_header(0, *clip);
                // Keep the old streaming iterator for dense/small fallback:
                // no selection branch or bounds-check index per rectangle.
                macro_rules! hash_rectangle {
                    ($instance:expr) => {{
                        let instance = $instance;
                        #[cfg(test)]
                        RECT_INSPECTIONS.with(|count| count.set(count.get() + 1));
                        let rect = instance.rect;
                        let bounds = [
                            rect.origin.x * source.scale,
                            rect.origin.y * source.scale,
                            (rect.origin.x + rect.size.width) * source.scale,
                            (rect.origin.y + rect.size.height) * source.scale,
                        ];
                        if bounds_touch(bounds, region) {
                            header.write(hasher);
                            let mut draw = hasher.clone();
                            draw.write(bytemuck::bytes_of(&logical_instance(
                                *instance,
                                source.width as f32,
                                source.height as f32,
                                source.scale,
                            )));
                            emit(&draw, *clip, Some(bounds));
                        }
                    }};
                }
                if let Some(rects) = rects {
                    for key in rects {
                        hash_rectangle!(&instances[key.instance()]);
                    }
                } else {
                    for instance in instances {
                        hash_rectangle!(instance);
                    }
                }
            }
            DrawBatch::Glyphs {
                page,
                snapped,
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
                            snapped.hash(hasher);
                            clear.hash(hasher);
                            source.glyph_generations.get(page).hash(hasher);
                        }
                        let mut draw = hasher.clone();
                        draw.write(bytemuck::bytes_of(instance));
                        if instance.slot != 0 {
                            self.slots
                                .hash_placement(u32::from(instance.slot), &mut draw);
                        }
                        emit(&draw, *clip, (instance.slot == 0).then_some(bounds));
                    }
                }
            }
            DrawBatch::Images {
                table,
                image,
                sampling,
                clip,
                instances,
                binding,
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
                            let filter = binding.filter();
                            filter.is_some().hash(hasher);
                            if let Some(params) = filter {
                                hasher.write(bytemuck::bytes_of(params));
                            }
                        }
                        let mut draw = hasher.clone();
                        draw.write(bytemuck::bytes_of(instance));
                        if instance.slot != 0 {
                            self.slots
                                .hash_placement(u32::from(instance.slot), &mut draw);
                        }
                        emit(&draw, *clip, (instance.slot == 0).then_some(bounds));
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
                        let mut draw = hasher.clone();
                        draw.write(bytemuck::bytes_of(instance));
                        if instance.slot != 0 {
                            self.slots
                                .hash_placement(u32::from(instance.slot), &mut draw);
                        }
                        emit(&draw, *clip, (instance.slot == 0).then_some(bounds));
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
                    let mut draw = hasher.clone();
                    draw.write(bytemuck::bytes_of(item));
                    if item.slot != 0 {
                        self.slots.hash_placement(item.slot, &mut draw);
                    }
                    let bounds = if item.slot == 0 && filter.is_none() {
                        self.path_paint_bounds(*key, item)
                    } else {
                        None
                    };
                    emit(&draw, *clip, bounds);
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
                    if instance.slot != 0 {
                        self.slots.hash_placement(u32::from(instance.slot), hasher);
                    }
                    emit(hasher, *clip, None);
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
                        let mut draw = hasher.clone();
                        draw.write(bytemuck::bytes_of(item));
                        if item.slot != 0 {
                            self.slots.hash_placement(item.slot, &mut draw);
                        }
                        emit(&draw, *clip, None);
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
                composite(hasher, instance);
                emit(hasher, *clip, None);
            }
            DrawBatch::RetainedLayerImage {
                clip,
                key,
                instance,
            } if visible(*clip) && composite_touches(instance, source) => {
                batch_header(11, *clip).write(hasher);
                // Revisions are globally unique for both raster sources.
                match key {
                    RasterKey::Layer(id) => {
                        id.hash(hasher);
                        self.retained_layer_images
                            .get(id)
                            .map(|entry| entry.revision)
                            .hash(hasher);
                    }
                    #[cfg(not(incular_d3d11))]
                    RasterKey::Tile(mask) => {
                        // No scene pointer; zero cannot name a live layer.
                        0usize.hash(hasher);
                        Some(mask.revision).hash(hasher);
                    }
                }
                composite(hasher, instance);
                emit(hasher, *clip, None);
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
                composite(hasher, instance);
                emit(hasher, *clip, None);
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
                composite(hasher, instance);
                emit(hasher, *clip, None);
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
                composite(hasher, instance);
                emit(hasher, *clip, None);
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
    signatures: &'a FastHashMap<incular_painting::LayerId, u64>,
    glyph_generations: &'a FastHashMap<u16, Option<u64>>,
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
    fn write(&mut self, hasher: &mut FastHasher) -> bool {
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

fn hash_clip(hasher: &mut FastHasher, clip: ClipState) {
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

fn hash_pixel_rect(hasher: &mut FastHasher, rect: PixelRect) {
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
    if instance.slot != 0 {
        return true;
    }
    let device_x = |ndc: f32| (ndc + 1.) * 0.5 * source.width as f32;
    let device_y = |ndc: f32| (1. - ndc) * 0.5 * source.height as f32;
    if instance.options[0] < 0. {
        let [ux, uy, uw, _] = instance.rect;
        let [vx, vy, vw, _] = instance.clip_radii;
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

pub(super) fn intersect(a: PixelRect, b: PixelRect) -> Option<PixelRect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    a.touches(b).then(|| PixelRect {
        x,
        y,
        width: a.right().min(b.right()) - x,
        height: a.bottom().min(b.bottom()) - y,
    })
}

impl EffectFootprint {
    fn new(space: u64, draws: &[(u64, PixelRect)]) -> Self {
        Self {
            space,
            draws: draws.into(),
        }
    }

    /// Compare the last successfully filtered input, not the last scene
    /// submitted by the UI. Include old pixels for moves and removals.
    pub(super) fn damage(&self, previous: &Self) -> Option<super::effect_damage::DamageRegions> {
        if self.space != previous.space {
            return None;
        }
        let (a, b) = (&self.draws[..], &previous.draws[..]);
        if a.len() == b.len() {
            // A permutation of old paints may change which layer wins.
            // Avoid treating a reordered run as independent replacements.
            let mut changed = a.iter().zip(b).filter(|(a, b)| a != b);
            if changed.nth(1).is_some() {
                let old: FastHashSet<_> = a
                    .iter()
                    .zip(b)
                    .filter(|(a, b)| a != b)
                    .map(|(_, b)| b.0)
                    .collect();
                if a.iter().zip(b).any(|(a, b)| a != b && old.contains(&a.0)) {
                    return None;
                }
            }
            return super::effect_damage::DamageRegions::collect(
                a.iter()
                    .zip(b)
                    .filter(|(a, b)| a != b)
                    .flat_map(|(a, b)| [a.1, b.1]),
            );
        }
        let prefix = a.iter().zip(b).take_while(|(a, b)| a == b).count();
        let (a, b) = (&a[prefix..], &b[prefix..]);
        let suffix = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        super::effect_damage::DamageRegions::collect(
            a[..a.len() - suffix]
                .iter()
                .chain(&b[..b.len() - suffix])
                .map(|item| item.1),
        )
    }
}

#[cfg(test)]
thread_local! {
    static SOURCE_INSPECTIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static RECT_INSPECTIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static GROUP_INSPECTIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static ACCEPTED_STAMPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static INDEX_SCRATCH_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FORCE_LINEAR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(all(test, not(target_arch = "wasm32"), not(incular_d3d11)))]
#[path = "../../tests/unit/backdrop_index_cost.rs"]
mod index_cost_tests;
