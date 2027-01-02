//! Lowered batches of retained pictures, kept across frames.
//!
//! A scene that changed anywhere is lowered again, but most of its
//! pictures ([`PaintCommand::Picture`]) are the same recordings drawn
//! under the same transform and clip as last frame. Their draws are kept
//! here and appended again, so an unchanged picture skips glyph
//! resolution and instance building.
//!
//! Only pictures of plain draws are kept: rectangles, solid rounded
//! rectangles, borders, text and unfiltered images, under transforms and
//! rectangular clips. Their batches depend on nothing but the key and the
//! atlas pages and images they draw from. A picture is lowered on its own,
//! and both that lowering and every reuse append its draws to the frame
//! through the same `append_*` rules, so it batches with its neighbours
//! the same way whether it was kept or not.
//!
//! The target's size and the enclosing clip change on every frame of a
//! window resize while most pictures stay where they are. Unless its
//! lowering dropped text outside them or it clips itself, a picture is
//! *loose*: it is kept once for all sizes and clips, and its draws take the
//! current ones when it is reused.

use super::*;
use incular_painting::PictureRef;

/// Lowered frames a kept picture survives without being drawn.
const UNUSED_FRAMES: u64 = 64;
/// The same while pictures miss faster than they age: a picture that moves, or
/// one cut off by a window being resized, makes a new key every frame that is
/// never drawn again.
const CROWDED_UNUSED_FRAMES: u64 = 4;
/// Pictures kept beyond twice the last sweep's survivors before the cache
/// counts as crowded.
const CROWD_SLACK: usize = 16;
/// Kept pictures beyond which the cache starts over.
const MAX_PICTURES: usize = 4096;

/// What a picture's batches were lowered under: the same recording under
/// the same key lowers to the same batches.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct PictureKey {
    picture: usize,
    transform: [u64; 6],
    clip: [u32; 5],
    scale: u32,
    target: [u32; 2],
    slot: u32,
    opacity: [u32; 2],
}

impl PictureKey {
    /// The key a loose picture is kept under, whatever the target and clip.
    fn loose(self) -> Self {
        Self {
            clip: [LOOSE_CLIP, 0, 0, 0, 0],
            target: [0; 2],
            ..self
        }
    }
}

/// The target and clip a loose picture's draws hold now.
#[derive(Clone, Copy, PartialEq)]
struct Placement {
    target: [u32; 2],
    clip: ClipState,
}

struct KeptPicture {
    /// Holds the recording, so its address names nothing else while kept.
    _picture: PictureRef,
    batches: Vec<DrawBatch>,
    /// Atlas pages the text draws from, with the generation they held.
    pages: Vec<(u16, u64)>,
    images: Vec<ImageHandle>,
    /// What the draws allow the enclosing slot, if any drew.
    reach: Option<SlotReach>,
    placement: Placement,
    used: u64,
}

/// Draws one lowering of a picture produced besides its batches.
#[derive(Default)]
pub(super) struct PictureCapture {
    images: Vec<ImageHandle>,
    pub(super) reach: Option<SlotReach>,
    /// Text outside the target or the clip was left out.
    pub(super) culled: bool,
}

#[derive(Default)]
pub(super) struct PictureBatches {
    kept: incular_core::fast_hash::FastHashMap<PictureKey, KeptPicture>,
    pub(super) capture: Option<PictureCapture>,
    swept: u64,
    /// Pictures the last sweep left.
    survivors: usize,
    bytes: u64,
}

impl KeptPicture {
    fn bytes(&self) -> u64 {
        fn storage<T>(v: &Vec<T>) -> usize {
            v.capacity() * size_of::<T>()
        }
        (storage(&self.images)
            + storage(&self.pages)
            + storage(&self.batches)
            + self
                .batches
                .iter()
                .map(|b| match b {
                    DrawBatch::Rectangles { instances, .. } => storage(instances),
                    DrawBatch::RoundedRects { instances, .. } => storage(instances),
                    DrawBatch::Images { instances, .. } => storage(instances),
                    DrawBatch::Glyphs { instances, .. } => storage(instances),
                    _ => 0,
                })
                .sum::<usize>()) as u64
    }

    /// Whether lowering this loose picture in `to` gives the draws it holds:
    /// none of its text would be left out there.
    fn fits(&self, to: Placement, slot: u32, scale: f32) -> bool {
        let [width, height] = to.target;
        if to.clip == ClipState::Empty || scissor_rect(to.clip, width, height, scale).is_none() {
            return false;
        }
        // Text in a slot may move into view, so lowering never leaves it out.
        if slot != 0 {
            return true;
        }
        let mut visible = [0., 0., width as f32, height as f32];
        if let ClipState::Rect(ClipRect { rect, .. }) = to.clip {
            let (x, y) = (rect.origin.x, rect.origin.y);
            visible = [
                visible[0].max(x * scale),
                visible[1].max(y * scale),
                visible[2].min((x + rect.size.width) * scale),
                visible[3].min((y + rect.size.height) * scale),
            ];
        }
        self.batches.iter().all(|batch| match batch {
            DrawBatch::Glyphs { bounds, .. } => bounds.within(visible),
            _ => true,
        })
    }

    /// Gives the draws of a loose picture the target and clip of `to`.
    fn place(&mut self, to: Placement) {
        let extent = target_extent(to.target[0] as f32, to.target[1] as f32);
        for batch in &mut self.batches {
            match batch {
                DrawBatch::Rectangles { clip, .. } => *clip = to.clip,
                DrawBatch::Glyphs {
                    clip, instances, ..
                } => {
                    *clip = to.clip;
                    instances.iter_mut().for_each(|draw| draw.extent = extent);
                }
                DrawBatch::Images {
                    clip, instances, ..
                } => {
                    *clip = to.clip;
                    instances.iter_mut().for_each(|draw| draw.extent = extent);
                }
                DrawBatch::RoundedRects {
                    clip, instances, ..
                } => {
                    *clip = to.clip;
                    instances.iter_mut().for_each(|draw| draw.extent = extent);
                }
                _ => unreachable!("only replayable batches are kept"),
            }
        }
        self.placement = to;
    }
}

impl PictureBatches {
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(super) fn count(&self) -> usize {
        self.kept.len()
    }

    /// Drops pictures no recent frame drew. `frame` counts lowered frames.
    pub(super) fn end_frame(&mut self, frame: u64) {
        // Doubling before each early sweep keeps its cost per insert constant.
        let unused = if self.kept.len() > 2 * self.survivors + CROWD_SLACK {
            CROWDED_UNUSED_FRAMES
        } else if frame.saturating_sub(self.swept) >= UNUSED_FRAMES {
            UNUSED_FRAMES
        } else {
            return;
        };
        self.swept = frame;
        self.kept
            .retain(|_, kept| frame.saturating_sub(kept.used) < unused);
        self.survivors = self.kept.len();
        self.bytes = self.kept.values().map(KeptPicture::bytes).sum();
    }

    /// Keeps only pictures the frame `last` drew, for a window that has
    /// stopped rendering.
    pub(super) fn trim(&mut self, last: u64) {
        self.kept.retain(|_, kept| kept.used >= last);
        self.survivors = self.kept.len();
        self.bytes = self.kept.values().map(KeptPicture::bytes).sum();
    }
}

impl PictureCapture {
    pub(super) fn note_image(&mut self, image: &ImageHandle) {
        if !self.images.iter().any(|kept| kept.id() == image.id()) {
            self.images.push(image.clone());
        }
    }
}

/// Whether lowering `commands` touches nothing but the batches it appends
/// and resources a reuse can mark again. Text is what makes keeping a
/// picture pay: its glyphs are resolved one by one.
fn worth_keeping(commands: &[PaintCommand]) -> bool {
    let mut text = false;
    for command in commands {
        match command {
            PaintCommand::GlyphRun { .. } | PaintCommand::ClearGlyphRun { .. } => text = true,
            PaintCommand::RRect {
                brush: Brush::Solid(_),
                ..
            }
            | PaintCommand::Rect { .. }
            | PaintCommand::HardEdgeRect { .. }
            | PaintCommand::Border { .. }
            | PaintCommand::PushTransform { .. }
            | PaintCommand::PopTransform
            | PaintCommand::PushClip { .. }
            | PaintCommand::PopClip => {}
            PaintCommand::Image { sampling, .. } if *sampling != ImageSampling::LinearMipmap => {}
            _ => return false,
        }
    }
    text
}

/// Whether every draw of `commands` keeps the clip around the picture.
fn keeps_clip(commands: &[PaintCommand]) -> bool {
    !commands
        .iter()
        .any(|command| matches!(command, PaintCommand::PushClip { .. }))
}

/// Whether `batches` hold only draws that [`replay`] appends again.
fn replayable(batches: &[DrawBatch]) -> bool {
    batches.iter().all(|batch| match batch {
        DrawBatch::Rectangles { clip, .. } | DrawBatch::Glyphs { clip, .. } => plain_clip(*clip),
        DrawBatch::Images { clip, binding, .. } => {
            matches!(binding, ImageBinding::Cached) && plain_clip(*clip)
        }
        DrawBatch::RoundedRects { clip, gradient, .. } => gradient.is_none() && plain_clip(*clip),
        _ => false,
    })
}

/// A clip that names no per-frame resource: no soft clip and no stencil.
fn plain_clip(clip: ClipState) -> bool {
    match clip {
        ClipState::Unbounded | ClipState::Empty => true,
        ClipState::Rect(rect) => rect.soft == 0,
        ClipState::Stencil { .. } => false,
    }
}

/// The kind [`clip_key`] gives no clip: any, for a loose picture.
const LOOSE_CLIP: u32 = 3;

fn clip_key(clip: ClipState) -> [u32; 5] {
    let rect = |kind: u32, rect: Rect| {
        [
            kind,
            rect.origin.x.to_bits(),
            rect.origin.y.to_bits(),
            rect.size.width.to_bits(),
            rect.size.height.to_bits(),
        ]
    };
    match clip {
        ClipState::Unbounded => [0; 5],
        ClipState::Empty => [1, 0, 0, 0, 0],
        ClipState::Rect(clip) => rect(2, clip.rect),
        ClipState::Stencil { .. } => unreachable!("stenciled pictures are not kept"),
    }
}

/// Appends `cached` to `batches` as lowering appended its draws.
fn replay(batches: &mut Vec<DrawBatch>, cached: &[DrawBatch], scale: f32, tables: bool) {
    for batch in cached {
        match batch {
            DrawBatch::Rectangles {
                clip,
                instances,
                bounds: cached,
            } => append_all(
                batches,
                instances,
                |batches, instance| append_rectangle(batches, *clip, instance, scale),
                |last, rest| match last {
                    DrawBatch::Rectangles {
                        clip: old,
                        instances,
                        bounds,
                    } if old == clip => {
                        bounds.extend(cached);
                        instances.extend_from_slice(rest);
                        true
                    }
                    _ => false,
                },
            ),
            DrawBatch::Glyphs {
                snapped,
                clear,
                page,
                clip,
                instances,
                bounds: coverage,
            } => append_all(
                batches,
                instances,
                |batches, instance| append_glyph(batches, *clip, *clear, *page, instance),
                |last, rest| match last {
                    DrawBatch::Glyphs {
                        snapped: all_snapped,
                        clear: old_clear,
                        page: old_page,
                        clip: old_clip,
                        instances,
                        bounds,
                    } if old_clear == clear
                        && old_page == page
                        && old_clip == clip
                        && rest
                            .first()
                            .is_none_or(|glyph| same_slot(instances, glyph.draw_slot())) =>
                    {
                        *all_snapped &= *snapped;
                        bounds.extend(coverage);
                        instances.extend_from_slice(rest);
                        true
                    }
                    _ => false,
                },
            ),
            DrawBatch::Images {
                table: None,
                image,
                sampling,
                clip,
                instances,
                binding: ImageBinding::Cached,
                bounds: cached,
            } => append_all(
                batches,
                instances,
                |batches, instance| {
                    if !tables || !crate::image_tables::extend(batches, *clip, *image, instance) {
                        append_image(batches, *clip, *image, *sampling, instance, None, || {
                            Some(ImageBinding::Cached)
                        });
                    }
                },
                |last, rest| match last {
                    DrawBatch::Images {
                        table: None,
                        image: old_image,
                        sampling: old_sampling,
                        clip: old_clip,
                        instances,
                        binding: ImageBinding::Cached,
                        bounds,
                    } if old_image == image && old_sampling == sampling && old_clip == clip => {
                        bounds.extend(cached);
                        instances.extend_from_slice(rest);
                        true
                    }
                    _ => false,
                },
            ),
            DrawBatch::RoundedRects {
                clip,
                gradient,
                instances,
                bounds: cached,
            } => append_all(
                batches,
                instances,
                |batches, instance| append_rrect(batches, *clip, *gradient, instance),
                |last, rest| match last {
                    DrawBatch::RoundedRects {
                        clip: old_clip,
                        gradient: old_gradient,
                        instances,
                        bounds,
                    } if old_clip == clip && old_gradient == gradient => {
                        bounds.extend(cached);
                        instances.extend_from_slice(rest);
                        true
                    }
                    _ => false,
                },
            ),
            // Draws that only `replayable` batches leave out: appended
            // whole, in order.
            other => batches.push(other.clone()),
        }
    }
}

/// Appends `instances` one by one through `append` until one of them
/// lands in the last batch; `join` then appends the rest to that batch
/// at once, which is where `append` would have put each of them. It
/// returns false when the last batch is not one they would join.
fn append_all<T: Copy>(
    batches: &mut Vec<DrawBatch>,
    instances: &[T],
    mut append: impl FnMut(&mut Vec<DrawBatch>, T),
    mut join: impl FnMut(&mut DrawBatch, &[T]) -> bool,
) {
    let mut rest = instances;
    while let Some((&instance, tail)) = rest.split_first() {
        append(batches, instance);
        rest = tail;
        if rest.is_empty() || batches.last_mut().is_some_and(|last| join(last, rest)) {
            return;
        }
    }
}

impl WgpuRenderer {
    /// The key `picture` lowers under here, or `None` when the state
    /// around it is not one a kept picture can be drawn in.
    fn picture_key(
        &self,
        picture: &PictureRef,
        transform: Transform,
        clip: ClipState,
        scale: f32,
    ) -> Option<PictureKey> {
        if self.slots.affine(self.lowering_slot)
            || !plain_clip(clip)
            || self.image_paint_filter.is_some()
            || self.slot_opacity.is_some()
            || self.picture_batches.capture.is_some()
        {
            return None;
        }
        Some(PictureKey {
            picture: std::ptr::from_ref(picture.display_list()) as usize,
            transform: transform.to_kurbo().as_coeffs().map(f64::to_bits),
            clip: clip_key(clip),
            scale: scale.to_bits(),
            target: [self.target_width, self.target_height],
            slot: self.lowering_slot,
            opacity: [
                self.content_opacity.to_bits(),
                self.image_paint_opacity.to_bits(),
            ],
        })
    }

    /// Appends the batches of `picture`, drawn under `transform` and
    /// `clip`, from an earlier lowering when one is kept. Returns false,
    /// appending nothing, when the picture must be lowered in place.
    pub(super) fn lower_kept_picture(
        &mut self,
        picture: &PictureRef,
        transform: Transform,
        clip: ClipState,
        scale: f32,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<bool, RendererError> {
        let Some(key) = self.picture_key(picture, transform, clip, scale) else {
            return Ok(false);
        };
        let placement = Placement {
            target: key.target,
            clip,
        };
        if self.reuse_picture(&key.loose(), placement, scale, batches)?
            || self.reuse_picture(&key, placement, scale, batches)?
        {
            return Ok(true);
        }
        if !worth_keeping(picture.commands()) {
            return Ok(false);
        }
        let mut lowered_batches = crate::batch_vecs::batch_list();
        let skipped = self.counters.glyphs_skipped;
        self.picture_batches.capture = Some(PictureCapture::default());
        let lowered = self.lower_commands_into(
            picture.commands(),
            scale,
            transform,
            clip,
            &mut lowered_batches,
        );
        let capture = self
            .picture_batches
            .capture
            .take()
            .expect("picture capture");
        if let Err(error) = lowered {
            crate::batch_vecs::recycle(lowered_batches);
            return Err(error);
        }
        replay(
            batches,
            &lowered_batches,
            scale,
            self.table_pipeline.is_some(),
        );
        // A glyph the full atlas could not place is missing from these
        // batches; lowering again next frame may place it.
        let pages = (replayable(&lowered_batches) && self.counters.glyphs_skipped == skipped)
            .then(|| self.glyph_pages(&lowered_batches))
            .flatten();
        if let Some(pages) = pages
            && self.picture_batches.kept.len() < MAX_PICTURES
        {
            let loose =
                !capture.culled && clip != ClipState::Empty && keeps_clip(picture.commands());
            let key = if loose { key.loose() } else { key };
            let kept = KeptPicture {
                _picture: picture.clone(),
                batches: lowered_batches.clone(),
                pages,
                images: capture.images,
                reach: capture.reach,
                placement,
                used: self.counters.frames,
            };
            self.picture_batches.bytes += kept.bytes();
            if let Some(old) = self.picture_batches.kept.insert(key, kept) {
                self.picture_batches.bytes -= old.bytes();
            }
        } else if self.picture_batches.kept.len() >= MAX_PICTURES {
            self.picture_batches.kept.clear();
            self.picture_batches.bytes = 0;
        }
        // The kept copy owns exact-size vectors; the frame's next batches
        // take these back instead of allocating their own.
        crate::batch_vecs::recycle(lowered_batches);
        Ok(true)
    }

    /// The atlas pages the text of `batches` draws from, with the
    /// generation this window binds; `None` if one is not bound.
    fn glyph_pages(&self, batches: &[DrawBatch]) -> Option<Vec<(u16, u64)>> {
        let mut pages: Vec<(u16, u64)> = Vec::new();
        for batch in batches {
            if let DrawBatch::Glyphs { page, .. } = batch
                && !pages.iter().any(|(kept, _)| kept == page)
            {
                pages.push((*page, self.atlas_pages.generation(*page)?));
            }
        }
        Some(pages)
    }

    /// Appends the kept batches of `key`, marking what they draw from as
    /// used this frame. False when nothing usable is kept.
    fn reuse_picture(
        &mut self,
        key: &PictureKey,
        placement: Placement,
        scale: f32,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<bool, RendererError> {
        let Some(mut kept) = self.picture_batches.kept.get_mut(key) else {
            return Ok(false);
        };
        // The window's binding of each page must still be the generation
        // the glyphs were placed in, and the shared atlas must still hold
        // it; touching the pages also keeps them from eviction as a
        // resolve would.
        let pages_current = kept
            .pages
            .iter()
            .all(|&(page, generation)| self.atlas_pages.generation(page) == Some(generation));
        if !pages_current || (!kept.pages.is_empty() && !self.shared.touch_glyph_pages(&kept.pages))
        {
            self.picture_batches.bytes -= kept.bytes();
            self.picture_batches.kept.remove(key);
            return Ok(false);
        }
        if kept.placement != placement {
            if !kept.fits(placement, key.slot, scale) {
                return Ok(false);
            }
            kept.place(placement);
        }
        kept.used = self.counters.frames;
        self.frame_pinned_glyph_pages
            .extend(kept.pages.iter().map(|(page, _)| *page));
        // Uploading an image needs the whole renderer. Few text pictures hold
        // one, and the others are looked up just once.
        if !kept.images.is_empty() {
            let images = std::mem::take(&mut kept.images);
            let ensured = images
                .iter()
                .try_for_each(|image| self.ensure_gpu_image(image));
            kept = self
                .picture_batches
                .kept
                .get_mut(key)
                .expect("kept picture");
            kept.images = images;
            ensured?;
        }
        if let Some(reach) = kept.reach
            && self.lowering_slot != 0
        {
            self.slots.note(self.lowering_slot, reach);
        }
        replay(batches, &kept.batches, scale, self.table_pipeline.is_some());
        self.counters.pictures_reused += 1;
        Ok(true)
    }
}
