//! Partial writes retain the original UV mapping and sampling period. The
//! source is always a newly painted group or an ordered backdrop capture,
//! never the retained destination. A scratch pass has no history: walk
//! backwards from the damaged output to cover every tap it may read.
use super::backdrop_cache::intersect;
use super::effects::BlurJob;
use super::*;
use incular_painting::{LayerId, TileMode};

#[derive(Clone, Copy)]
pub(super) struct Update {
    pub(super) layer: LayerId,
    pub(super) damage: PixelRect,
}

impl WgpuRenderer {
    pub(super) fn effect_update(
        &self,
        layer: LayerId,
        input: Option<&EffectFootprint>,
    ) -> Option<Update> {
        let entry = self.effect_cache.get(&layer)?;
        if entry.device_generation != self.device_generation
            || entry.last_used_frame == self.counters.frames
        {
            return None;
        }
        let damage = input?.damage(entry.footprint.as_ref()?)?;
        Some(Update { layer, damage })
    }

    // Move, do not clone: the target cannot return to the scratch pool
    // while still retained. If recording fails, no stale history survives.
    pub(super) fn take_update_target(&mut self, update: Update) -> OffscreenTarget {
        let entry = self
            .effect_cache
            .remove(&update.layer)
            .expect("retained filter");
        self.remove_effect_cache_bytes(entry.bytes);
        self.counters.partial_effect_updates += 1;
        entry.target
    }
}

pub(super) struct BlurScissors {
    pub(super) update: Update,
    pub(super) output: PixelRect,
    pub(super) vertical: PixelRect,
    pub(super) horizontal: PixelRect,
    pub(super) downsample: PixelRect,
}

fn relative(rect: PixelRect, frame: PixelRect) -> PixelRect {
    PixelRect {
        x: rect.x - frame.x,
        y: rect.y - frame.y,
        ..rect
    }
}

impl BlurJob<'_> {
    pub(super) fn scissors(&self, update: Update) -> Option<BlurScissors> {
        let input = self.input;
        let output = self.output;
        // Repetition can project one edit onto disjoint opposite edges.
        // Clamp and mirror are local while the destination is contained
        // in the source (including clipped and shared backdrop captures).
        if self.profile != BlurProfile::Gaussian
            || self.tile_mode == TileMode::Repeated
            || self.tile_mode != TileMode::Decal
                && (self.source_origin[0] > input.x as f32
                    || self.source_origin[1] > input.y as f32
                    || self.source_origin[0] + self.source_size[0] < input.right() as f32
                    || self.source_origin[1] + self.source_size[1] < input.bottom() as f32
                    || intersect(input, output) != Some(output))
        {
            return None;
        }
        let [fx, fy] = self
            .sigma
            .map(|s| choose_blur_downsample_factor(s).min(self.downsample_factor));
        // One extra paired tap for quantisation and a bilinear neighbour;
        // the wide path also includes the box and the bilinear upsample.
        let radius = |s, f| blur_read_margin(s, f) + 2 * f;
        let [rx, ry] = [radius(self.sigma[0], fx), radius(self.sigma[1], fy)];
        let writes = intersect(
            update
                .damage
                .expanded(rx, ry, 1, output.right(), output.bottom()),
            output,
        )?;
        if writes == output {
            return None;
        }
        let local = relative(writes, output);
        let lw = input.width.div_ceil(fx);
        let lh = input.height.div_ceil(fy);
        let vertical = if self.downsample_factor == 1 {
            local
        } else {
            let low = relative(writes, input);
            let x = low.x / fx;
            let y = low.y / fy;
            PixelRect {
                x,
                y,
                width: low.right().div_ceil(fx) - x,
                height: low.bottom().div_ceil(fy) - y,
            }
            .expanded(2, 2, 1, lw, lh)
        };
        let horizontal = if self.downsample_factor == 1 {
            PixelRect {
                y: writes.y.checked_sub(input.y)?,
                ..local
            }
            .expanded(1, ry, 1, output.width, input.height)
        } else {
            vertical.expanded(1, ry.div_ceil(fy), 1, lw, lh)
        };
        let downsample = horizontal.expanded(rx.div_ceil(fx), 1, 1, lw, lh);
        Some(BlurScissors {
            update,
            output: local,
            horizontal,
            vertical,
            downsample,
        })
    }
}
