//! Prepare only visible runs, after a real miss established a parsed
//! font. Prefetch and speculative filter probes retain their early exits.
use super::*;
use crate::render_plan::{GlyphSurface, glyph_device_origin, glyph_phase};

const WINDOW: usize = 48;
const MIN_MISSES: usize = 12;
// At most 3 MiB of outstanding masks plus 4 MiB of supersampled f32
// coverage scratch per lane. Larger outlines use the serial limit.
const MAX_PIXELS: usize = 256 * 256;

struct Job {
    key: GlyphInstanceKey,
    mask: Option<PreparedMask>,
}

#[derive(Default)]
pub(crate) struct VisibleMasks {
    scanned_to: usize,
    pending: Vec<Job>,
}

impl VisibleMasks {
    pub(crate) fn prepare(
        &mut self,
        atlas: &mut GlyphAtlas,
        run: &GlyphRun,
        request: GlyphRasterRequest,
        surface: GlyphSurface,
        start: usize,
    ) -> u64 {
        if start < self.scanned_to || run.glyphs.len() - start < MIN_MISSES || request.ppem() > 256.
        {
            return 0;
        }
        let Some(parsed) = atlas.fonts.get(&run.font.id()) else {
            return 0;
        };
        self.scanned_to = (start + WINDOW).min(run.glyphs.len());
        self.pending.clear();
        let mut seen = std::collections::HashSet::new();
        for glyph in &run.glyphs[start..self.scanned_to] {
            let phase = glyph_phase(glyph_device_origin(run, glyph.offset, surface));
            let key = GlyphInstanceKey::for_run(request, run, glyph.id, phase);
            if !seen.insert(key.base) || atlas.entries.get(&key).is_some() {
                continue;
            }
            self.pending.push(Job { key, mask: None });
        }
        if self.pending.len() < MIN_MISSES {
            self.pending.clear();
            return 0;
        }
        let started = Instant::now();
        let scheduled = crate::preparation::prepare(&mut self.pending, |chunk| {
            for job in chunk {
                job.mask = PreparedMask::raster(&parsed.font, &job.key, request, MAX_PIXELS);
            }
        });
        // Measure wall time once. Summing overlapping raster timers
        // would make the cold-text frame share exceed 100%.
        if !scheduled.is_empty() {
            atlas.counters.raster_time_total = atlas
                .counters
                .raster_time_total
                .saturating_add(started.elapsed());
        }
        // A worker can fail to start, or a glyph may exceed the scratch
        // budget. Unprepared keys fall through to the usual serial lookup.
        let helpers = self.pending[scheduled]
            .iter()
            .filter(|j| j.mask.is_some())
            .count();
        self.pending.retain(|job| job.mask.is_some());
        self.pending.reverse();
        helpers as u64
    }

    pub(crate) fn take(&mut self, glyph: u16, phase: [u8; 2]) -> Option<PreparedMask> {
        // One resolver = one font, variation location and physical size.
        let key = &self.pending.last()?.key.base;
        if (glyph, phase) != (key.glyph, key.phase) {
            return None;
        }
        self.pending.pop()?.mask
    }
}
