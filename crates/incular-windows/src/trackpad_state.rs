//! Convert a confirmed native viewport's absolute transforms to one portable
//! pan/zoom stream. No wheel or keyboard heuristics participate here.
use incular_core::{Offset, PointerPanZoomEvent, PointerPanZoomPhase, time::Instant};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct TransformSample {
    x: f32,
    y: f32,
    scale: f32,
}

impl TransformSample {
    fn read(matrix: [f32; 6]) -> Option<Self> {
        if !matrix.iter().all(|value| value.is_finite()) || matrix[0] <= 0. {
            return None;
        }
        // Flutter's DirectManipulation adapter drops two scale mantissa bits
        // to avoid emitting jitter while the fingers are held still.
        let expanded = 5. * matrix[0];
        let scale = expanded - (expanded - matrix[0]);
        (scale.is_finite() && scale > 0.).then_some(Self {
            x: matrix[4],
            y: matrix[5],
            scale,
        })
    }
}

#[derive(Clone, Copy)]
struct Anchor {
    position: Offset,
    dpi_scale: f32,
}

struct Active {
    anchor: Anchor,
    initial: TransformSample,
    last: TransformSample,
}

pub(crate) struct Motion {
    pub(crate) event: PointerPanZoomEvent,
    pub(crate) valid: Arc<AtomicBool>,
}

/// The pointer identifies a viewport's logical stream, not a physical device.
/// DirectManipulation does not expose a stable physical device ID.
pub(crate) struct TrackpadState {
    pointer: u64,
    valid: Arc<AtomicBool>,
    armed: Option<Anchor>,
    active: Option<Active>,
    sent: bool,
}

impl TrackpadState {
    pub(crate) fn new(pointer: u64) -> Self {
        Self {
            pointer,
            valid: Arc::new(AtomicBool::new(true)),
            armed: None,
            active: None,
            sent: false,
        }
    }

    pub(crate) fn arm(&mut self, logical: Offset, dpi_scale: f32) -> bool {
        if self.armed.is_some()
            || self.active.is_some()
            || !logical.x.is_finite()
            || !logical.y.is_finite()
            || !dpi_scale.is_finite()
            || dpi_scale <= 0.
        {
            return false;
        }
        self.armed = Some(Anchor {
            position: logical,
            dpi_scale,
        });
        true
    }

    pub(crate) fn begin(&mut self, matrix: [f32; 6], time: Instant) -> Option<Motion> {
        let initial = TransformSample::read(matrix)?;
        let anchor = self.armed.take()?;
        self.active = Some(Active {
            anchor,
            initial,
            last: initial,
        });
        self.sent = true;
        Some(self.motion(anchor, PointerPanZoomPhase::Start, time))
    }

    pub(crate) fn update(&mut self, matrix: [f32; 6], time: Instant) -> Option<Motion> {
        let sample = TransformSample::read(matrix)?;
        let active = self.active.as_mut()?;
        if active.last == sample {
            return None;
        }
        let pan = Offset::new(
            (sample.x - active.initial.x) / active.anchor.dpi_scale,
            (sample.y - active.initial.y) / active.anchor.dpi_scale,
        );
        let scale = sample.scale / active.initial.scale;
        if !pan.x.is_finite() || !pan.y.is_finite() || !scale.is_finite() || scale <= 0. {
            return None;
        }
        active.last = sample;
        let anchor = active.anchor;
        Some(self.motion(
            anchor,
            PointerPanZoomPhase::Update {
                pan,
                scale,
                rotation: 0.,
            },
            time,
        ))
    }

    pub(crate) fn end(&mut self, time: Instant) -> Option<Motion> {
        self.armed = None;
        let active = self.active.take()?;
        Some(self.motion(active.anchor, PointerPanZoomPhase::End, time))
    }

    /// Invalidate even a completed but undelivered sequence. Cancelling the
    /// same logical stream cannot accidentally release another window's
    /// recognizer, and does not launch a framework fling.
    pub(crate) fn cancel(&mut self) -> Option<u64> {
        self.armed = None;
        self.active = None;
        if !self.sent {
            return None;
        }
        self.sent = false;
        self.valid.store(false, Ordering::Release);
        self.valid = Arc::new(AtomicBool::new(true));
        Some(self.pointer)
    }

    fn motion(&self, anchor: Anchor, phase: PointerPanZoomPhase, time: Instant) -> Motion {
        Motion {
            event: PointerPanZoomEvent {
                device: 0,
                pointer: self.pointer,
                position: anchor.position,
                phase,
                time,
                synthesized: false,
            },
            valid: self.valid.clone(),
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/trackpad_state.rs"]
mod tests;
