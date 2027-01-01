//! Partial writes retain the original UV mapping and sampling period. The
//! source is always a newly painted group or an ordered backdrop capture,
//! never the retained destination. A scratch pass has no history: walk
//! backwards from the damaged output to cover every tap it may read.
use super::backdrop_cache::intersect;
use super::effects::BlurJob;
use super::*;
use incular_painting::{LayerId, TileMode};

// Bounded, allocation-free damage history. Keep at most two separated
// regions; a third distinct region collapses to the old conservative union.
// Merge edge-touching regions as well as overlaps to avoid pointless draws.
fn joined(a: PixelRect, b: PixelRect) -> bool {
    a.x <= b.right() && b.x <= a.right() && a.y <= b.bottom() && b.y <= a.bottom()
}

pub(super) struct DamageRegions {
    pub(super) bounds: PixelRect,
    pub(super) disjoint: Option<[PixelRect; 2]>,
}

impl DamageRegions {
    pub(super) fn collect(mut rects: impl Iterator<Item = PixelRect>) -> Option<Self> {
        let first = rects.next()?;
        let mut bounds = first;
        let mut a = first;
        let mut b: Option<PixelRect> = None;
        let mut collapsed = false;
        for rect in rects {
            bounds = bounds.union(rect);
            if collapsed {
                continue;
            }
            if joined(a, rect) {
                a = a.union(rect);
            } else if let Some(second) = &mut b {
                if joined(*second, rect) {
                    *second = second.union(rect);
                } else {
                    collapsed = true;
                    b = None;
                }
            } else {
                b = Some(rect);
            }
            if let Some(second) = b
                && joined(a, second)
            {
                a = a.union(second);
                b = None;
            }
        }
        Some(Self {
            bounds,
            disjoint: b.map(|b| [a, b]),
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Update {
    pub(super) layer: LayerId,
    pub(super) damage: PixelRect,
    disjoint: Option<[PixelRect; 2]>,
}

impl Update {
    /// Translate source-local damage into the blur's common frame. Both
    /// edges are rounded out, exactly as for the single-region path.
    pub(super) fn translated(mut self, origin: [f32; 2]) -> Self {
        let shift = |mut rect: PixelRect| {
            rect.x += origin[0].floor() as u32;
            rect.y += origin[1].floor() as u32;
            rect.width += u32::from(origin[0].fract() != 0.);
            rect.height += u32::from(origin[1].fract() != 0.);
            rect
        };
        self.disjoint = self.disjoint.map(|regions| regions.map(shift));
        self.damage = shift(self.damage);
        self
    }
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
        let regions = input?.damage(entry.footprint.as_ref()?)?;
        Some(Update {
            layer,
            damage: regions.bounds,
            disjoint: regions.disjoint,
        })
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

/// One or two provably disjoint scissors for a single raster pass. A pair
/// never writes the same texel twice and needs just one attachment load,
/// pipeline, bind group and render pass.
#[derive(Clone, Copy)]
pub(super) struct PassScissors {
    pub(super) first: PixelRect,
    pub(super) second: Option<PixelRect>,
}

impl PassScissors {
    pub(super) fn single(first: PixelRect) -> Self {
        Self {
            first,
            second: None,
        }
    }

    fn pair(first: PixelRect, second: PixelRect) -> Option<Self> {
        // If halos join at any step, take the original single-union chain,
        // rather than drawing an expanded middle rectangle whose texels
        // weren't computed by the previous pass.
        (!joined(first, second)).then_some(Self {
            first,
            second: Some(second),
        })
    }

    pub(super) fn area(self) -> u64 {
        self.first.area() + self.second.map_or(0, PixelRect::area)
    }
}

pub(super) struct BlurScissors {
    pub(super) update: Update,
    pub(super) output: PassScissors,
    pub(super) vertical: PassScissors,
    pub(super) horizontal: PassScissors,
    pub(super) downsample: PassScissors,
}

struct SingleBlurScissors {
    output: PixelRect,
    vertical: PixelRect,
    horizontal: PixelRect,
    downsample: PixelRect,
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
        if let Some([a, b]) = update.disjoint
            && let (Some(a), Some(b)) = (self.scissors_for(a), self.scissors_for(b))
            && let Some(output) = PassScissors::pair(a.output, b.output)
            && let Some(vertical) = PassScissors::pair(a.vertical, b.vertical)
            && let Some(horizontal) = PassScissors::pair(a.horizontal, b.horizontal)
            && let Some(downsample) = PassScissors::pair(a.downsample, b.downsample)
        {
            // An extra draw is only worthwhile for a material saving.
            // Tiny targets / close edits keep the cheaper original path.
            let union_area = a.output.union(b.output).area();
            if output.area().saturating_mul(4) <= union_area.saturating_mul(3)
                && union_area.saturating_sub(output.area()) >= 4096
            {
                return Some(BlurScissors {
                    update,
                    output,
                    vertical,
                    horizontal,
                    downsample,
                });
            }
        }
        let single = self.scissors_for(update.damage)?;
        Some(BlurScissors {
            update,
            output: PassScissors::single(single.output),
            vertical: PassScissors::single(single.vertical),
            horizontal: PassScissors::single(single.horizontal),
            downsample: PassScissors::single(single.downsample),
        })
    }

    fn scissors_for(&self, damage: PixelRect) -> Option<SingleBlurScissors> {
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
            damage.expanded(rx, ry, 1, output.right(), output.bottom()),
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
        Some(SingleBlurScissors {
            output: local,
            horizontal,
            vertical,
            downsample,
        })
    }
}
