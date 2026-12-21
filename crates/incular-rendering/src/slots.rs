//! Slots: retained layers whose transform or opacity a renderer applies
//! from a small table instead of reading it from the recorded commands.
//!
//! A [`crate::LayerTree`] promotes a transform layer that keeps moving, or an
//! opacity layer that keeps fading, to a slot. The flattened scene then
//! brackets the slot's content with [`crate::PaintCommand::PushSlot`] and
//! [`crate::PaintCommand::PopSlot`], and later changes to the layer only
//! update the [`SlotTable`] the scene carries. The commands, and with them
//! the scene's [`crate::SceneRevision`], stay the same, so a renderer can
//! redraw what it already prepared and only move or fade the slot.

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

use incular_core::time::{Duration, Instant};
use incular_core::{Offset, Transform};

/// What a slot changes about the commands it brackets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SlotKind {
    /// A transform layer whose content moves by [`SlotTable::placement`].
    Translation,
    /// An opacity layer: the [`crate::PaintCommand::PushOpacity`] group that
    /// follows is composited with [`SlotEntry::opacity`] instead of its
    /// recorded alpha.
    Opacity,
}

/// The current state of one slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotEntry {
    /// World-space translation, in logical pixels, that the slot's content
    /// moved since the scene was recorded. Includes enclosing slots.
    pub offset: Offset,
    /// Opacity applied to the slot's draws: the product of the alphas of
    /// this slot and of every enclosing opacity slot. A translation slot
    /// only inherits.
    pub opacity: f32,
}

impl SlotEntry {
    /// No movement and full opacity: what slot zero, the scene outside any
    /// slot, always holds.
    pub const IDENTITY: Self = Self {
        offset: Offset::ZERO,
        opacity: 1.,
    };
}

/// Identity of one state of a scene's slot table. Two tables with the same
/// revision hold the same entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotRevision(NonZeroU64);

impl SlotRevision {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let value = NEXT.fetch_add(1, Ordering::Relaxed);
        Self(NonZeroU64::new(value).expect("slot revisions exhausted"))
    }
}

/// The entries of every slot of one scene, indexed by the `slot` of
/// [`crate::PaintCommand::PushSlot`]. Index zero is the scene outside any
/// slot and is always [`SlotEntry::IDENTITY`].
#[derive(Clone, Debug, PartialEq)]
pub struct SlotTable {
    revision: SlotRevision,
    entries: Vec<SlotEntry>,
    affines: Vec<Option<Transform>>,
    /// Animations by slot, parallel to `entries`; empty when none runs.
    animations: Vec<Option<SlotAnimation>>,
    schedule: Option<SlotSchedule>,
}

/// Deadlines shared by the UI, renderer, and presentation worker.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SlotSchedule {
    first_start: Instant,
    first_end: Instant,
    last_end: Instant,
}

impl SlotSchedule {
    fn from_animations(animations: &[Option<SlotAnimation>]) -> Option<Self> {
        let mut timings = animations
            .iter()
            .flatten()
            .map(|animation| animation.timing);
        let first = timings.next()?;
        let end = first.end();
        let mut schedule = Self {
            first_start: first.start,
            first_end: end,
            last_end: end,
        };
        for timing in timings {
            // Siblings often transition together on one clock.
            if timing.start == first.start && timing.duration == first.duration {
                continue;
            }
            let end = timing.end();
            schedule.first_start = schedule.first_start.min(timing.start);
            schedule.first_end = schedule.first_end.min(end);
            schedule.last_end = schedule.last_end.max(end);
        }
        Some(schedule)
    }
}

impl SlotTable {
    pub(crate) fn matches(
        &self,
        entries: &[SlotEntry],
        affines: &[Option<Transform>],
        animations: &[Option<SlotAnimation>],
    ) -> bool {
        self.entries == entries && self.affines == affines && self.animations == animations
    }

    /// A table with a fresh revision. `entries[0]` must be the identity.
    pub(crate) fn new(
        entries: Vec<SlotEntry>,
        affines: Vec<Option<Transform>>,
        animations: Vec<Option<SlotAnimation>>,
    ) -> Self {
        debug_assert!(entries.first() == Some(&SlotEntry::IDENTITY));
        debug_assert!(animations.is_empty() || animations.len() == entries.len());
        Self {
            revision: SlotRevision::next(),
            schedule: SlotSchedule::from_animations(&animations),
            entries,
            affines,
            animations,
        }
    }

    /// Reuse an unshared table's buffers for a new publication.
    pub(crate) fn replace(
        &mut self,
        entries: &[SlotEntry],
        affines: &[Option<Transform>],
        animations: &[Option<SlotAnimation>],
    ) {
        debug_assert!(entries.first() == Some(&SlotEntry::IDENTITY));
        debug_assert!(animations.is_empty() || animations.len() == entries.len());
        self.revision = SlotRevision::next();
        self.schedule = SlotSchedule::from_animations(animations);
        entries.clone_into(&mut self.entries);
        affines.clone_into(&mut self.affines);
        animations.clone_into(&mut self.animations);
    }

    /// World-space change since recording, including all enclosing slots.
    /// Supply the entry sampled at the desired instant for animated offsets.
    #[must_use]
    pub fn placement(&self, slot: u32, entry: SlotEntry) -> Transform {
        if let Some(affine) = self.affine(slot) {
            if self.animation(slot).is_none() {
                return affine;
            }
            let [a, b, c, d, ..] = affine.coefficients();
            return Transform::from_coefficients([
                a,
                b,
                c,
                d,
                f64::from(entry.offset.x),
                f64::from(entry.offset.y),
            ]);
        }
        Transform::translation(entry.offset)
    }

    /// Exact recorded-to-current change for a general transform slot.
    /// None for slots which only translate or fade.
    #[must_use]
    pub fn affine(&self, slot: u32) -> Option<Transform> {
        self.affines.get(slot as usize).copied().flatten()
    }

    /// Identity of these entries.
    #[must_use]
    pub const fn revision(&self) -> SlotRevision {
        self.revision
    }

    /// The entry of `slot`; slots the table does not hold are the identity.
    #[must_use]
    pub fn entry(&self, slot: u32) -> SlotEntry {
        self.entries
            .get(slot as usize)
            .copied()
            .unwrap_or(SlotEntry::IDENTITY)
    }

    /// Every entry, slot zero first.
    #[must_use]
    pub fn entries(&self) -> &[SlotEntry] {
        &self.entries
    }

    /// The animation of `slot`, if one was given. The slot holds its entry
    /// until the animation starts and its end entry once it ended.
    #[must_use]
    pub fn animation(&self, slot: u32) -> Option<&SlotAnimation> {
        self.animations.get(slot as usize)?.as_ref()
    }

    /// The entry of `slot` at `now`, with its animation applied.
    #[must_use]
    pub fn entry_at(&self, slot: u32, now: Instant) -> SlotEntry {
        let entry = self.entry(slot);
        self.animation(slot)
            .map_or(entry, |animation| animation.entry_at(entry, now))
    }

    /// When the last animation of the table ends, if any animates.
    #[must_use]
    pub fn animations_end(&self) -> Option<Instant> {
        self.schedule.map(|schedule| schedule.last_end)
    }

    /// Next useful presentation for an independently driven scene. Sleep
    /// through gaps, but never skip an endpoint (including a delayed jump).
    #[must_use]
    pub fn next_animation_tick(&self, now: Instant, cadence: Duration) -> Option<Instant> {
        let schedule = self.schedule?;
        if now >= schedule.last_end {
            return None;
        }
        // Before any animation ends, the next tick is the earlier of
        // the first clock's cadence and any clock's endpoint. Only
        // staggered endings ever need to search the remaining clocks.
        if now < schedule.first_end {
            let start = now.max(schedule.first_start);
            return Some(start + cadence.min(schedule.first_end.saturating_duration_since(start)));
        }
        self.animations
            .iter()
            .flatten()
            .filter_map(|animation| {
                let timing = animation.timing;
                let end = timing.end();
                (end > now).then(|| {
                    let start = now.max(timing.start);
                    start + cadence.min(end.saturating_duration_since(start))
                })
            })
            .min()
    }

    /// Whether some slot still changes after `now`, so a frame drawn at
    /// `now` does not show the table at rest.
    #[must_use]
    pub fn is_animating(&self, now: Instant) -> bool {
        self.animations_end().is_some_and(|end| end > now)
    }
}

/// The easing of a [`SlotAnimation`]: the curves a renderer can evaluate
/// per vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SlotCurve {
    /// Progress maps to itself.
    Linear,
    /// Flutter's `Cubic(x1, y1, x2, y2)`: a cubic Bézier from (0, 0) to
    /// (1, 1) with these control points.
    Cubic {
        /// First control point, x.
        x1: f32,
        /// First control point, y.
        y1: f32,
        /// Second control point, x.
        x2: f32,
        /// Second control point, y.
        y2: f32,
    },
}

impl SlotCurve {
    /// The eased value of `progress`, clamped to `[0, 1]` first. Matches
    /// Flutter's `Cubic.transform`, and the renderer's evaluation of it.
    #[must_use]
    pub fn transform(self, progress: f32) -> f32 {
        let progress = if progress.is_nan() {
            0.
        } else {
            progress.clamp(0., 1.)
        };
        match self {
            Self::Linear => progress,
            _ if progress == 0. || progress == 1. => progress,
            Self::Cubic { x1, y1, x2, y2 } => {
                let cubic = |a: f32, b: f32, m: f32| {
                    3. * a * (1. - m) * (1. - m) * m + 3. * b * (1. - m) * m * m + m * m * m
                };
                let (mut low, mut high) = (0_f32, 1_f32);
                loop {
                    let middle = 0.5 * (low + high);
                    let estimate = cubic(x1, x2, middle);
                    if (progress - estimate).abs() < 1e-3 || middle == low || middle == high {
                        return cubic(y1, y2, middle);
                    }
                    if estimate < progress {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
            }
        }
    }
}

/// When and how a slot animates: from the value it holds before the
/// animation to the value it is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotTiming {
    /// When the animation starts, on [`incular_core::time::Instant`]'s clock.
    pub start: Instant,
    /// How long it runs. Zero jumps to the end at `start`.
    pub duration: Duration,
    /// How progress eases.
    pub curve: SlotCurve,
}

impl SlotTiming {
    /// A linear animation of `duration` starting at `start`.
    #[must_use]
    pub const fn linear(start: Instant, duration: Duration) -> Self {
        Self {
            start,
            duration,
            curve: SlotCurve::Linear,
        }
    }

    /// When the animation reaches its end value.
    #[must_use]
    pub fn end(&self) -> Instant {
        self.start + self.duration
    }

    /// Eased progress at `now`, in `[0, 1]`.
    #[must_use]
    pub fn progress(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start);
        let linear = if self.duration.is_zero() {
            if now >= self.start { 1. } else { 0. }
        } else {
            elapsed.as_secs_f32() / self.duration.as_secs_f32()
        };
        self.curve.transform(linear)
    }
}

/// A slot that moves or fades from its [`SlotEntry`] to [`Self::end`] on
/// its own, without new scenes: renderers that support it evaluate the
/// animation while drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotAnimation {
    /// The entry the slot reaches when the animation ends.
    pub end: SlotEntry,
    /// When and how it gets there.
    pub timing: SlotTiming,
}

impl SlotAnimation {
    /// The slot's entry at `now`, animating from `start`.
    #[must_use]
    pub fn entry_at(&self, start: SlotEntry, now: Instant) -> SlotEntry {
        let progress = self.timing.progress(now);
        let mix = |from: f32, to: f32| from + (to - from) * progress;
        SlotEntry {
            offset: Offset::new(
                mix(start.offset.x, self.end.offset.x),
                mix(start.offset.y, self.end.offset.y),
            ),
            opacity: mix(start.opacity, self.end.opacity),
        }
    }
}
