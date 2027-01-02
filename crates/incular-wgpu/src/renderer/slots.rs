//! Slots on the GPU: draws inside a slot carry its index, and the vertex
//! shaders move or fade them by the slot table (`slot_table.wgsl`).
//!
//! Lowering bakes the initial placement. Translation and opacity carry
//! deltas; affine entries replace the whole device matrix. A zero entry
//! always selects the baked placement. When a later frame brings the same commands with
//! a different table, the renderer redraws the batches it kept, with only
//! the table rewritten, as long as every moved slot's content allows that
//! move ([`SlotReach`]). Otherwise it lowers the scene again.

use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::pipelines::{GpuSlot, SLOT_TABLE_SLOTS};
use incular_core::fast_hash::FastHashMap;
use incular_core::time::{Duration, Instant};
use incular_painting::{SceneRevision, SlotCurve, SlotEntry, SlotRevision, SlotTable};

#[cfg(incular_d3d11)]
const MAX_PLACEMENTS: usize = SLOT_TABLE_SLOTS;
#[cfg(not(incular_d3d11))]
const MAX_PLACEMENTS: usize = 1 << 16;

/// Only the first uniform page is allocated up front. A 1x1 placeholder
/// keeps the bind group valid until the first overflow. Four integer
/// texels preserve one matrix entry bit for bit, including on WebGL2.
#[cfg(not(incular_d3d11))]
pub(super) fn page(device: &wgpu::Device, rows: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("incular transform page"),
        size: wgpu::Extent3d {
            width: if rows == 0 { 1 } else { 1024 },
            height: rows.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

#[cfg(not(incular_d3d11))]
impl WgpuRenderer {
    pub(super) fn ensure_slot_page(&mut self) {
        let rows = self
            .slots
            .next
            .len()
            .saturating_sub(SLOT_TABLE_SLOTS)
            .div_ceil(256) as u32;
        if rows == 0 || (self.slot_page.width() == 1024 && self.slot_page.height() >= rows) {
            return;
        }
        self.replace_slot_page(rows.next_power_of_two());
    }

    fn replace_slot_page(&mut self, rows: u32) {
        self.slot_page = page(&self.device, rows);
        self.slots.uploaded.truncate(SLOT_TABLE_SLOTS);
        self.no_soft_clip = SoftClipTable::new(
            &self.device,
            &self.soft_clip_layout,
            1,
            &self.slot_buffer,
            &self.slot_page,
        )
        .bindings;
        self.soft_clip_table = None;
    }
}

impl WgpuRenderer {
    pub(super) fn trim_slot_tables(&mut self) {
        #[cfg(not(incular_d3d11))]
        if self.slot_page.width() > 1 {
            self.replace_slot_page(0);
        }
        // The uniform buffer survives pressure; keep its CPU mirror so a
        // later identity placement clears an old nonzero transform.
        let uploaded = self.slots.uploaded.to_vec();
        self.slots = SlotFrame {
            uploaded,
            ..SlotFrame::default()
        };
    }
}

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

/// One final draw matrix. All instances sharing a local coordinate
/// system use one entry. Keeping the product here (in f64) avoids both
/// vertex-shader matrix multiplies and drift at hard gradient stops.
#[derive(Clone, Copy)]
struct Placement {
    source: u32,
    world: Transform,
    guards: Guards,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Guards {
    /// Glyph masks and sharp ramps differ under pure translation.
    pub(super) pixel_phase: bool,
    /// Path meshes change level of detail above 2x device scale.
    pub(super) fill: Option<incular_painting::FillRule>,
}

/// The scene the renderer lowered last and what its slots allow.
#[derive(Default)]
pub(super) struct SlotFrame {
    /// Entries the last lowering placed draws with, by slot.
    pub(super) lowered: Vec<SlotEntry>,
    affines: Vec<Option<Transform>>,
    /// One entry per scene slot, then extra local coordinate systems.
    placements: Vec<Option<Placement>>,
    aliases: FastHashMap<(u32, [u64; 6]), usize>,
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
    /// Swept ranges are valid only while replaying the same immutable
    /// batches with the same animation endpoints and scissor.
    replay_revision: Option<SlotRevision>,
    replay_ranges: FastHashMap<usize, ([u32; 4], std::ops::Range<u32>)>,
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
        self.replay_revision = None;
        self.replay_ranges.clear();
        self.lowered.clear();
        self.affines.clear();
        self.placements.clear();
        self.aliases.clear();
        if let Some(table) = table {
            let slots = table.entries().len().min(SLOT_TABLE_SLOTS);
            self.affines.extend((0..slots as u32).map(|slot| {
                table
                    .affine(slot)
                    .map(|_| table.placement(slot, table.entry_at(slot, now)))
            }));
            self.placements.resize(slots, None);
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

    pub(super) fn affine(&self, slot: u32) -> bool {
        self.affines.get(slot as usize).is_some_and(Option::is_some)
    }

    pub(super) fn placement(&self, slot: u32) -> Transform {
        self.affines
            .get(slot as usize)
            .copied()
            .flatten()
            .unwrap_or_else(|| Transform::translation(self.entry(slot).offset))
    }

    /// Resolve a draw to a shared matrix. The scene slot itself holds
    /// the first coordinate system; aliases consume otherwise idle entries.
    pub(super) fn bind(&mut self, slot: u32, world: Transform, guards: Guards) -> u32 {
        if !self.affine(slot) {
            return slot;
        }
        let index = slot as usize;
        let matching = |p: &Placement| p.source == slot && p.world == world;
        let at = if self.placements[index].as_ref().is_none_or(matching) {
            index
        } else {
            let key = (slot, world.coefficients().map(f64::to_bits));
            if let Some(&at) = self.aliases.get(&key) {
                at
            } else if self.placements.len() < MAX_PLACEMENTS {
                let at = self.placements.len();
                self.aliases.insert(key, at);
                self.placements.push(None);
                at
            } else {
                // Never alias another draw when the physical table is full.
                self.note(slot, SlotReach::FIXED);
                return 0;
            }
        };
        let p = self.placements[at].get_or_insert(Placement {
            source: slot,
            world,
            guards,
        });
        p.guards.pixel_phase |= guards.pixel_phase;
        p.guards.fill = guards.fill.or(p.guards.fill);
        at as u32 | crate::render_plan::AFFINE_SLOT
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
        if entries != self.lowered.len()
            || table.is_some_and(|t| {
                self.affines
                    .iter()
                    .enumerate()
                    .any(|(i, a)| a.is_some() != t.affine(i as u32).is_some())
            })
        {
            return false;
        }
        self.begin_table(table, now);
        for slot in 0..self.placements.len() as u32 {
            let Some(gpu) = self.gpu_slot(table, slot, scale) else {
                return false;
            };
            self.next.push(gpu);
        }
        self.stamp_time(now);
        let revision = self.epoch.and_then(|_| table.map(SlotTable::revision));
        if revision != self.replay_revision {
            self.replay_revision = revision;
            self.replay_ranges.clear();
        }
        true
    }

    /// Prepares the table a full lowering at `now` needs. Slots whose
    /// draws cannot follow their animation hold where lowering placed them,
    /// so the next frame lowers them again.
    pub(super) fn prepare_lowered(&mut self, table: Option<&SlotTable>, scale: f32, now: Instant) {
        self.begin_table(table, now);
        for slot in 0..self.placements.len() as u32 {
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

    /// The indirect kernel uses the first uniform page and static
    /// translation only. Slot zero is identity even without a scene table.
    #[cfg(not(incular_d3d11))]
    pub(super) fn static_glyph_offset(&self, slot: u32) -> Option<[f32; 2]> {
        if slot == 0 {
            return Some([0.; 2]);
        }
        if slot as usize >= SLOT_TABLE_SLOTS {
            return None;
        }
        let [x, y, _, mode] = self.next.get(slot as usize)?.now;
        (mode == 0. && x.is_finite() && y.is_finite()).then_some([x, y])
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
        &mut self,
        instances: &[T],
        scissor: [u32; 4],
    ) -> std::ops::Range<u32> {
        // Each retained batch owns its nonempty instance Vec. Its storage
        // stays put until the next lowering, which clears the cache.
        let key = instances.as_ptr().addr();
        if self.replay_revision.is_some()
            && let Some((clip, range)) = self.replay_ranges.get(&key)
            && *clip == scissor
        {
            return range.clone();
        }
        let [x, y, width, height] = scissor.map(|value| value as f32);
        let reaches = |instance: &T| {
            // Recorded bounds cannot reject an affine draw: scale can
            // bring even a distant corner into the current scissor.
            if instance.slot() & crate::render_plan::AFFINE_SLOT != 0 {
                return true;
            }
            let Some(slot) = self.next.get(instance.slot() as usize) else {
                return true;
            };
            if slot.now[3] != 0. && self.replay_revision.is_none() {
                return true;
            }
            let Some(bounds @ [left, top, right, bottom]) = instance.device_bounds() else {
                return true;
            };
            if !bounds.iter().all(|value| value.is_finite()) {
                return true;
            }
            let [dx, dy] = [slot.now[0], slot.now[1]];
            if slot.now[3] != 0. {
                // A linear move and a cubic whose control ordinates stay
                // in [0, 1] cannot overshoot. Test the entire swept box,
                // including motion that crosses the clip between endpoints.
                let [ex, ey, _, curve] = slot.end;
                if slot.now[3] != 1.
                    || (curve != 0.
                        && (!(0.0..=1.0).contains(&slot.curve[1])
                            || !(0.0..=1.0).contains(&slot.curve[3])))
                    || ![dx, dy, ex, ey].iter().all(|value| value.is_finite())
                {
                    return true;
                }
                return left + dx.min(ex) < x + width + REACH_MARGIN
                    && right + dx.max(ex) > x - REACH_MARGIN
                    && top + dy.min(ey) < y + height + REACH_MARGIN
                    && bottom + dy.max(ey) > y - REACH_MARGIN;
            }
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
        let range = start as u32..end as u32;
        if self.replay_revision.is_some() && range.len() < instances.len() {
            self.replay_ranges.insert(key, (scissor, range.clone()));
        }
        range
    }

    /// A backdrop sees the shader's placement, not just the slot number
    /// in a retained instance. Animations also read the clock in slot zero.
    pub(super) fn hash_placement(&self, slot: u32, hash: &mut impl std::hash::Hasher) {
        if let Some(entry) = self
            .next
            .get((slot & !crate::render_plan::AFFINE_SLOT) as usize)
        {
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
        let placement = self.placements[slot as usize];
        let slot = placement.map_or(slot, |p| p.source);
        let index = slot as usize;
        let (then, reach) = (self.lowered[index], self.reach[index]);
        let animation = table.and_then(|table| table.animation(slot));
        let entry = match (animation, self.epoch) {
            // Every animation ended: the slot rests at its end.
            (Some(animation), None) => animation.end,
            _ => table.map_or(SlotEntry::IDENTITY, |table| table.entry(slot)),
        };
        if let Some(recorded) = self.affines[index]
            && table?.placement(slot, entry) != recorded
            && (animation.zip(self.epoch).is_none()
                || table?.placement(slot, entry).coefficients()[..4]
                    != recorded.coefficients()[..4])
        {
            if reach.moves != SlotMoves::Any {
                return None;
            }
            let Some(p) = placement else {
                return Some(GpuSlot::default());
            };
            let current = table?.placement(slot, entry);
            let world = current.then(self.placement(slot).inverse()?).then(p.world);
            if p.guards.pixel_phase && p.world.is_translation() != world.is_translation() {
                return None;
            }
            if let Some(rule) = p.guards.fill {
                let kind = |transform| {
                    crate::render_plan::fill_mesh_kind(rule, PathPlacement { transform, scale })
                };
                if kind(world) != kind(p.world) {
                    return None;
                }
            }
            let (affine, translation) = physical_affine(world, scale);
            let [a, b, c, d] = affine;
            let det = a * d - b * c;
            if !translation.iter().all(|v| v.is_finite()) || !det.is_finite() || det.abs() <= 1e-12
            {
                return None;
            }
            let mut matrix = GpuSlot {
                now: [
                    translation[0],
                    translation[1],
                    if world.is_translation() { 1. } else { 3. },
                    2.,
                ],
                end: affine,
                ..GpuSlot::default()
            };
            // Compose a nested translation animation without baking its
            // current sample into a fresh instance stream every frame.
            if let Some((animation, epoch)) = animation.zip(self.epoch) {
                let (curve, control) = encode_curve(animation.timing.curve);
                let delta = animation.end.offset - entry.offset;
                matrix.now[3] = 3. + curve;
                matrix.timing = [
                    seconds_since(epoch, animation.timing.start),
                    animation.timing.duration.as_secs_f32(),
                    translation[0] + delta.x * scale,
                    translation[1] + delta.y * scale,
                ];
                matrix.curve = control;
            }
            return Some(matrix);
        }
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
        let (curve, control) = encode_curve(animation.timing.curve);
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
        #[cfg(not(incular_d3d11))] page: &wgpu::Texture,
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
            // Leave intervening unchanged matrices resident.
            let mut written = 0;
            let mut first = 0;
            while first < table.len() {
                if uploaded[first] == table[first] {
                    first += 1;
                    continue;
                }
                let mut end = first + 1;
                let boundary = table.len().min((first / 256 + 1) * 256);
                while end < boundary && uploaded[end] != table[end] {
                    end += 1;
                }
                uploaded[first..end].copy_from_slice(&table[first..end]);
                let bytes = bytemuck::cast_slice(&table[first..end]);
                if first < SLOT_TABLE_SLOTS {
                    uploads.write(queue, buffer, (first * size_of::<GpuSlot>()) as u64, bytes);
                } else {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: page,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: ((first % 256) * 4) as u32,
                                y: (first / 256 - 1) as u32,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        bytes,
                        wgpu::TexelCopyBufferLayout::default(),
                        wgpu::Extent3d {
                            width: ((end - first) * 4) as u32,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                written += bytes.len() as u64;
                first = end;
            }
            written
        }
    }
}

impl WgpuRenderer {
    pub(super) fn placed_draw(
        &mut self,
        reach: SlotReach,
        world: Transform,
        guards: Guards,
    ) -> u32 {
        let slot = self.slot_draw(reach);
        self.slots.bind(slot, world, guards)
    }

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
            | PaintCommand::PushCanvasFilterLayer { .. }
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
        self.draw_slot()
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
        self.draw_slot()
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

fn encode_curve(curve: SlotCurve) -> (f32, [f32; 4]) {
    match curve {
        SlotCurve::Linear => (0., [0.; 4]),
        SlotCurve::Cubic { x1, y1, x2, y2 } => (1., [x1, y1, x2, y2]),
    }
}
