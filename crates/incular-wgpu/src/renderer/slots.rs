//! Slots on the GPU: draws inside a slot carry its index, and the vertex
//! shaders move or fade them by the slot table (`slot_table.wgsl`).
//!
//! Lowering bakes every draw where the scene's slot entries placed it at
//! that time, so the table only ever holds the difference to then: zero
//! after a full lowering. When a later frame brings the same commands with
//! a different table, the renderer redraws the batches it kept, with only
//! the table rewritten, as long as every moved slot's content allows that
//! move ([`SlotReach`]). Otherwise it lowers the scene again.

use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::pipelines::{GpuSlot, SLOT_TABLE_SLOTS};
use incular_core::time::{Duration, Instant};
use incular_painting::{SceneRevision, SlotCurve, SlotEntry, SlotTable};

/// How far the table may move or fade one slot's draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SlotReach {
    /// The table may move the draws by any offset, by whole device pixels
    /// horizontally, or not at all.
    pub(super) moves: SlotMoves,
    /// Every draw applies the slot's opacity.
    pub(super) fades: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SlotMoves {
    Never,
    /// Pixel-snapped text keeps its horizontal mask phase.
    WholeX,
    Any,
}

impl SlotReach {
    const OPEN: Self = Self {
        moves: SlotMoves::Any,
        fades: true,
    };
    /// A draw the table cannot place.
    pub(super) const FIXED: Self = Self {
        moves: SlotMoves::Never,
        fades: false,
    };
    /// A draw placed by its translation that ignores the slot's opacity.
    pub(super) const MOVES: Self = Self {
        moves: SlotMoves::Any,
        fades: false,
    };
    /// Pixel-snapped glyphs.
    pub(super) const SNAPPED: Self = Self {
        moves: SlotMoves::WholeX,
        fades: false,
    };
    /// A composite: faded by the slot, placed where its group was drawn.
    pub(super) const FADES: Self = Self {
        moves: SlotMoves::Never,
        fades: true,
    };
    /// A draw that both moves and fades with its slot.
    pub(super) const ANY: Self = Self::OPEN;

    pub(super) fn narrow(&mut self, other: Self) {
        self.moves = self.moves.min(other.moves);
        self.fades &= other.fades;
    }
}

/// The scene the renderer lowered last and what its slots allow.
#[derive(Default)]
pub(super) struct SlotFrame {
    /// Entries the last lowering placed draws with, by slot.
    pub(super) lowered: Vec<SlotEntry>,
    /// What each slot's draws allow, by slot.
    pub(super) reach: Vec<SlotReach>,
    /// The table as the GPU holds it.
    uploaded: Vec<GpuSlot>,
    /// Scratch for the next table.
    next: Vec<GpuSlot>,
    /// Batches of the last full lowering, kept while they can be redrawn.
    pub(super) batches: Vec<DrawBatch>,
    /// What those batches show.
    pub(super) key: Option<LoweredScene>,
    /// Origin of the animation times the table holds, while one runs.
    epoch: Option<Instant>,
    /// Lowering bakes every slot where the table has it, and stamps no
    /// draw with a slot: for images rendered apart from the window's
    /// frame, which the window's GPU table does not describe.
    baking: bool,
}

/// Everything besides the slot table that a kept lowering depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LoweredScene {
    pub(super) revision: Option<SceneRevision>,
    pub(super) scale: f32,
    pub(super) width: u32,
    pub(super) height: u32,
    /// Shared textures and glyph pages the batches sample from.
    pub(super) textures: u64,
}

impl SlotFrame {
    /// Starts lowering `table` at `now`: draws inside slots are placed where
    /// the table has them then, and every slot allows anything until a draw
    /// narrows it.
    pub(super) fn begin_lowering(&mut self, table: Option<&SlotTable>, now: Instant) {
        self.lowered.clear();
        if let Some(table) = table {
            let slots = table.entries().len().min(SLOT_TABLE_SLOTS);
            self.lowered
                .extend((0..slots as u32).map(|slot| table.entry_at(slot, now)));
        }
        self.reach.clear();
        self.reach.resize(self.lowered.len(), SlotReach::OPEN);
        self.batches.clear();
        self.key = None;
    }

    /// A frame that bakes `table` at `now` into the draws it lowers.
    pub(super) fn baking(table: Option<&SlotTable>, now: Instant) -> Self {
        let mut frame = Self {
            baking: true,
            ..Self::default()
        };
        frame.begin_lowering(table, now);
        frame
    }

    /// The entry lowering places `slot` with.
    pub(super) fn entry(&self, slot: u32) -> SlotEntry {
        self.lowered
            .get(slot as usize)
            .copied()
            .unwrap_or(SlotEntry::IDENTITY)
    }

    /// Whether lowering can give draws of `slot` to the GPU table.
    pub(super) fn is_tabled(&self, slot: u32) -> bool {
        !self.baking && slot != 0 && (slot as usize) < self.lowered.len()
    }

    /// Notes a draw of `slot` that allows the table `reach`.
    pub(super) fn note(&mut self, slot: u32, reach: SlotReach) {
        if let Some(held) = self.reach.get_mut(slot as usize) {
            held.narrow(reach);
        }
    }

    /// Prepares the table the GPU needs to draw `table` at `now` with the
    /// batches of the last lowering. Returns false when some slot moved or
    /// faded beyond what its draws allow.
    pub(super) fn prepare(&mut self, table: Option<&SlotTable>, scale: f32, now: Instant) -> bool {
        let entries = table.map_or(0, |table| table.entries().len());
        if entries != self.lowered.len() {
            return false;
        }
        self.begin_table(table, now);
        for slot in 0..entries as u32 {
            let Some(gpu) = self.gpu_slot(table, slot, scale) else {
                return false;
            };
            self.next.push(gpu);
        }
        self.stamp_time(now);
        true
    }

    /// Prepares the table a full lowering at `now` needs. Slots whose
    /// draws cannot follow their animation hold where lowering placed them,
    /// so the next frame lowers them again.
    pub(super) fn prepare_lowered(&mut self, table: Option<&SlotTable>, scale: f32, now: Instant) {
        self.begin_table(table, now);
        for slot in 0..self.lowered.len() as u32 {
            let gpu = self.gpu_slot(table, slot, scale).unwrap_or_default();
            self.next.push(gpu);
        }
        self.stamp_time(now);
    }

    fn begin_table(&mut self, table: Option<&SlotTable>, now: Instant) {
        self.next.clear();
        // Times reach the GPU as seconds since the epoch, in single
        // precision: move the epoch before they lose a frame's resolution.
        let animating = table.is_some_and(|table| table.is_animating(now));
        if !animating {
            self.epoch = None;
        } else if self
            .epoch
            .is_none_or(|epoch| now.saturating_duration_since(epoch) > SLOT_EPOCH_SPAN)
        {
            self.epoch = Some(now);
        }
    }

    /// The instances of a batch drawn under `scissor` that can cover any
    /// of its pixels with the table prepared for this frame.
    ///
    /// Content of a translation slot is recorded past its clip, so it can
    /// move without a new recording: most of it lies outside the scissor
    /// at any one time. Those instances draw nothing, yet each still runs
    /// the vertex shader, which a small GPU pays for in full. Instances in
    /// paint order mostly follow the content's layout, so trimming the
    /// runs outside the scissor at either end of a batch skips nearly all
    /// of them, at a cost of one bounds test per skipped instance.
    pub(super) fn reaching<T: SlotPlaced>(
        &self,
        instances: &[T],
        scissor: [u32; 4],
    ) -> std::ops::Range<u32> {
        let [x, y, width, height] = scissor.map(|value| value as f32);
        let reaches = |instance: &T| {
            let Some(slot) = self.next.get(instance.slot() as usize) else {
                return true;
            };
            // An animating slot moves along its curve on the GPU.
            if slot.now[3] != 0. {
                return true;
            }
            let Some(bounds @ [left, top, right, bottom]) = instance.device_bounds() else {
                return true;
            };
            if !bounds.iter().all(|value| value.is_finite()) {
                return true;
            }
            let [dx, dy] = [slot.now[0], slot.now[1]];
            left + dx < x + width + REACH_MARGIN
                && right + dx > x - REACH_MARGIN
                && top + dy < y + height + REACH_MARGIN
                && bottom + dy > y - REACH_MARGIN
        };
        let start = instances
            .iter()
            .position(reaches)
            .unwrap_or(instances.len());
        let end = instances[start..]
            .iter()
            .rposition(reaches)
            .map_or(start, |last| start + last + 1);
        start as u32..end as u32
    }

    /// A backdrop sees the shader's placement, not just the slot number
    /// in a retained instance. Animations also read the clock in slot zero.
    pub(super) fn hash_placement(&self, slot: u32, hash: &mut impl std::hash::Hasher) {
        if let Some(entry) = self.next.get(slot as usize) {
            hash.write(bytemuck::bytes_of(entry));
            if entry.now[3] != 0. {
                hash.write(bytemuck::bytes_of(&self.next[0]));
            }
        }
    }

    /// Writes the frame time into slot zero while some slot animates.
    fn stamp_time(&mut self, now: Instant) {
        if let (Some(epoch), Some(scene)) = (self.epoch, self.next.first_mut()) {
            scene.end[0] = seconds_since(epoch, now);
        }
    }

    /// The GPU form of `slot` relative to where lowering placed it, or
    /// `None` when its draws cannot be moved or faded that way.
    fn gpu_slot(&self, table: Option<&SlotTable>, slot: u32, scale: f32) -> Option<GpuSlot> {
        let index = slot as usize;
        let (then, reach) = (self.lowered[index], self.reach[index]);
        let animation = table.and_then(|table| table.animation(slot));
        let entry = match (animation, self.epoch) {
            // Every animation ended: the slot rests at its end.
            (Some(animation), None) => animation.end,
            _ => table.map_or(SlotEntry::IDENTITY, |table| table.entry(slot)),
        };
        let now = slot_delta(then, entry, reach, scale)?;
        let mut gpu = GpuSlot {
            now: [now[0], now[1], now[2], 0.],
            ..GpuSlot::default()
        };
        let Some((animation, epoch)) = animation.zip(self.epoch) else {
            return Some(gpu);
        };
        let end = slot_delta(then, animation.end, reach, scale)?;
        if reach.moves == SlotMoves::WholeX && end[0] != now[0] {
            // Snapped glyphs would pass through fractional pixels.
            return None;
        }
        let (curve, control) = match animation.timing.curve {
            SlotCurve::Linear => (0., [0.; 4]),
            SlotCurve::Cubic { x1, y1, x2, y2 } => (1., [x1, y1, x2, y2]),
        };
        gpu.now[3] = 1.;
        gpu.end = [end[0], end[1], end[2], curve];
        gpu.timing = [
            seconds_since(epoch, animation.timing.start),
            animation.timing.duration.as_secs_f32(),
            0.,
            0.,
        ];
        gpu.curve = control;
        Some(gpu)
    }

    /// Writes the entries of the prepared table that differ from what the
    /// GPU holds. Returns the bytes written.
    pub(super) fn write(
        &mut self,
        uploads: &mut super::upload_belt::UploadBelt,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
    ) -> u64 {
        let (uploaded, table) = (&mut self.uploaded, &self.next[..]);
        if uploaded.len() < table.len() {
            uploaded.resize(table.len(), GpuSlot::default());
        }
        // Slots past the table keep their last values: no draw reads them.
        #[cfg(incular_d3d11)]
        {
            // Direct3D 11 constant buffers are rewritten whole.
            if uploaded[..table.len()] == *table {
                return 0;
            }
            uploaded[..table.len()].copy_from_slice(table);
            uploaded.resize(SLOT_TABLE_SLOTS, GpuSlot::default());
            uploads.write(queue, buffer, 0, bytemuck::cast_slice(uploaded));
            (uploaded.len() * size_of::<GpuSlot>()) as u64
        }
        #[cfg(not(incular_d3d11))]
        {
            let Some(first) = (0..table.len()).find(|&slot| uploaded[slot] != table[slot]) else {
                return 0;
            };
            let last = (first..table.len())
                .rev()
                .find(|&slot| uploaded[slot] != table[slot])
                .expect("a differing slot");
            uploaded[first..=last].copy_from_slice(&table[first..=last]);
            let bytes = bytemuck::cast_slice(&table[first..=last]);
            uploads.write(queue, buffer, (first * size_of::<GpuSlot>()) as u64, bytes);
            bytes.len() as u64
        }
    }
}

impl WgpuRenderer {
    /// The slot of the draw being lowered, noting what the draw allows the
    /// table to do with it.
    pub(super) fn slot_draw(&mut self, reach: SlotReach) -> u32 {
        let slot = self.lowering_slot;
        if slot != 0 {
            self.note_slot(reach);
        }
        slot
    }

    /// Narrows what the slot being lowered allows to `reach`, and what a
    /// picture being kept records for it.
    pub(super) fn note_slot(&mut self, reach: SlotReach) {
        self.slots.note(self.lowering_slot, reach);
        if let Some(capture) = &mut self.picture_batches.capture {
            capture.reach.get_or_insert(reach).narrow(reach);
        }
    }
}

impl WgpuRenderer {
    /// Gives an opacity group's composite to the slot being lowered: an
    /// opacity slot fades it, and nothing moves it.
    pub(super) fn slot_composite(&mut self, mut batch: DrawBatch) -> DrawBatch {
        if let DrawBatch::Offscreen { instance, .. } = &mut batch {
            instance.slot = self.slot_draw(SlotReach::FADES);
        }
        batch
    }
}

/// Commands whose draws the table cannot move or fade: clips, which the
/// renderer resolves to scissors, stencils and clip tables in place, and
/// layers that render into textures of their own.
pub(super) fn slot_holds_still(command: &PaintCommand) -> bool {
    matches!(
        command,
        PaintCommand::HardEdgeRect { .. }
            | PaintCommand::LayerImage { .. }
            | PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PushClipPath { .. }
            | PaintCommand::PushBlur { .. }
            | PaintCommand::PushMorphology { .. }
            | PaintCommand::PushViewportStretch { .. }
            | PaintCommand::PushDropShadow { .. }
            | PaintCommand::PushColorFilter { .. }
            | PaintCommand::PushImageColorFilter { .. }
            | PaintCommand::PushBlend { .. }
            | PaintCommand::PushShaderMask { .. }
            | PaintCommand::PushBackdropFilter { .. }
            | PaintCommand::PushMatrixFilter { .. }
            | PaintCommand::PushProjectiveTransform { .. }
            // Canvas fills, vertex meshes and filtered or hard-edged paths
            // draw through pipelines that do not read the slot table.
            | PaintCommand::CanvasColor { .. }
            | PaintCommand::CanvasRect { .. }
            | PaintCommand::CanvasShader { .. }
            | PaintCommand::ClipBacking { .. }
            | PaintCommand::SolidVertices { .. }
            | PaintCommand::ColoredVertices { .. }
            | PaintCommand::GradientVertices { .. }
            | PaintCommand::FilteredPath { .. }
            | PaintCommand::HardEdgePath { .. }
            | PaintCommand::PushCanvasLayer { .. }
            | PaintCommand::PushClipRectDifference { .. }
            | PaintCommand::TintedAtlasSprite { .. }
    )
}

/// Device pixels an instance may cover past the bounds
/// [`SlotPlaced::device_bounds`] gives: the antialiasing fringe, a snapped
/// glyph's rounded baseline, and rounding between the CPU and the GPU.
const REACH_MARGIN: f32 = 2.;

/// A draw instance the slot table may move.
pub(super) trait SlotPlaced {
    fn slot(&self) -> u32;
    /// Device-space `[left, top, right, bottom]` of the quad the vertex
    /// shader emits where lowering placed it, within [`REACH_MARGIN`];
    /// `None` when that is not cheap to bound.
    fn device_bounds(&self) -> Option<[f32; 4]>;
}

impl SlotPlaced for crate::pipelines::GpuGlyphInstance {
    fn slot(&self) -> u32 {
        u32::from(self.slot)
    }

    fn device_bounds(&self) -> Option<[f32; 4]> {
        let [x, y, width, height] = self.rect;
        Some(affine_bounds(
            self.affine,
            self.translation,
            [x, y, x + width, y + height],
        ))
    }
}

impl SlotPlaced for crate::pipelines::GpuRRectInstance {
    fn slot(&self) -> u32 {
        u32::from(self.slot)
    }

    fn device_bounds(&self) -> Option<[f32; 4]> {
        let [x, y, width, height] = self.rect;
        let [_, b, c, _] = self.affine;
        // The square-rect shader widens a sheared or shrunk exact-coverage
        // quad by the inverse image of a device pixel.
        if self.flags & 255 == 3 && (b != 0. || c != 0.) {
            return None;
        }
        // Both shaders widen the quad by a device pixel's local size, the
        // square one by up to half a device pixel more.
        let device = [self.options[2], self.options[3]];
        let pad = |extent: f32, device: f32| {
            if device > 0. {
                2. * extent / device.max(1e-6)
            } else {
                0.
            }
        };
        let (pad_x, pad_y) = (pad(width, device[0]), pad(height, device[1]));
        Some(affine_bounds(
            self.affine,
            [self.translation[0], self.translation[1]],
            [x - pad_x, y - pad_y, x + width + pad_x, y + height + pad_y],
        ))
    }
}

/// Bounds of `rect` (`[left, top, right, bottom]`) mapped by the shaders'
/// `[a, b, c, d]` linear part and `translation`.
fn affine_bounds(affine: [f32; 4], translation: [f32; 2], rect: [f32; 4]) -> [f32; 4] {
    let [a, b, c, d] = affine;
    let [left, top, right, bottom] = rect;
    let corners = [(left, top), (right, top), (left, bottom), (right, bottom)].map(|(x, y)| {
        (
            a * x + c * y + translation[0],
            b * x + d * y + translation[1],
        )
    });
    corners.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |[l, t, r, bt], &(x, y)| [l.min(x), t.min(y), r.max(x), bt.max(y)],
    )
}

/// How long one epoch serves slot animation times: single precision keeps
/// a tenth of a millisecond this far out.
const SLOT_EPOCH_SPAN: Duration = Duration::from_secs(1024);

/// Seconds from `epoch` to `time`, negative before it.
fn seconds_since(epoch: Instant, time: Instant) -> f32 {
    match time.checked_duration_since(epoch) {
        Some(elapsed) => elapsed.as_secs_f32(),
        None => -epoch.duration_since(time).as_secs_f32(),
    }
}

/// The device offset and opacity factor minus one that take draws placed
/// at `then` to `now`, or `None` when `reach` does not allow that.
fn slot_delta(then: SlotEntry, now: SlotEntry, reach: SlotReach, scale: f32) -> Option<[f32; 3]> {
    let moved = now.offset - then.offset;
    let mut moved = [moved.x * scale, moved.y * scale];
    if moved != [0., 0.] {
        match reach.moves {
            SlotMoves::Never => return None,
            SlotMoves::WholeX => {
                let whole = moved[0].round();
                if (moved[0] - whole).abs() > 1e-3 {
                    return None;
                }
                moved[0] = whole;
            }
            SlotMoves::Any => {}
        }
    }
    let fade = if now.opacity == then.opacity {
        0.
    } else if reach.fades && then.opacity > 0. {
        now.opacity / then.opacity - 1.
    } else {
        return None;
    };
    Some([moved[0], moved[1], fade])
}
