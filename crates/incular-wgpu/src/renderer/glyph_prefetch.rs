//! Glyph masks prepared ahead of the frame that shows them.
//!
//! A scrolled list builds rows ahead of the viewport, but whatever a clip
//! hides is culled before it reaches the GPU, so the frame that scrolls a
//! row in has to rasterize all its new glyphs at once. After each frame,
//! this pass rasterizes a bounded number of masks for text just outside
//! the clip instead: runs lowering culled within [`PREFETCH_MARGIN`] and
//! the pictures the scene culled there ([`DisplayList::prefetch_pictures`]).
//!
//! Prefetching only takes free atlas space and never evicts a page, so it
//! cannot cost a visible glyph its mask. Work left over when a frame's
//! budget runs out resumes on the next frame while the scene's prefetch
//! set is unchanged, and starts over when it changes.

use super::frame_budget::{Lane, Planner, Work};
use super::*;
use incular_painting::{GlyphRun, PREFETCH_MARGIN};
use std::collections::HashSet;

/// Masks one frame rasterizes ahead at most: about two rows of new text,
/// a small fraction of a frame next to the rasterization it saves.
const PREFETCH_MASKS_PER_FRAME: usize = 48;

/// Glyph lookups one frame spends at most, cached ones included, so a
/// prefetch set whose glyphs are all resident stays cheap to re-walk.
const PREFETCH_LOOKUPS_PER_FRAME: usize = 2048;

/// Non-text paint commands also cost time; limit walks even with a
/// coarse browser clock or an unpaced headless target.
const PREFETCH_COMMANDS_PER_FRAME: usize = 2048;

/// The pass's state, kept across frames so it can resume.
#[derive(Default)]
pub(super) struct GlyphPrefetch {
    /// Whether lowering notes the runs it culls: only while lowering a
    /// frame's scene, not effect or capture content.
    noting: bool,
    planner: Planner,
    noted: usize,
    scale: u32,
    /// Runs the last lowering culled within the margin, as drawn.
    culled: Vec<(Arc<GlyphRun>, Transform)>,
    /// Next culled run, and the next glyph in it.
    culled_cursor: (usize, usize),
    /// The scene prefetch set being walked: its address, length and scale.
    pictures_key: Option<(usize, usize, u32)>,
    /// Next picture, command and glyph in the prefetch set.
    picture_cursor: (usize, usize, usize),
    image_cursor: usize,
    /// Transforms pushed inside the current picture, its own first.
    transforms: Vec<Transform>,
    /// Pages fresh prefetches went to, pinned for the rest of the pass.
    pinned: HashSet<u16>,
}

impl GlyphPrefetch {
    /// Starts noting the runs the scene lowering about to begin culls.
    pub(super) fn begin_lowering(&mut self) {
        self.noting = true;
        self.noted = 0;
        // Recheck a finished set on the next full lowering: atlas pages
        // may have been evicted in the meantime. Never rewind a partial run.
        if self.culled_cursor.0 == self.culled.len() {
            self.culled_cursor = (0, 0);
        }
    }

    pub(super) fn end_lowering(&mut self) {
        self.noting = false;
        self.culled.truncate(self.noted);
        if self.culled_cursor.0 >= self.noted {
            self.culled_cursor = (self.noted, 0);
        }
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
            && self.noted < PREFETCH_LIMIT_RUNS
            && !glyph_run_beyond(run, transform, clip, target, PREFETCH_MARGIN)
        {
            // Keep a partial run across re-lowering if its prefix is
            // unchanged. Otherwise revisit the first changed placement.
            if let Some((old, placement)) = self.culled.get_mut(self.noted) {
                if !Arc::ptr_eq(old, run) || *placement != transform {
                    self.culled_cursor = self.culled_cursor.min((self.noted, 0));
                    *old = Arc::clone(run);
                    *placement = transform;
                }
            } else {
                self.culled.push((Arc::clone(run), transform));
            }
            self.noted += 1;
        }
    }
}

/// Culled runs one lowering notes at most.
const PREFETCH_LIMIT_RUNS: usize = 256;

/// What is left of one frame's prefetch budget.
struct Budget<'a> {
    schedule: PrefetchBudget<'a>,
    planner: &'a mut Planner,
    commands: usize,
    masks: usize,
    lookups: usize,
    /// The atlas refused a placement: it is full until something evicts.
    full: bool,
}

impl Budget<'_> {
    fn spent(&self) -> bool {
        self.full
            || self.masks == 0
            || self.lookups == 0
            || !self.schedule.admits(self.planner.glyph_cost())
    }
}

impl WgpuRenderer {
    /// Rotate first choice between both sources of nearby text, decoded
    /// images, and staging cleanup. All share the same absolute deadline.
    pub(super) fn run_frame_tail(
        &mut self,
        list: &DisplayList,
        scale: f32,
        schedule: PrefetchBudget<'_>,
    ) {
        let state = &mut self.glyph_prefetch;
        state.pinned.clear();
        if state.scale != scale.to_bits() {
            state.scale = scale.to_bits();
            state.culled_cursor = (0, 0);
        }
        let pictures = list.prefetch_pictures();
        let key = Some((pictures.as_ptr() as usize, pictures.len(), scale.to_bits()));
        if state.pictures_key != key {
            state.pictures_key = key;
            state.picture_cursor = (0, 0, 0);
            state.image_cursor = 0;
            state.transforms.clear();
        }
        if (state.culled_cursor.0 >= state.culled.len()
            && state.picture_cursor.0 >= pictures.len()
            && state.image_cursor >= pictures.len()
            && self.pending_trim == [0; 12])
            || !schedule.admits(Duration::ZERO)
        {
            return;
        }
        let mut state = std::mem::take(state);
        let lanes = state.planner.order();
        let mut budget = Budget {
            planner: &mut state.planner,
            schedule,
            commands: PREFETCH_COMMANDS_PER_FRAME,
            masks: PREFETCH_MASKS_PER_FRAME,
            lookups: PREFETCH_LOOKUPS_PER_FRAME,
            full: false,
        };
        let mut flushed = budget.masks;
        for lane in lanes {
            if !schedule.admits(Duration::ZERO) {
                break;
            }
            match lane {
                Lane::Culled => {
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
                }
                Lane::Pictures => {
                    'pictures: while state.picture_cursor.0 < pictures.len() && !budget.spent() {
                        let (picture, command, glyph) = &mut state.picture_cursor;
                        let prefetch = &pictures[*picture];
                        if state.transforms.is_empty() {
                            state.transforms.push(prefetch.transform());
                        }
                        let commands = prefetch.picture().commands();
                        while let Some(paint) = commands.get(*command) {
                            if budget.commands == 0 || budget.spent() {
                                break 'pictures;
                            }
                            budget.commands -= 1;
                            let top = *state.transforms.last().expect("picture transform pushed");
                            match paint {
                                PaintCommand::PushTransform { transform } => {
                                    state.transforms.push(top.then(*transform));
                                }
                                PaintCommand::PopTransform if state.transforms.len() > 1 => {
                                    state.transforms.pop();
                                }
                                PaintCommand::GlyphRun { run, .. }
                                | PaintCommand::ClearGlyphRun { run } => {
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
                }
                Lane::Images => {
                    // At most two small decoded thumbnails (32 KiB total)
                    // from the at most 64 nearby
                    // pictures. Restrict this to standalone linear draws so nearest
                    // icon pages and specialized filters keep their own admission path.
                    let mut uploads = 0;
                    while state.image_cursor < pictures.len()
                        && uploads < 2
                        && schedule.admits(budget.planner.cost(Work::Image))
                    {
                        let started = Instant::now();
                        let commands = pictures[state.image_cursor].picture().commands();
                        if let [
                            PaintCommand::Image {
                                image,
                                sampling: ImageSampling::Linear,
                                opacity,
                                ..
                            },
                        ] = commands
                            && *opacity > 0.
                        {
                            let Some(uploaded) = self.shared.prefetch_image(image) else {
                                break;
                            };
                            if uploaded {
                                budget.planner.record(Work::Image, started.elapsed());
                                uploads += 1;
                                self.counters.image_texture_creations += 1;
                                self.counters.image_texture_uploads += 1;
                            }
                        }
                        state.image_cursor += 1;
                    }
                }
                Lane::Staging => {
                    self.trim_instance_staging(Some((schedule, budget.planner)));
                }
            }
            // Don't carry an upload obligation across other classes.
            if budget.masks != flushed {
                let started = Instant::now();
                self.shared.flush_glyph_uploads();
                budget.planner.record(Work::Flush, started.elapsed());
                flushed = budget.masks;
            }
        }
        self.glyph_prefetch = state;
    }

    /// Prefetches `run`'s glyphs from `*next` on, advancing it; false when
    /// the budget ran out first.
    fn prefetch_run(
        &self,
        run: &GlyphRun,
        transform: Transform,
        scale: f32,
        next: &mut usize,
        budget: &mut Budget<'_>,
        pinned: &mut HashSet<u16>,
    ) -> bool {
        if budget.spent() {
            return false;
        }
        let surface = GlyphSurface {
            transform,
            width: self.target_width as f32,
            height: self.target_height as f32,
            scale,
        };
        let Some(mut resolver) = self.shared.try_resolve_glyph_run(run, f64::from(scale)) else {
            return false;
        };
        while let Some(glyph) = run.glyphs.get(*next) {
            if budget.spent() {
                return false;
            }
            let started = Instant::now();
            budget.lookups -= 1;
            let origin = glyph_device_origin(run, glyph.offset, surface);
            match resolver.prefetch(glyph.id, glyph_phase(origin), pinned) {
                crate::GlyphPrefetch::Rasterized(_) => {
                    budget.masks -= 1;
                    budget.planner.record(Work::Raster, started.elapsed());
                }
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
