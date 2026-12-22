//! Shares stencil mask draws between sibling path clips.
//!
//! A path clip costs three draws: increment its mask, draw the content, and
//! decrement the mask. A row of icons clipped by one shape repeats that for
//! every icon. When consecutive siblings clip with the same mesh at the
//! same depth and their scissors do not overlap, one instanced draw can
//! increment every mask before the contents and one can decrement them all
//! after. Each content keeps its own scissor, and no other sibling's mask
//! reaches into that scissor, so every pixel tests exactly as before.

use super::*;

/// Siblings merged into one mask draw, at most. Bounds the pairwise
/// scissor check.
const MAX_MERGED: usize = 256;

/// One `StencilPath` increment, the content drawn under it, and its
/// matching decrement: `batches[start..=end]`.
#[derive(Clone, Copy)]
struct ClipRun {
    start: usize,
    end: usize,
    parent: ClipState,
    key: PathMeshKey,
    /// Pixel scissor of the content's clip: `[x, y, width, height]`.
    scissor: [u32; 4],
}

/// The clip run that starts at `batches[start]`, if it can share mask draws.
fn clip_run(
    batches: &[DrawBatch],
    start: usize,
    width: u32,
    height: u32,
    scale: f32,
) -> Option<ClipRun> {
    let DrawBatch::StencilPath {
        clip: parent,
        key,
        instance,
        more,
        increment: true,
    } = batches.get(start)?
    else {
        return None;
    };
    if *parent == ClipState::Empty || !more.is_empty() {
        return None;
    }
    let depth = stencil_depth(*parent) + 1;
    let mut content_clip = None;
    for (index, batch) in batches.iter().enumerate().skip(start + 1) {
        match batch {
            DrawBatch::StencilPath {
                clip,
                key: closing,
                instance: closing_instance,
                more,
                increment: false,
            } if closing == key
                && more.is_empty()
                && bytemuck::bytes_of(closing_instance) == bytemuck::bytes_of(instance)
                && content_clip.is_none_or(|content| content == *clip)
                && stencil_depth(*clip) == depth =>
            {
                return Some(ClipRun {
                    start,
                    end: index,
                    parent: *parent,
                    key: *key,
                    scissor: scissor_rect(*clip, width, height, scale)?,
                });
            }
            DrawBatch::StencilPath { .. }
            | DrawBatch::StencilRRect { .. }
            | DrawBatch::Backdrop { .. } => return None,
            batch if batch_reads_destination(batch) => return None,
            batch => {
                let clip = batch_clip(batch)?;
                if *content_clip.get_or_insert(clip) != clip {
                    return None;
                }
            }
        }
    }
    None
}

pub(super) fn batch_clip(batch: &DrawBatch) -> Option<ClipState> {
    match batch {
        DrawBatch::Rectangles { clip, .. }
        | DrawBatch::Glyphs { clip, .. }
        | DrawBatch::Images { clip, .. }
        | DrawBatch::RoundedRects { clip, .. }
        | DrawBatch::Path { clip, .. }
        | DrawBatch::Offscreen { clip, .. }
        | DrawBatch::RetainedLayerImage { clip, .. }
        | DrawBatch::Filtered { clip, .. }
        | DrawBatch::Shadow { clip, .. }
        | DrawBatch::Blend { clip, .. } => Some(*clip),
        DrawBatch::StencilRRect { .. } | DrawBatch::StencilPath { .. } => None,
        DrawBatch::Backdrop { .. } => None,
    }
}

fn overlaps(a: [u32; 4], b: [u32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// The runs that follow `first` and can share its mask draws.
fn sibling_runs(
    batches: &[DrawBatch],
    first: ClipRun,
    width: u32,
    height: u32,
    scale: f32,
    runs: &mut Vec<ClipRun>,
) {
    runs.clear();
    runs.push(first);
    while runs.len() < MAX_MERGED
        && let Some(next) = clip_run(
            batches,
            runs.last().expect("first run").end + 1,
            width,
            height,
            scale,
        )
        && next.parent == first.parent
        && next.key == first.key
        && !runs.iter().any(|run| overlaps(run.scissor, next.scissor))
    {
        runs.push(next);
    }
}

fn take(batch: &mut DrawBatch) -> DrawBatch {
    std::mem::replace(
        batch,
        DrawBatch::Rectangles {
            clip: ClipState::Empty,
            instances: Vec::new(),
            bounds: BatchBounds::UNKNOWN,
        },
    )
}

/// Merges the mask draws of consecutive sibling path clips in `batches`,
/// lowered for a `width` x `height` target at `scale`.
pub(super) fn merge_sibling_path_clips(
    batches: &mut Vec<DrawBatch>,
    width: u32,
    height: u32,
    scale: f32,
) {
    let increments = batches
        .iter()
        .filter(|batch| {
            matches!(
                batch,
                DrawBatch::StencilPath {
                    increment: true,
                    ..
                }
            )
        })
        .take(2)
        .count();
    if increments < 2 {
        return;
    }
    let mut runs = Vec::new();
    let mut merged: Vec<Vec<ClipRun>> = Vec::new();
    let mut index = 0;
    while index < batches.len() {
        let Some(first) = clip_run(batches, index, width, height, scale) else {
            index += 1;
            continue;
        };
        sibling_runs(batches, first, width, height, scale, &mut runs);
        index = runs.last().expect("first run").end + 1;
        if runs.len() > 1 {
            merged.push(runs.clone());
        }
    }
    if merged.is_empty() {
        return;
    }
    let mut source = std::mem::replace(batches, crate::batch_vecs::batch_list());
    batches.reserve(source.len());
    let mut next = 0;
    for runs in &merged {
        let first = runs[0];
        batches.extend(source[next..first.start].iter_mut().map(take));
        let mask = |source: &[DrawBatch], clip, increment| {
            let instance = |run: &ClipRun| match &source[run.start] {
                DrawBatch::StencilPath { instance, .. } => *instance,
                _ => unreachable!("a clip run starts with its mask"),
            };
            let mut more = crate::batch_vecs::paths();
            more.extend(runs[1..].iter().map(instance));
            DrawBatch::StencilPath {
                clip,
                key: first.key,
                instance: instance(&first),
                more,
                increment,
            }
        };
        batches.push(mask(&source, first.parent, true));
        for run in runs {
            batches.extend(source[run.start + 1..run.end].iter_mut().map(take));
        }
        let depth = stencil_depth(first.parent) + 1;
        batches.push(mask(
            &source,
            with_stencil_depth(first.parent, depth),
            false,
        ));
        next = runs.last().expect("first run").end + 1;
    }
    batches.extend(source[next..].iter_mut().map(take));
    // Only its allocation is left to reuse.
    crate::batch_vecs::recycle(source);
}
