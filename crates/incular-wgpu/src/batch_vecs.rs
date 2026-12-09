//! Reuse of the vectors a frame's draw batches own.
//!
//! Every lowered frame builds its batches afresh, and each batch owns an
//! instance vector (and a text batch its line boxes). Dropping them at the
//! end of the frame and allocating them again in the next one costs a few
//! allocations per batch per frame, which the steady-state frame must not
//! do. Batches hand their vectors back here when the frame is done with
//! them ([`recycle`]), and the next frame's batches start from those.
//!
//! The spares are per thread: a renderer lowers and drops its batches on
//! the thread it renders on, and lowering builds batches through free
//! functions that have no renderer to hold them.

use std::cell::RefCell;

use crate::pipelines::{GpuGlyphInstance, GpuImageInstance, GpuRRectInstance};
use crate::{DrawBatch, RectangleInstance};

/// Spare vectors kept per kind: more than any frame here has batches of one
/// kind, so a steady frame finds one for each.
const MAX_SPARES: usize = 256;
/// Larger vectors are dropped instead of kept, so one huge frame does not
/// pin its memory for the rest of the run.
const MAX_SPARE_BYTES: usize = 1 << 20;

#[derive(Default)]
struct Spares {
    lists: Vec<Vec<DrawBatch>>,
    rectangles: Vec<Vec<RectangleInstance>>,
    glyphs: Vec<Vec<GpuGlyphInstance>>,
    images: Vec<Vec<GpuImageInstance>>,
    rrects: Vec<Vec<GpuRRectInstance>>,
    lines: Vec<Vec<[f32; 4]>>,
}

thread_local! {
    static SPARES: RefCell<Spares> = RefCell::default();
}

/// Keeps `vec`, emptied, for a later [`take`] unless the kind already has
/// enough spares or `vec` is too large to keep.
fn keep<T>(spares: &mut Vec<Vec<T>>, mut vec: Vec<T>) {
    if vec.capacity() == 0
        || spares.len() >= MAX_SPARES
        || vec.capacity() * size_of::<T>() > MAX_SPARE_BYTES
    {
        return;
    }
    vec.clear();
    spares.push(vec);
}

fn take<T>(spares: impl FnOnce(&mut Spares) -> &mut Vec<Vec<T>>) -> Vec<T> {
    SPARES
        .try_with(|cell| spares(&mut cell.borrow_mut()).pop())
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
        let mut spares = cell.borrow_mut();
        for batch in batches.drain(..) {
            match batch {
                DrawBatch::Rectangles { instances, .. } => keep(&mut spares.rectangles, instances),
                DrawBatch::Glyphs {
                    instances, bounds, ..
                } => {
                    keep(&mut spares.glyphs, instances);
                    keep(&mut spares.lines, bounds.into_lines());
                }
                DrawBatch::Images { instances, .. } => keep(&mut spares.images, instances),
                DrawBatch::RoundedRects { instances, .. } => keep(&mut spares.rrects, instances),
                _ => {}
            }
        }
        keep(&mut spares.lists, batches);
    });
}
