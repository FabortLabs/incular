//! Glyph masks prepared ahead of the frame that shows them.
//!
//! A scrolled list builds rows ahead of the viewport, but whatever a clip
//! hides is culled before it reaches the GPU, so the frame that scrolls a
//! row in has to rasterize all its new glyphs at once. After each frame,
//! this pass rasterizes a bounded number of masks for text just outside
//! the clip instead: runs lowering culled within [`PREFETCH_MARGIN`], then
//! the pictures the scene culled there ([`DisplayList::prefetch_pictures`]).
//!
//! Prefetching only takes free atlas space and never evicts a page, so it
//! cannot cost a visible glyph its mask. Work left over when a frame's
//! budget runs out resumes on the next frame while the scene's prefetch
//! set is unchanged, and starts over when it changes.

use super::*;
use incular_painting::{GlyphRun, PREFETCH_MARGIN};
use std::collections::HashSet;

/// Masks one frame rasterizes ahead at most: about two rows of new text,
/// a small fraction of a frame next to the rasterization it saves.
const PREFETCH_MASKS_PER_FRAME: usize = 48;

/// Glyph lookups one frame spends at most, cached ones included, so a
/// prefetch set whose glyphs are all resident stays cheap to re-walk.
const PREFETCH_LOOKUPS_PER_FRAME: usize = 2048;

/// The pass's state, kept across frames so it can resume.
#[derive(Default)]
pub(super) struct GlyphPrefetch {
    /// Whether lowering notes the runs it culls: only while lowering a
    /// frame's scene, not effect or capture content.
    noting: bool,
    /// Runs the last lowering culled within the margin, as drawn.
    culled: Vec<(Arc<GlyphRun>, Transform)>,
    /// Next culled run, and the next glyph in it.
    culled_cursor: (usize, usize),
    /// The scene prefetch set being walked: its address, length and scale.
    pictures_key: Option<(usize, usize, u32)>,
    /// Next picture, command and glyph in the prefetch set.
    picture_cursor: (usize, usize, usize),
    /// Transforms pushed inside the current picture, its own first.
    transforms: Vec<Transform>,
    /// Pages fresh prefetches went to, pinned for the rest of the pass.
    pinned: HashSet<u16>,
}

impl GlyphPrefetch {
    /// Starts noting the runs the scene lowering about to begin culls.
    pub(super) fn begin_lowering(&mut self) {
        self.noting = true;
        self.culled.clear();
        self.culled_cursor = (0, 0);
    }

    pub(super) fn end_lowering(&mut self) {
        self.noting = false;
    }

    /// Notes `run`, which lowering culled against `clip` or `target`, when
    /// it lies within [`PREFETCH_MARGIN`] of both.
    pub(super) fn note_culled(
        &mut self,
        run: &Arc<GlyphRun>,
        transform: Transform,
        clip: ClipState,
        target: Rect,
    ) {
        if self.noting
            && self.culled.len() < PREFETCH_LIMIT_RUNS
            && !glyph_run_beyond(run, transform, clip, target, PREFETCH_MARGIN)
        {
            self.culled.push((Arc::clone(run), transform));
        }
    }
}

/// Culled runs one lowering notes at most.
const PREFETCH_LIMIT_RUNS: usize = 256;

/// What is left of one frame's prefetch budget.
struct Budget {
    masks: usize,
    lookups: usize,
    /// The atlas refused a placement: it is full until something evicts.
    full: bool,
}

impl Budget {
    fn spent(&self) -> bool {
        self.full || self.masks == 0 || self.lookups == 0
    }
}

impl WgpuRenderer {
    /// Rasterizes masks for text just outside the clips of the scene `list`
    /// last presented, within a per-frame budget; see the module docs.
    /// Returns how many masks it rasterized.
    pub(super) fn prefetch_glyphs(&mut self, list: &DisplayList, scale: f32) -> usize {
        let mut state = std::mem::take(&mut self.glyph_prefetch);
        state.pinned.clear();
        let mut budget = Budget {
            masks: PREFETCH_MASKS_PER_FRAME,
            lookups: PREFETCH_LOOKUPS_PER_FRAME,
            full: false,
        };
        // Runs of the scene itself first: they are nearest to the clip.
        while let Some((run, transform)) = state.culled.get(state.culled_cursor.0) {
            if !self.prefetch_run(
                run,
                *transform,
                scale,
                &mut state.culled_cursor.1,
                &mut budget,
                &mut state.pinned,
            ) {
                break;
            }
            state.culled_cursor = (state.culled_cursor.0 + 1, 0);
        }
        let pictures = list.prefetch_pictures();
        let key = Some((pictures.as_ptr() as usize, pictures.len(), scale.to_bits()));
        if state.pictures_key != key {
            state.pictures_key = key;
            state.picture_cursor = (0, 0, 0);
            state.transforms.clear();
        }
        'pictures: while !budget.spent() {
            let (picture, command, glyph) = &mut state.picture_cursor;
            let Some(prefetch) = pictures.get(*picture) else {
                break;
            };
            if state.transforms.is_empty() {
                state.transforms.push(prefetch.transform());
            }
            let commands = prefetch.picture().commands();
            while let Some(paint) = commands.get(*command) {
                let top = *state.transforms.last().expect("picture transform pushed");
                match paint {
                    PaintCommand::PushTransform { transform } => {
                        state.transforms.push(top.then(*transform));
                    }
                    PaintCommand::PopTransform if state.transforms.len() > 1 => {
                        state.transforms.pop();
                    }
                    PaintCommand::GlyphRun { run, .. } | PaintCommand::ClearGlyphRun { run } => {
                        if !self.prefetch_run(
                            run,
                            top,
                            scale,
                            glyph,
                            &mut budget,
                            &mut state.pinned,
                        ) {
                            break 'pictures;
                        }
                        *glyph = 0;
                    }
                    _ => {}
                }
                *command += 1;
            }
            state.picture_cursor = (*picture + 1, 0, 0);
            state.transforms.clear();
        }
        self.glyph_prefetch = state;
        let rasterized = PREFETCH_MASKS_PER_FRAME - budget.masks;
        if rasterized > 0 {
            self.shared.flush_glyph_uploads();
        }
        rasterized
    }

    /// Prefetches `run`'s glyphs from `*next` on, advancing it; false when
    /// the budget ran out first.
    fn prefetch_run(
        &self,
        run: &GlyphRun,
        transform: Transform,
        scale: f32,
        next: &mut usize,
        budget: &mut Budget,
        pinned: &mut HashSet<u16>,
    ) -> bool {
        let surface = GlyphSurface {
            transform,
            width: self.target_width as f32,
            height: self.target_height as f32,
            scale,
        };
        let mut resolver = self.shared.resolve_glyph_run(run, f64::from(scale));
        while let Some(glyph) = run.glyphs.get(*next) {
            if budget.spent() {
                return false;
            }
            budget.lookups -= 1;
            let origin = glyph_device_origin(run, glyph.offset, surface);
            match resolver.prefetch(glyph.id, glyph_phase(origin), pinned) {
                crate::GlyphPrefetch::Rasterized(_) => budget.masks -= 1,
                crate::GlyphPrefetch::Refused => {
                    budget.full = true;
                    return false;
                }
                crate::GlyphPrefetch::Cached | crate::GlyphPrefetch::Unavailable => {}
            }
            *next += 1;
        }
        true
    }
}
