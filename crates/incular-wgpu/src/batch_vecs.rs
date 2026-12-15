//! Reuse of the vectors a frame's draw batches own.
//!
//! Every lowered frame builds its batches afresh, and each batch owns an
//! instance vector (and a text batch its line boxes). Dropping them at the
//! end of the frame and allocating them again in the next one costs a few
//! allocations per batch per frame, which the steady-state frame must not
//! do. Batches hand their vectors back here when the frame is done with
//! them ([`recycle`]), and the next frame's batches start from those.
//!
//! Spare storage belongs to the renderer, and only borrows a thread-local
//! slot during synchronous lowering (which uses free functions). A host
//! can reclaim it while the worker is idle without touching its TLS.

use std::{cell::RefCell, marker::PhantomData, rc::Rc};

use crate::pipelines::{GpuGlyphInstance, GpuImageInstance, GpuRRectInstance};
use crate::{DrawBatch, RectangleInstance};

/// Spare vectors kept per kind: more than any frame here has batches of one
/// kind, so a steady frame finds one for each.
const MAX_SPARES: usize = 256;
/// Larger vectors are dropped instead of kept, so one huge frame does not
/// pin its memory for the rest of the run.
const MAX_SPARE_BYTES: usize = 1 << 20;
const MAX_PAYLOAD_BYTES: usize = 2 << 20;
const IDLE_PAYLOAD_BYTES: usize = 64 << 10;

#[derive(Default)]
pub(crate) struct Spares {
    payload_bytes: usize,
    lists: Vec<Vec<DrawBatch>>,
    rectangles: Vec<Vec<RectangleInstance>>,
    glyphs: Vec<Vec<GpuGlyphInstance>>,
    images: Vec<Vec<GpuImageInstance>>,
    rrects: Vec<Vec<GpuRRectInstance>>,
    lines: Vec<Vec<[f32; 4]>>,
}

thread_local! {
    static SPARES: RefCell<Option<Spares>> = const { RefCell::new(None) };
}

/// Restore the outer renderer's slot on unwinding or nested entry.
pub(crate) struct ScratchScope {
    previous: Option<Option<Spares>>,
    // Ownership can travel in Spares, but restoration must happen on the
    // same thread whose temporary slot this scope installed.
    _same_thread: PhantomData<Rc<()>>,
}

impl ScratchScope {
    pub(crate) fn enter(spares: Spares) -> Self {
        Self {
            previous: Some(SPARES.with(|slot| slot.replace(Some(spares)))),
            _same_thread: PhantomData,
        }
    }

    pub(crate) fn finish(mut self) -> Spares {
        let previous = self.previous.take().expect("scope still owns the slot");
        SPARES.with(|slot| slot.replace(previous).expect("active scratch"))
    }
}

impl Drop for ScratchScope {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            let _ = SPARES.try_with(|slot| slot.replace(previous));
        }
    }
}

fn bytes_of<T>(vec: &Vec<T>) -> usize {
    vec.capacity() * size_of::<T>()
}

fn metadata_bytes<T>(pool: &Vec<Vec<T>>) -> usize {
    pool.capacity() * size_of::<Vec<T>>()
}

impl Spares {
    pub(crate) fn bytes(&self) -> usize {
        self.payload_bytes
            + metadata_bytes(&self.lists)
            + metadata_bytes(&self.rectangles)
            + metadata_bytes(&self.glyphs)
            + metadata_bytes(&self.images)
            + metadata_bytes(&self.rrects)
            + metadata_bytes(&self.lines)
    }

    pub(crate) fn trim_idle(&mut self) -> usize {
        let before = self.bytes();
        if self.payload_bytes > IDLE_PAYLOAD_BYTES {
            let mut remaining = IDLE_PAYLOAD_BYTES;
            // Keep recent/small useful vectors when the burst has passed.
            fn trim<T>(pool: &mut Vec<Vec<T>>, remaining: &mut usize) {
                pool.reverse();
                pool.retain(|vec| {
                    let bytes = bytes_of(vec);
                    if bytes > *remaining {
                        return false;
                    }
                    *remaining -= bytes;
                    true
                });
                pool.reverse();
                pool.shrink_to_fit();
            }
            trim(&mut self.lists, &mut remaining);
            trim(&mut self.rectangles, &mut remaining);
            trim(&mut self.glyphs, &mut remaining);
            trim(&mut self.images, &mut remaining);
            trim(&mut self.rrects, &mut remaining);
            trim(&mut self.lines, &mut remaining);
            self.payload_bytes = IDLE_PAYLOAD_BYTES - remaining;
        }
        before - self.bytes()
    }
}

/// Keeps a cleared vector only when both the kind and renderer have room.
fn keep<T>(spares: &mut Vec<Vec<T>>, payload: &mut usize, mut vec: Vec<T>) {
    let bytes = bytes_of(&vec);
    if bytes == 0
        || spares.len() >= MAX_SPARES
        || bytes > MAX_SPARE_BYTES
        || bytes > MAX_PAYLOAD_BYTES - *payload
    {
        return;
    }
    vec.clear();
    spares.push(vec);
    *payload += bytes;
}

fn take<T>(pool: impl FnOnce(&mut Spares) -> &mut Vec<Vec<T>>) -> Vec<T> {
    SPARES
        .try_with(|cell| {
            let mut scope = cell.borrow_mut();
            let spares = scope.as_mut()?;
            let vec = pool(spares).pop()?;
            spares.payload_bytes -= bytes_of(&vec);
            Some(vec)
        })
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// An empty batch list, with the capacity of an earlier frame's.
pub(crate) fn batch_list() -> Vec<DrawBatch> {
    take(|spares| &mut spares.lists)
}

/// A one-instance vector for a new batch.
fn first<T>(spares: impl FnOnce(&mut Spares) -> &mut Vec<Vec<T>>, instance: T) -> Vec<T> {
    let mut vec = take(spares);
    vec.push(instance);
    vec
}

pub(crate) fn rectangles(instance: RectangleInstance) -> Vec<RectangleInstance> {
    first(|spares| &mut spares.rectangles, instance)
}

pub(crate) fn glyphs(instance: GpuGlyphInstance) -> Vec<GpuGlyphInstance> {
    first(|spares| &mut spares.glyphs, instance)
}

pub(crate) fn images(instance: GpuImageInstance) -> Vec<GpuImageInstance> {
    first(|spares| &mut spares.images, instance)
}

pub(crate) fn rrects(instance: GpuRRectInstance) -> Vec<GpuRRectInstance> {
    first(|spares| &mut spares.rrects, instance)
}

/// An empty vector for a text batch's line boxes.
pub(crate) fn lines() -> Vec<[f32; 4]> {
    take(|spares| &mut spares.lines)
}

/// Takes the vectors of `batches`, which the frame no longer draws, for
/// later batches to reuse.
pub(crate) fn recycle(mut batches: Vec<DrawBatch>) {
    // During thread teardown the spares may already be gone: then the
    // vectors are simply dropped.
    let _ = SPARES.try_with(|cell| {
        let mut scope = cell.borrow_mut();
        let Some(spares) = scope.as_mut() else { return };
        for batch in batches.drain(..) {
            match batch {
                DrawBatch::Rectangles { instances, .. } => {
                    keep(&mut spares.rectangles, &mut spares.payload_bytes, instances)
                }
                DrawBatch::Glyphs {
                    instances, bounds, ..
                } => {
                    keep(&mut spares.glyphs, &mut spares.payload_bytes, instances);
                    keep(
                        &mut spares.lines,
                        &mut spares.payload_bytes,
                        bounds.into_lines(),
                    );
                }
                DrawBatch::Images { instances, .. } => {
                    keep(&mut spares.images, &mut spares.payload_bytes, instances)
                }
                DrawBatch::RoundedRects { instances, .. } => {
                    keep(&mut spares.rrects, &mut spares.payload_bytes, instances)
                }
                _ => {}
            }
        }
        keep(&mut spares.lists, &mut spares.payload_bytes, batches);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_is_bounded_and_can_be_reclaimed_off_the_recording_thread() {
        let mut spares = std::thread::spawn(|| {
            let scope = ScratchScope::enter(Spares::default());
            for _ in 0..48 {
                recycle(Vec::with_capacity(1024));
            }
            // A second vector family shares the first family's envelope.
            SPARES.with_borrow_mut(|slot| {
                let s = slot.as_mut().unwrap();
                for _ in 0..MAX_SPARES {
                    keep(&mut s.lines, &mut s.payload_bytes, Vec::with_capacity(1024));
                }
            });
            let isolated = ScratchScope::enter(Spares::default());
            assert_eq!(batch_list().capacity(), 0);
            assert_eq!(isolated.finish().bytes(), 0);
            assert!(batch_list().capacity() >= 1024);
            scope.finish()
        })
        .join()
        .unwrap();
        let before = spares.bytes();
        assert!(spares.payload_bytes <= MAX_PAYLOAD_BYTES);
        assert!(before > IDLE_PAYLOAD_BYTES);
        assert_eq!(spares.trim_idle(), before - spares.bytes());
        assert!(spares.payload_bytes <= IDLE_PAYLOAD_BYTES);
        let remaining = spares.bytes();
        assert!(remaining > 0, "small warm vectors survive");
        assert_eq!(spares.trim_idle(), 0);
    }
}
