//! Slot promotion, recording and publication for [`LayerTree`].
//!
//! A transform layer whose transform changes, or an
//! opacity layer whose alpha changes within (0, 1), is promoted to a slot.
//! The next flatten records it: its content is bracketed by
//! [`PaintCommand::PushSlot`]. Translations use [`SLOT_OVERSCAN`]; general
//! affines keep all materialized pictures. Later updates only move
//! the slot's entry in the published [`SlotTable`], so [`LayerTree::flatten`]
//! hands out the same commands and the same revision.
//!
//! An update falls back to a full flatten whenever the recorded scene could
//! no longer describe the result: the placement became singular, an
//! alpha reached zero or one, the content moved past the overscan, or the
//! slot sits inside a layer that isolates its subtree into a texture (whose
//! cached pixels would go stale).

use super::*;
use crate::slots::{SlotAnimation, SlotEntry, SlotKind, SlotTable, SlotTiming};
use incular_core::time::Instant;

/// Fraction of the active clip's extent, per axis, by which flatten grows
/// that clip before culling a slot's content. The content may move this
/// far before something culled could become visible.
const SLOT_OVERSCAN: f32 = 0.5;

/// Structural flattens a slot may sit through without an update before it
/// is demoted back to an ordinary layer.
const SLOT_IDLE_FLATTENS: u8 = 2;

/// Entries a scene's table holds at most, slot zero included: what renderers
/// keep in one uniform block. Further layers record as ordinary layers.
const SLOT_TABLE_LIMIT: usize = 256;

/// The value the published scene recorded for a slot.
#[derive(Clone, Copy, Debug)]
enum Recorded {
    Transform(Transform),
    Alpha(f32),
}

#[derive(Debug)]
pub(super) struct SlotState {
    kind: SlotKind,
    affine: bool,
    /// Index in the published table, or zero while the published scene does
    /// not record this slot.
    index: u32,
    updates: u32,
    /// Updates since the layer became a candidate. A layer is recorded as
    /// a slot once it moved twice: a single move stays an ordinary change.
    moves: u32,
    /// Consecutive structural flattens the slot sat through unchanged.
    idle: u8,
    /// The recorded content depends on fixed world bounds, for example an
    /// isolated texture or a picture culled after coordinate overflow.
    pinned: bool,
    published: bool,
    /// Initial layout placements make candidates but do not need geometry.
    active: Option<std::num::NonZeroUsize>,
}

#[derive(Debug)]
struct ActiveSlot {
    recorded: Recorded,
    parent_world: Transform,
    clip: Option<Rect>,
    animation: Option<(Recorded, SlotTiming)>,
}

impl Default for ActiveSlot {
    fn default() -> Self {
        Self {
            recorded: Recorded::Alpha(1.),
            parent_world: Transform::IDENTITY,
            clip: None,
            animation: None,
        }
    }
}

// A detail index belongs to exactly one generation-keyed state. Removing
// that state puts its index on the free list before a later promotion.
#[derive(Debug, Default)]
struct ActiveSlots {
    items: Vec<ActiveSlot>,
    spare: Vec<std::num::NonZeroUsize>,
}
impl ActiveSlots {
    fn get(&self, index: std::num::NonZeroUsize) -> &ActiveSlot {
        &self.items[index.get() - 1]
    }

    fn get_mut(&mut self, index: std::num::NonZeroUsize) -> &mut ActiveSlot {
        &mut self.items[index.get() - 1]
    }

    fn ensure(&mut self, index: &mut Option<std::num::NonZeroUsize>) -> &mut ActiveSlot {
        let index = *index.get_or_insert_with(|| {
            if let Some(index) = self.spare.pop() {
                *self.get_mut(index) = ActiveSlot::default();
                return index;
            }
            self.items.push(ActiveSlot::default());
            std::num::NonZeroUsize::new(self.items.len()).expect("just appended")
        });
        self.get_mut(index)
    }

    fn release(&mut self, index: Option<std::num::NonZeroUsize>) {
        if let Some(index) = index {
            self.spare.push(index);
            // Explicit animations can queue more details than a frame can
            // publish. Keep the normal-sized reusable pool, not a fully
            // retired spike larger than the table limit.
            if self.spare.len() == self.items.len() && self.items.capacity() > SLOT_TABLE_LIMIT {
                *self = Self::default();
            }
        }
    }
}

/// One slot of the published scene.
#[derive(Clone, Copy, Debug)]
struct SlotRecord {
    /// `None` only for slot zero, the scene outside every slot.
    layer: Option<LayerId>,
    parent: u32,
    /// How far, in world units, this slot's content may move relative to
    /// slot `.1` (zero: the scene) before culling goes stale. `None` when no
    /// clip culled the content.
    margin: Option<(Size, u32)>,
}

/// Slot bookkeeping of one [`LayerTree`].
#[derive(Debug, Default)]
pub(super) struct Slots {
    states: FastHashMap<LayerId, SlotState>,
    active: ActiveSlots,
    /// Slots of the published scene by index; index zero is unused.
    records: Vec<SlotRecord>,
    /// Entries of the published table, parallel to `records`.
    entries: Vec<SlotEntry>,
    affines: Vec<Option<Transform>>,
    /// Animations of the published table, parallel to `records`.
    animations: Vec<Option<SlotAnimation>>,
    /// Earliest possible end of a running animation. Retargeting can
    /// leave an earlier deadline here, causing one extra full refresh.
    next_expiry: Option<Instant>,
    /// Whether `entries` changed since the table was last published.
    dirty: bool,
    /// The published table, shared by every list handed out for it.
    table: Option<Arc<SlotTable>>,
    /// The preceding frame's table, reusable once readers release it.
    spare_table: Option<Arc<SlotTable>>,
    /// Flattened pictures inside a slot, as recorded.
    pictures: Vec<SlotPicture>,
    /// Only affine pictures need their original axes. Keep ordinary
    /// scrolling lists free of per-picture matrices.
    worlds: Vec<Transform>,
    previous_worlds: Vec<Transform>,
    /// `pictures` of the scene the structural flatten in progress replaces,
    /// which spans copied from it record again.
    previous_pictures: Vec<SlotPicture>,
    /// Flatten walk: every context the walk entered, by number; zero is
    /// [`SlotContext::NONE`]. Spans name the context they start in by its
    /// number, which stays small and cheap to copy.
    contexts: Vec<SlotContext>,
    /// `contexts` of the scene the structural flatten in progress replaces.
    previous_contexts: Vec<SlotContext>,
    /// Flatten walk: the number of the context the walk is in.
    context: u32,
    /// Flatten walk: slots begun so far. A span whose walk began one is
    /// never copied: the commands name the slot by its table index.
    begun: u32,
    /// Flatten walk: layers noted so far that isolate into a texture.
    isolating: u32,
    /// Every picture placement the last structural flatten recorded,
    /// including slot content only the overscan reached.
    recorded_pictures: Vec<FlattenedPicture>,
    /// Flatten walk: the innermost slot being recorded.
    current: u32,
    /// Flatten walk: the slot the active clip moves with.
    clip_slot: u32,
    /// Flatten walk: the overscan already applied to the active clip.
    overscan: Option<Overscan>,
    /// Flatten walk: a clip narrowed a grown clip, so content below it is
    /// bounded by two clips that move apart. Slots below record nothing.
    /// Holds the narrowed clip without growth, which pictures report.
    blocked: Option<Option<Rect>>,
    /// Flatten walk: content of the slots being recorded holds a layer
    /// that isolates into a texture.
    isolated: bool,
}

/// Growth applied to the active clip for culling a slot's content.
#[derive(Clone, Copy, Debug)]
struct Overscan {
    grow: Size,
    /// The slot the clip moves with.
    relative: u32,
    /// The clip before it grew, which pictures still report.
    clip: Rect,
}

/// A flattened picture inside a slot: its index in the recorded
/// placements, its slot, and the slot its reported clip moves with.
#[derive(Clone, Copy, Debug)]
struct SlotPicture {
    world: usize,
    index: usize,
    slot: u32,
    clip_slot: u32,
}

/// What a span's output depends on in the slot walk state where it starts:
/// the clip its pictures report, whether they move with a slot, and which
/// slot their reported clip moves with. A span is only copied into the
/// same context.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SlotContext {
    in_slot: bool,
    affine: bool,
    /// The reported clip moves with the innermost slot itself.
    own_clip: bool,
    overscan: Option<(Rect, Size)>,
    blocked: Option<Option<Rect>>,
}

impl SlotContext {
    /// The context outside every slot: context number zero.
    const NONE: Self = Self {
        in_slot: false,
        affine: false,
        own_clip: true,
        overscan: None,
        blocked: None,
    };
}

/// Walk state saved around a subtree that changes it.
#[derive(Clone, Copy)]
pub(super) struct SlotWalk {
    context: u32,
    current: u32,
    clip_slot: u32,
    overscan: Option<Overscan>,
    blocked: Option<Option<Rect>>,
    isolated: bool,
}

impl Slots {
    /// Whether the scene has any slot, recorded or promoted.
    pub(super) fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    pub(super) fn affine_candidate(&self, id: LayerId) -> bool {
        self.states.get(&id).is_some_and(|s| s.affine && !s.pinned)
    }

    pub(super) fn is_slot(&self, id: LayerId) -> bool {
        self.states.contains_key(&id)
    }

    pub(super) fn remove(&mut self, id: LayerId) {
        if let Some(state) = self.states.remove(&id) {
            self.active.release(state.active);
        }
    }

    pub(super) fn walk(&self) -> SlotWalk {
        SlotWalk {
            context: self.context,
            current: self.current,
            clip_slot: self.clip_slot,
            overscan: self.overscan,
            blocked: self.blocked,
            isolated: self.isolated,
        }
    }

    /// Ends a subtree the walk saved state around. Isolation seen below
    /// stays noted for the slots that enclose it.
    pub(super) fn restore(&mut self, walk: SlotWalk) {
        self.isolated |= walk.isolated;
        self.context = walk.context;
        self.current = walk.current;
        self.clip_slot = walk.clip_slot;
        self.overscan = walk.overscan;
        self.blocked = walk.blocked;
    }

    /// Notes a layer the walk is about to record inside the current slots.
    pub(super) fn note_layer(&mut self, kind: &LayerKind) {
        if fixes_placement(
            kind,
            self.affines
                .get(self.current as usize)
                .is_some_and(Option::is_some),
        ) {
            self.note_fixed_content();
        }
    }

    /// An enclosing slot cannot move this recording to a new world position.
    pub(super) fn note_fixed_content(&mut self) {
        self.isolating = self.isolating.wrapping_add(1);
        if self.current != 0 {
            self.isolated = true;
        }
    }

    /// Slots begun and isolating layers noted so far in the walk, for
    /// [`Self::copyable`].
    pub(super) const fn marks(&self) -> (u32, u32) {
        (self.begun, self.isolating)
    }

    /// Whether a span whose walk started at `marks` can be copied: it began
    /// no slot. Also returns whether it noted an isolating layer.
    pub(super) const fn copyable(&self, marks: (u32, u32)) -> (bool, bool) {
        (self.begun == marks.0, self.isolating != marks.1)
    }

    /// The number of the context the walk is in, for keying spans.
    pub(super) fn context(&self) -> u32 {
        if self.is_empty() { 0 } else { self.context }
    }

    /// Whether context `previous` of the scene being replaced is context
    /// `current` of the walk.
    #[inline]
    pub(super) fn same_context(&self, previous: u32, current: u32) -> bool {
        let lookup = |contexts: &[SlotContext], context: u32| {
            if context == 0 {
                Some(SlotContext::NONE)
            } else {
                contexts.get(context as usize).copied()
            }
        };
        (previous == 0 && current == 0)
            || lookup(&self.previous_contexts, previous)
                .is_some_and(|previous| lookup(&self.contexts, current) == Some(previous))
    }

    /// Notes that the walk state a context describes changed.
    fn enter_context(&mut self) {
        let context = SlotContext {
            in_slot: self.current != 0,
            affine: self
                .affines
                .get(self.current as usize)
                .is_some_and(Option::is_some),
            own_clip: self.clip_slot_reported() == self.current,
            overscan: self.overscan.map(|overscan| (overscan.clip, overscan.grow)),
            blocked: self.blocked,
        };
        self.context = if context == SlotContext::NONE {
            0
        } else {
            self.contexts.push(context);
            u32::try_from(self.contexts.len() - 1).unwrap_or(u32::MAX)
        };
    }

    /// The slot the clip a picture reports moves with.
    fn clip_slot_reported(&self) -> u32 {
        self.overscan
            .map_or(self.clip_slot, |overscan| overscan.relative)
    }

    /// Records again what the last structural flatten noted for its
    /// placements `previous` when they are copied to `start`, in the
    /// context the span holding them was recorded in. Isolation they noted
    /// (`isolates`) is noted again.
    #[inline(never)]
    pub(super) fn copy_pictures(
        &mut self,
        previous: std::ops::Range<usize>,
        start: usize,
        isolates: bool,
    ) {
        if isolates {
            self.note_fixed_content();
        }
        if self.current == 0 {
            return;
        }
        let first = self
            .previous_pictures
            .partition_point(|picture| picture.index < previous.start);
        let (slot, base) = (self.current, self.clip_slot_reported());
        for picture in &self.previous_pictures[first..] {
            if picture.index >= previous.end {
                break;
            }
            // Inside the span the reported clip either moved with the slot
            // already when the span began, or a clip inside narrowed it
            // and made it move with the slot.
            self.pictures.push(SlotPicture {
                world: if self.affines[slot as usize].is_some() {
                    self.worlds.push(self.previous_worlds[picture.world]);
                    self.worlds.len() - 1
                } else {
                    0
                },
                index: start + (picture.index - previous.start),
                slot,
                clip_slot: if picture.clip_slot == picture.slot {
                    slot
                } else {
                    base
                },
            });
        }
    }

    /// Ends the slot of `id` that [`LayerTree::begin_slot`] started after
    /// the walk was saved as `walk`.
    pub(super) fn end_slot(&mut self, id: LayerId, walk: SlotWalk) {
        if self.isolated
            && let Some(state) = self.states.get_mut(&id)
        {
            state.pinned = true;
            // Pinned content never moves through the table; isolated
            // passes may also have dropped its placements.
            let slot = state.index;
            self.pictures.retain(|picture| picture.slot != slot);
        }
        self.restore(walk);
    }

    /// A clip layer narrowed the active clip: the new clip moves with the
    /// slot being recorded and is not grown yet.
    /// `shape` bounds the new clip in world space.
    pub(super) fn narrow_clip(&mut self, clip: Option<Rect>, shape: Rect) {
        if self.overscan.is_some() || self.blocked.is_some() {
            let reported = self.reported_clip(clip);
            self.blocked = Some(reported.and_then(|reported| reported.intersection(shape)));
        }
        self.clip_slot = self.current;
        self.overscan = None;
        self.enter_context();
    }

    /// The clip a picture culled against `clip` reports: the active clip
    /// before any overscan grew it.
    pub(super) fn reported_clip(&self, clip: Option<Rect>) -> Option<Rect> {
        match (self.overscan, self.blocked) {
            (Some(overscan), _) => Some(overscan.clip),
            (None, Some(reported)) => reported,
            (None, None) => clip,
        }
    }

    /// Notes a flattened picture so a table-only update can move its
    /// reported placement with its slot.
    pub(super) fn note_picture(&mut self, index: usize, world: Transform) {
        if self.current != 0 {
            self.pictures.push(SlotPicture {
                index,
                world: if self.affines[self.current as usize].is_some() {
                    self.worlds.push(world);
                    self.worlds.len() - 1
                } else {
                    0
                },
                slot: self.current,
                clip_slot: self.clip_slot_reported(),
            });
        }
    }

    /// The placements the last structural flatten recorded.
    pub(super) fn recorded_pictures_mut(&mut self) -> &mut Vec<FlattenedPicture> {
        &mut self.recorded_pictures
    }

    /// Whether an update moved a slot since the table was last published.
    pub(super) const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The published table, current with every update.
    pub(super) fn table(&mut self) -> Option<Arc<SlotTable>> {
        if self.states.is_empty() || self.entries.len() <= 1 {
            self.dirty = false;
            self.table = None;
            self.spare_table = None;
            return None;
        }
        if self.dirty {
            self.dirty = false;
            let animations = if self.animations.iter().any(Option::is_some) {
                self.animations.as_slice()
            } else {
                &[]
            };
            let affines = if self.affines.iter().any(Option::is_some) {
                self.affines.as_slice()
            } else {
                &[]
            };
            // Edits can cancel before publication. Preserve the revision
            // so a renderer can skip presenting an identical scene.
            if !self
                .table
                .as_ref()
                .is_some_and(|table| table.matches(&self.entries, affines, animations))
            {
                let mut next = self.spare_table.take();
                if let Some(spare) = next.as_mut().and_then(Arc::get_mut) {
                    spare.replace(&self.entries, affines, animations);
                } else {
                    next = Some(Arc::new(SlotTable::new(
                        self.entries.clone(),
                        affines.to_vec(),
                        animations.to_vec(),
                    )));
                }
                self.spare_table = std::mem::replace(&mut self.table, next);
            }
        }
        self.table.clone()
    }
}

/// Whether `transform` differs from `recorded` by a translation alone.
fn same_linear(transform: Transform, recorded: Transform) -> bool {
    let [a, b, c, d, _, _] = transform.coefficients();
    let [ra, rb, rc, rd, _, _] = recorded.coefficients();
    a == ra && b == rb && c == rc && d == rd
}

/// Whether a transform places content where a slot can move it: drawable,
/// with a translation that survives conversion to world coordinates.
fn movable(transform: Transform) -> bool {
    let offset = transform.translation_offset();
    transform.has_drawable_area() && offset.x.is_finite() && offset.y.is_finite()
}

/// Whether `kind` renders its subtree into a texture of its own, placed
/// by world bounds or cached pixels that moving the subtree would stale.
fn isolates(kind: &LayerKind) -> bool {
    match kind {
        LayerKind::Transform { sampling, .. } => sampling.is_some(),
        LayerKind::Opacity { alpha } => *alpha < 1.,
        LayerKind::ClipRect { coverage, .. }
        | LayerKind::ClipRRect { coverage, .. }
        | LayerKind::ClipOval { coverage, .. }
        | LayerKind::ClipRSuperellipse { coverage, .. }
        | LayerKind::ClipPath { coverage, .. } => *coverage == ClipCoverage::AntiAliasWithSaveLayer,
        LayerKind::Picture { .. }
        | LayerKind::ImageOpacity { .. }
        | LayerKind::AnnotatedRegion { .. }
        | LayerKind::Leader { .. } => false,
        _ => true,
    }
}

pub(super) fn fixes_placement(kind: &LayerKind, affine: bool) -> bool {
    isolates(kind)
        || (affine
            && matches!(
                kind,
                LayerKind::ClipRect { .. }
                    | LayerKind::ClipRRect { .. }
                    | LayerKind::ClipOval { .. }
                    | LayerKind::ClipRSuperellipse { .. }
                    | LayerKind::ClipPath { .. }
            ))
}

/// An alpha a slot can carry: the renderer isolates the group at any value
/// strictly between zero and one, and only there.
fn fractional(alpha: f32) -> bool {
    !opacity_is_transparent(alpha) && alpha < 1.
}

impl LayerTree {
    /// Called after a transform layer's transform changed from `previous`.
    /// Returns whether the published scene still describes it, with only
    /// its slot moved; otherwise the caller marks the scene dirty.
    pub(super) fn slot_transform_changed(&mut self, id: LayerId, previous: Transform) -> bool {
        let Some(LayerKind::Transform {
            transform,
            sampling: None,
        }) = self.layers.get(id.0).map(|layer| &layer.kind)
        else {
            return false;
        };
        if !movable(*transform) || !movable(previous) {
            return false;
        }
        let changed = !same_linear(*transform, previous);
        let promote = changed && !self.slots.states.get(&id).is_some_and(|state| state.affine);
        let reused = self.slot_changed(id, SlotKind::Translation, None);
        if promote {
            // One new recording: affine slots must not inherit the visibility
            // assumptions of a fixed-size, translation-only scroll window.
            let state = self.slots.states.get_mut(&id).expect("candidate");
            state.affine = true;
            state.moves = state.moves.max(2);
        }
        reused && !promote
    }

    /// Called after an opacity layer's alpha changed from `previous`.
    pub(super) fn slot_opacity_changed(&mut self, id: LayerId, previous: f32) -> bool {
        let Some(LayerKind::Opacity { alpha }) = self.layers.get(id.0).map(|layer| &layer.kind)
        else {
            return false;
        };
        if !fractional(*alpha) || !fractional(previous) {
            return false;
        }
        self.slot_changed(id, SlotKind::Opacity, None)
    }

    /// Notes an update of `id`'s slot. `animation` is the animation the
    /// update starts, if any; an ordinary update ends a running one.
    fn slot_changed(
        &mut self,
        id: LayerId,
        kind: SlotKind,
        animation: Option<(Recorded, SlotTiming)>,
    ) -> bool {
        let state = self.slots.states.entry(id).or_insert(SlotState {
            kind,
            affine: false,
            index: 0,
            updates: 0,
            idle: 0,
            pinned: false,
            moves: 0,
            published: false,
            active: None,
        });
        state.updates += 1;
        state.moves = state.moves.saturating_add(1);
        if animation.is_some() {
            // An animation is worth a slot from its first frame.
            state.moves = state.moves.max(2);
        }
        if animation.is_some() {
            self.slots.active.ensure(&mut state.active).animation = animation;
        } else if let Some(index) = state.active {
            self.slots.active.get_mut(index).animation = None;
        }
        if state.index == 0
            || state.pinned
            || self.scene_dirty
            || self.leader_layers != 0
            || self.follower_layers != 0
        {
            // Promoted now, or the scene is recorded again anyway.
            return false;
        }
        let index = state.index as usize;
        self.refresh_slot_entries(Some(index))
    }

    /// What `id` shows at `now`: its own value, or where its running
    /// animation has it. A new animation starts from there.
    fn slot_value_at(&self, id: LayerId, value: Recorded, now: Instant) -> Recorded {
        let Some((from, timing)) = self
            .slots
            .states
            .get(&id)
            .and_then(|state| state.active)
            .and_then(|index| self.slots.active.get(index).animation)
        else {
            return value;
        };
        let progress = timing.progress(now);
        match (from, value) {
            (Recorded::Transform(from), Recorded::Transform(to)) => {
                let [a, b, c, d, from_x, from_y] = from.coefficients();
                let [.., to_x, to_y] = to.coefficients();
                let progress = f64::from(progress);
                Recorded::Transform(Transform::from_coefficients([
                    a,
                    b,
                    c,
                    d,
                    from_x + (to_x - from_x) * progress,
                    from_y + (to_y - from_y) * progress,
                ]))
            }
            (Recorded::Alpha(from), Recorded::Alpha(to)) => {
                Recorded::Alpha(from + (to - from) * progress)
            }
            _ => value,
        }
    }

    /// Animates transform layer `id` from what it shows now to `transform`
    /// over `timing`, without recording the scene again: the renderer moves
    /// the layer's content itself. A running animation of the layer is
    /// retargeted from where it has the layer at `timing.start`.
    ///
    /// The layer takes `transform` at once, so everything that reads the
    /// tree (hit testing, a later recording) sees where the animation ends.
    /// Use this for motion only paint needs to see.
    ///
    /// Returns false, changing nothing, when `transform` differs from the
    /// current transform by more than a translation, either places nothing,
    /// the layer resamples its subtree, or a recording cannot carry the
    /// animation (the layer sits inside one that isolates its subtree, or
    /// the slot table is full); animate those frame by frame. The layer still
    /// jumps to `transform` when its content holds a layer that isolates
    /// its subtree, or the move outgrows the overscan of a clip that culls it.
    pub fn animate_transform(
        &mut self,
        id: LayerId,
        transform: Transform,
        timing: SlotTiming,
    ) -> bool {
        let Some(LayerKind::Transform {
            transform: current,
            sampling: None,
        }) = self.layers.get(id.0).map(|layer| &layer.kind)
        else {
            return false;
        };
        let current = *current;
        if !same_linear(transform, current)
            || !movable(transform)
            || !movable(current)
            || !self.slot_can_carry(id)
        {
            return false;
        }
        let from = self.slot_value_at(id, Recorded::Transform(current), timing.start);
        let layer = self.layers.get_mut(id.0).expect("checked layer");
        if let LayerKind::Transform {
            transform: target, ..
        } = &mut layer.kind
        {
            *target = transform;
        }
        layer.generation = next_generation(&mut self.next_generation);
        // A slot carries the change to the scene, but the layer changed.
        self.note_change(id);
        self.annotations_dirty = true;
        if !self.slot_changed(id, SlotKind::Translation, Some((from, timing))) {
            self.scene_dirty = true;
        }
        self.diagnostics.transform_updates += 1;
        self.reset_cull_bounds(id);
        true
    }

    /// Animates opacity layer `id` from what it shows now to `alpha` over
    /// `timing`, without recording the scene again: the renderer fades the
    /// group itself. A running animation of the layer is retargeted from
    /// where it has the layer at `timing.start`.
    ///
    /// The layer takes `alpha` at once. Returns false, changing nothing,
    /// unless both alphas lie strictly between zero and one, where the
    /// group is composited either way, and a recording can carry the
    /// animation, as for [`Self::animate_transform`]; animate other fades
    /// frame by frame.
    pub fn animate_opacity(&mut self, id: LayerId, alpha: f32, timing: SlotTiming) -> bool {
        let Some(LayerKind::Opacity { alpha: current }) =
            self.layers.get(id.0).map(|layer| &layer.kind)
        else {
            return false;
        };
        let (current, alpha) = (*current, normalize_opacity(alpha));
        if !fractional(current) || !fractional(alpha) || !self.slot_can_carry(id) {
            return false;
        }
        let from = self.slot_value_at(id, Recorded::Alpha(current), timing.start);
        if let Some(LayerKind::Opacity { alpha: target }) =
            self.layers.get_mut(id.0).map(|layer| &mut layer.kind)
        {
            *target = alpha;
        }
        // A slot carries the change to the scene, but the layer changed.
        self.note_change(id);
        if !self.slot_changed(id, SlotKind::Opacity, Some((from, timing))) {
            self.scene_dirty = true;
        }
        self.diagnostics.opacity_updates += 1;
        true
    }

    /// When the last running slot animation ends, if one runs. Frames
    /// drawn before then show the scene in motion.
    #[must_use]
    pub fn slot_animations_end(&self) -> Option<Instant> {
        if !self.slots.dirty {
            return self
                .slots
                .table
                .as_ref()
                .and_then(|table| table.animations_end());
        }
        // A caller can query a retargeted animation before flatten publishes it.
        self.slots
            .animations
            .iter()
            .flatten()
            .map(|animation| animation.timing.end())
            .max()
    }

    /// Refreshes the changed slot and its descendants, or the whole table
    /// after recording or animation expiry. Returns false when a slot cannot be
    /// described by the published scene. A slot animation the scene cannot
    /// carry, or that ended, is dropped: the slot shows its end value.
    fn refresh_slot_entries(&mut self, changed: Option<usize>) -> bool {
        let now = Instant::now();
        let first = if let Some(index) = changed
            && self.slots.next_expiry.is_none_or(|end| end > now)
        {
            index
        } else {
            self.slots.next_expiry = None;
            0
        };
        // Recording visits parents before their descendants in depth-first
        // order. The first parent outside this range starts another subtree.
        for (index, record) in self.slots.records.iter().enumerate().skip(first.max(1)) {
            if index != first && (record.parent as usize) < first {
                break;
            }
            let Some((layer, state)) = record
                .layer
                .and_then(|layer| Some((layer, self.slots.states.get(&layer)?)))
                .filter(|(_, state)| !state.pinned)
            else {
                return false;
            };
            let Some(active_index) = state.active else {
                return false;
            };
            let active = self.slots.active.get(active_index);
            let kind = self.layers.get(layer.0).map(|layer| &layer.kind);
            let current = match kind {
                Some(LayerKind::Transform {
                    transform,
                    sampling: None,
                }) => Recorded::Transform(*transform),
                Some(LayerKind::Opacity { alpha }) => Recorded::Alpha(*alpha),
                _ => return false,
            };
            let parent = record.parent as usize;
            let parent_affine = self.slots.affines[parent]
                .unwrap_or_else(|| Transform::translation(self.slots.entries[parent].offset));
            let [a, b, c, d, ..] = parent_affine.coefficients();
            let parent_linear = Transform::from_coefficients([a, b, c, d, 0., 0.]);
            let change = |value| {
                if self.slots.affines[index].is_some() {
                    let (Recorded::Transform(recorded), Recorded::Transform(next)) =
                        (active.recorded, value)
                    else {
                        return None;
                    };
                    let base = active.parent_world.then(recorded);
                    let world = active.parent_world.then(next);
                    let local = if base == world {
                        Transform::IDENTITY
                    } else {
                        world.then(base.inverse()?)
                    };
                    let delta = parent_affine.then(local);
                    let offset = parent_linear.then(local).translation_offset();
                    movable(delta).then_some(((offset, 1.), Some(delta)))
                } else {
                    Some((local_change(active, value)?, None))
                }
            };
            let Some((end, affine)) = change(current) else {
                return false;
            };
            let own = active
                .animation
                .filter(|(_, timing)| timing.end() > now)
                .and_then(|(from, timing)| Some((change(from)?.0, timing)));
            let parent = self.slots.entries[record.parent as usize];
            let inherited = self.slots.animations[record.parent as usize];
            let mut slot = compose(parent, inherited, end, own);
            if !record_fits(&self.slots, record, slot) && own.is_some() {
                // The animation would bring culled content into view.
                slot = compose(parent, inherited, end, None);
            }
            if !record_fits(&self.slots, record, slot) {
                return false;
            }
            if let Some((_, timing)) = own {
                let end = timing.end();
                self.slots.next_expiry =
                    Some(self.slots.next_expiry.map_or(end, |old| old.min(end)));
            } else if active.animation.is_some() {
                self.slots.active.get_mut(active_index).animation = None;
            }
            self.slots.affines[index] = affine.map(|delta| {
                if slot.1.is_none() {
                    return delta;
                }
                let [a, b, c, d, ..] = delta.coefficients();
                Transform::from_coefficients([
                    a,
                    b,
                    c,
                    d,
                    f64::from(slot.0.offset.x),
                    f64::from(slot.0.offset.y),
                ])
            });
            self.slots.entries[index] = slot.0;
            self.slots.animations[index] = slot.1;
        }
        self.slots.dirty = true;
        true
    }

    /// Whether the next recording can carry an animation of `id`: it may
    /// become a slot there, and the table has room for it.
    fn slot_can_carry(&self, id: LayerId) -> bool {
        let recorded = self
            .slots
            .states
            .get(&id)
            .is_some_and(|state| state.index != 0);
        (recorded || self.slots.records.len() < SLOT_TABLE_LIMIT) && self.slot_can_record(id)
    }

    /// Whether `id` sits where moving or fading it in place is exact: no
    /// ancestor isolates its subtree into a texture, no surface partition
    /// lifts part of it elsewhere, and the walk is not recording a
    /// projected or rasterized subtree.
    fn slot_can_record(&self, id: LayerId) -> bool {
        if self.recording_layer_image
            || self.raster_to_world.is_some()
            || self.leader_layers != 0
            || self.follower_layers != 0
        {
            return false;
        }
        let mut ancestor = self.layers.get(id.0).and_then(|layer| layer.parent);
        let mut depth = 0;
        while let Some(current) = ancestor {
            let Some(layer) = self.layers.get(current.0) else {
                break;
            };
            depth += 1;
            if depth > self.layers.len() || layer.surface_partition.is_some() {
                return false;
            }
            if isolates(&layer.kind) {
                return false;
            }
            ancestor = layer.parent;
        }
        // A partition below the slot would be lifted out of its markers.
        !self.partitioned.iter().any(|&partition| {
            let mut ancestor = self.layers.get(partition.0).map(|_| partition);
            let mut depth = 0;
            while let Some(current) = ancestor {
                if current == id {
                    return true;
                }
                depth += 1;
                if depth > self.layers.len() {
                    break;
                }
                ancestor = self.layers.get(current.0).and_then(|layer| layer.parent);
            }
            false
        })
    }

    /// Starts recording `id` as a slot if it is one, growing `clip` by the
    /// overscan. Returns the slot to push and its kind, and for a
    /// translation slot recorded where the replaced scene recorded it, the
    /// transform its content is recorded with.
    ///
    /// A translation slot that only moved since the replaced scene keeps
    /// that recording's transform, with its table entry carrying the move,
    /// while the move stays within the overscan. Its content then records
    /// the same commands as before, and the walk copies every part of it
    /// that did not change: a row scrolling into a list records that row
    /// alone.
    pub(super) fn begin_slot(
        &mut self,
        id: LayerId,
        parent_world: Transform,
        clip: &mut Option<Rect>,
    ) -> Option<(u32, SlotKind, Option<Transform>)> {
        let state = self.slots.states.get(&id)?;
        let (kind, recorded) = match (state.kind, &self.layers.get(id.0)?.kind) {
            (
                SlotKind::Translation,
                LayerKind::Transform {
                    transform,
                    sampling: None,
                },
            ) => (SlotKind::Translation, Recorded::Transform(*transform)),
            (SlotKind::Opacity, LayerKind::Opacity { alpha }) if fractional(*alpha) => {
                (SlotKind::Opacity, Recorded::Alpha(*alpha))
            }
            _ => return None,
        };
        if state.moves < 2
            || state.pinned
            || self.slots.blocked.is_some()
            || !self.slot_can_record(id)
        {
            return None;
        }
        if self.slots.records.len() >= SLOT_TABLE_LIMIT {
            return None;
        }
        let index = u32::try_from(self.slots.records.len()).ok()?;
        let affine = state.affine || self.slots.affines[self.slots.current as usize].is_some();
        // Host-composited platform views can have a whole chain of
        // placement layers without any renderer content. With no clip
        // the normal bounds pass never gets a chance to reject them.
        if kind == SlotKind::Translation && clip.is_none() {
            let content = self.cull_bounds(id);
            if content.cullable && content.bounds.is_none() {
                return None;
            }
        }
        // An affine recording disables viewport culling. A fixed descendant
        // would pin it at the end of that expensive walk. The clip's bounds
        // pass already checked every descendant, including offscreen rows.
        if affine && clip.is_some() && self.layers.get(id.0)?.cull.is_some_and(|c| c.fixed_affine) {
            return None;
        }
        let active = *clip;
        let margin = match (*clip, self.slots.overscan) {
            // Content of a translation slot is culled against a clip that
            // stays behind when it moves: grow the clip once, and remember
            // how far the content may travel relative to that clip.
            (Some(active), _) if affine => {
                // No fixed overscan covers arbitrary rotations and scale.
                // Keep the materialized pictures, not an unbounded layout:
                // the outer clip still scissors draws and filters placements.
                self.slots.overscan.get_or_insert(Overscan {
                    grow: Size::ZERO,
                    relative: self.slots.clip_slot,
                    clip: active,
                });
                *clip = None;
                None
            }
            (Some(active), None) if kind == SlotKind::Translation => {
                let grow = Size::new(
                    active.size.width * SLOT_OVERSCAN,
                    active.size.height * SLOT_OVERSCAN,
                );
                *clip = Some(Rect::from_origin_size(
                    Offset::new(active.origin.x - grow.width, active.origin.y - grow.height),
                    Size::new(
                        active.size.width + 2. * grow.width,
                        active.size.height + 2. * grow.height,
                    ),
                ));
                let overscan = Overscan {
                    grow,
                    relative: self.slots.clip_slot,
                    clip: active,
                };
                self.slots.overscan = Some(overscan);
                Some((grow, overscan.relative))
            }
            (Some(_), overscan) => overscan.map(|overscan| (overscan.grow, overscan.relative)),
            (None, _) => None,
        };
        let parent = self.slots.current;
        let parent_entry = self.slots.entries[parent as usize];
        let record = SlotRecord {
            layer: Some(id),
            parent,
            margin,
        };
        let state = self.slots.states.get(&id).expect("slot state");
        let kept = state
            .active
            .map(|index| self.slots.active.get(index))
            .filter(|slot| {
                kind == SlotKind::Translation
                    && !affine
                    && state.published
                    && slot.animation.is_none()
                    && slot.clip == active
                    && slot.parent_world == parent_world
            })
            .and_then(|slot| local_change(slot, recorded))
            .map(|(offset, _)| SlotEntry {
                offset: parent_entry.offset + offset,
                opacity: parent_entry.opacity,
            })
            .filter(|entry| record_fits(&self.slots, &record, (*entry, None)));
        let state = self.slots.states.get_mut(&id).expect("slot state");
        let slot = self.slots.active.ensure(&mut state.active);
        let entry = if let Some(entry) = kept {
            entry
        } else {
            slot.recorded = recorded;
            slot.parent_world = parent_world;
            slot.clip = active;
            SlotEntry {
                offset: parent_entry.offset,
                opacity: match recorded {
                    Recorded::Alpha(alpha) => parent_entry.opacity * alpha,
                    Recorded::Transform(_) => parent_entry.opacity,
                },
            }
        };
        let local = match (kept, slot.recorded) {
            (Some(_), Recorded::Transform(transform)) => Some(transform),
            _ => None,
        };
        state.index = index;
        state.updates = 0;
        self.slots.records.push(record);
        self.slots.animations.push(None);
        self.slots.entries.push(entry);
        self.slots
            .affines
            .push(affine.then(|| Transform::translation(entry.offset)));
        self.slots.current = index;
        self.slots.isolated = false;
        self.slots.begun = self.slots.begun.wrapping_add(1);
        self.slots.enter_context();
        Some((index, kind, local))
    }

    /// Prepares slot bookkeeping for a structural flatten: forgets the
    /// published slots and demotes those that sat still.
    pub(super) fn begin_slot_flatten(&mut self) {
        self.slots.states.retain(|_, state| {
            if state.updates == 0 {
                state.idle = state.idle.saturating_add(1);
            } else {
                state.idle = 0;
            }
            state.updates = 0;
            state.published = state.index != 0;
            state.index = 0;
            if state.idle >= SLOT_IDLE_FLATTENS {
                self.slots.active.release(state.active);
                false
            } else {
                true
            }
        });
        self.slots.records.clear();
        self.slots.entries.clear();
        self.slots.affines.clear();
        self.slots.affines.push(None);
        self.slots.animations.clear();
        self.slots.next_expiry = None;
        self.slots.animations.push(None);
        self.slots.records.push(SlotRecord {
            layer: None,
            parent: 0,
            margin: None,
        });
        self.slots.entries.push(SlotEntry::IDENTITY);
        std::mem::swap(&mut self.slots.pictures, &mut self.slots.previous_pictures);
        self.slots.pictures.clear();
        std::mem::swap(&mut self.slots.worlds, &mut self.slots.previous_worlds);
        self.slots.worlds.clear();
        std::mem::swap(&mut self.slots.contexts, &mut self.slots.previous_contexts);
        self.slots.contexts.clear();
        self.slots.contexts.push(SlotContext::NONE);
        self.slots.context = 0;
        self.slots.current = 0;
        self.slots.clip_slot = 0;
        self.slots.overscan = None;
        self.slots.blocked = None;
        self.slots.isolated = false;
        self.slots.dirty = true;
    }

    /// Keeps the placements a structural flatten recorded, so moves can
    /// report them again, and reports those the clip shows.
    pub(super) fn finish_slot_pictures(&mut self) {
        self.slots.recorded_pictures.clear();
        self.slots
            .recorded_pictures
            .extend_from_slice(&self.flattened_pictures);
        if self
            .slots
            .states
            .values()
            .filter_map(|state| state.active)
            .any(|index| self.slots.active.get(index).animation.is_some())
        {
            // Recorded at their end values: animations start elsewhere.
            self.refresh_slot_entries(None);
        }
        self.place_slot_pictures();
    }

    /// Reports the recorded placements with every slot at its current
    /// offset, leaving out slot content that only the overscan reaches.
    fn place_slot_pictures(&mut self) {
        let slots = &self.slots;
        let moved = |rect: Rect, slot: u32| {
            Rect::from_origin_size(rect.origin + slots.entries[slot as usize].offset, rect.size)
        };
        self.flattened_pictures.clear();
        let mut moves = slots.pictures.iter().peekable();
        for (index, recorded) in slots.recorded_pictures.iter().enumerate() {
            let Some(slotted) = moves.next_if(|picture| picture.index == index) else {
                self.flattened_pictures.push(*recorded);
                continue;
            };
            let world_bounds = if let Some(placement) = slots.affines[slotted.slot as usize] {
                let Some(bounds) = placement
                    .then(slots.worlds[slotted.world])
                    .try_transform_rect_bbox(recorded.local_bounds)
                else {
                    continue;
                };
                bounds
            } else {
                moved(recorded.world_bounds, slotted.slot)
            };
            let active_clip = recorded
                .active_clip
                .map(|clip| moved(clip, slotted.clip_slot));
            if active_clip.is_none_or(|clip| clip.intersects(world_bounds)) {
                self.flattened_pictures.push(FlattenedPicture {
                    world_bounds,
                    active_clip,
                    ..*recorded
                });
            }
        }
    }

    /// Applies the moved slots to what the last flatten reported: picture
    /// placements and annotation regions.
    pub(super) fn publish_slot_moves(&mut self) {
        self.place_slot_pictures();
        self.publish_annotations();
    }
}

/// How a slot's layer at `value` moved or faded relative to what the scene
/// recorded: world offset, and opacity factor. `None` when the scene cannot
/// describe `value`.
fn local_change(active: &ActiveSlot, value: Recorded) -> Option<(Offset, f32)> {
    match (active.recorded, value) {
        (Recorded::Transform(recorded), Recorded::Transform(transform))
            if same_linear(transform, recorded) && movable(transform) =>
        {
            let local = transform.translation_offset() - recorded.translation_offset();
            Some((active.parent_world.transform_vector(local), 1.))
        }
        (Recorded::Alpha(_), Recorded::Alpha(alpha)) if fractional(alpha) => {
            Some((Offset::ZERO, alpha))
        }
        _ => None,
    }
}

/// A slot's entry and animation, from its parent's and its own change
/// (`end`, plus where its own animation starts and when).
fn compose(
    parent: SlotEntry,
    inherited: Option<SlotAnimation>,
    end: (Offset, f32),
    own: Option<((Offset, f32), SlotTiming)>,
) -> (SlotEntry, Option<SlotAnimation>) {
    let apply = |base: SlotEntry, (offset, opacity): (Offset, f32)| SlotEntry {
        offset: base.offset + offset,
        opacity: base.opacity * opacity,
    };
    match (inherited, own) {
        (None, None) => (apply(parent, end), None),
        (Some(inherited), None) => (
            apply(parent, end),
            Some(SlotAnimation {
                end: apply(inherited.end, end),
                timing: inherited.timing,
            }),
        ),
        (None, Some((start, timing))) => (
            apply(parent, start),
            Some(SlotAnimation {
                end: apply(parent, end),
                timing,
            }),
        ),
        // Both progress together: the sum moves along one line.
        (Some(inherited), Some((start, timing))) if inherited.timing == timing => (
            apply(parent, start),
            Some(SlotAnimation {
                end: apply(inherited.end, end),
                timing,
            }),
        ),
        // One table entry cannot follow two clocks: the inner animation
        // ends at once.
        (Some(_), Some(_)) => compose(parent, inherited, end, None),
    }
}

/// Whether `slot` keeps `record`'s content within its overscan, at both
/// ends of any animation, relative to the slot its clip moves with.
fn record_fits(
    slots: &Slots,
    record: &SlotRecord,
    slot: (SlotEntry, Option<SlotAnimation>),
) -> bool {
    let Some((margin, relative)) = record.margin else {
        return true;
    };
    let relative_entry = slots.entries[relative as usize];
    let relative_ends = [
        Some(relative_entry.offset),
        slots.animations[relative as usize].map(|animation| animation.end.offset),
    ];
    let ends = [
        Some(slot.0.offset),
        slot.1.map(|animation| animation.end.offset),
    ];
    ends.iter().flatten().all(|offset| {
        relative_ends.iter().flatten().all(|relative| {
            let moved = *offset - *relative;
            moved.x.abs() <= margin.width && moved.y.abs() <= margin.height
        })
    })
}
