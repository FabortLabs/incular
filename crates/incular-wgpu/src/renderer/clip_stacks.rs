//! Each maximal run of color draws tests one immutable field of stencil
//! depths. Build that field by replaying only the still-open increments,
//! in order, against zero. Popping selects the preceding field again; it
//! never mutates a retained texture. Thus no color, destination snapshot,
//! soft-clip table or effect result belongs to this cache.
//!
//! Keep the single enclosing direct-window optimization in clip_coverage:
//! that can skip the instance upload too. Here the original six streams
//! are packed once; each run knows its absolute bases and each replayed
//! mask uses the original increment's offset, not the current draw cursor.
//! This also works when a destination read has supplied a prefix of open
//! masks or when the offscreen allocation exceeds its logical viewport.
//!
//! Only retain path-heavy stacks: at least 256 triangles or one per
//! 1,024 target pixels, whichever is greater. Deep or rapidly alternating
//! sequences stay in one pass to avoid loading and storing color for
//! every transition. Cache and admission history are local to one
//! renderer and are both dropped on resize, idle trim or pressure.
use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use std::collections::VecDeque;

const MAX_RUNS: usize = 8;
const MAX_DEPTH: usize = 8;
const MAX_ENTRIES: usize = 16;
const MAX_BYTES: u64 = 32 << 20;

// Native Stencil8 may be backed by packed depth/stencil. Budget for
// that even on devices which physically use just one byte.
fn charge([w, h]: [u32; 2]) -> u64 {
    u64::from(w) * u64::from(h) * 4
}

#[derive(PartialEq, Eq)]
pub(super) struct Key {
    size: [u32; 2],
    // Each element encodes precisely one increment, including all
    // placements of an instanced sibling group. No hash-only equality.
    masks: Vec<(Option<PathMeshKey>, [u32; 4], Vec<u8>)>,
}

pub(super) struct Entry {
    key: Key,
    stencil: WindowStencil,
    frame: u64,
}

#[derive(Default)]
pub(super) struct ClipStacks {
    entries: VecDeque<Entry>,
    // Two-touch admission: avoid allocating a new attachment every frame
    // for a continually moving clip. These own no textures.
    seen: VecDeque<Key>,
}

impl ClipStacks {
    pub(super) fn usage(&self) -> (u64, u64) {
        (
            self.entries.len() as u64,
            self.entries
                .iter()
                .map(|e| charge(e.key.size) / 4 * super::memory::STENCIL_TEXEL_BYTES)
                .sum(),
        )
    }

    pub(super) fn expire(&mut self, frame: u64) {
        self.entries
            .retain(|e| frame.saturating_sub(e.frame) <= OFFSCREEN_STENCIL_MAX_UNUSED_FRAMES);
    }

    fn admit(&self, key: Key, first: &mut Vec<Key>) -> Option<Key> {
        if self.entries.iter().any(|e| e.key == key) || self.seen.contains(&key) {
            return Some(key);
        }
        if !first.contains(&key) {
            first.push(key);
        }
        None
    }

    pub(super) fn insert(&mut self, entry: Entry) {
        self.entries.push_front(entry);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Replay<'a> {
    pub(super) batch: &'a DrawBatch,
    pub(super) offset: u64,
    scissor: [u32; 4],
    triangles: u64,
}

pub(super) struct Run<'a> {
    pub(super) content: &'a [DrawBatch],
    pub(super) masks: Vec<Replay<'a>>,
    pub(super) bases: [u64; 6],
    pub(super) key: Option<Key>,
}

fn key_for(size: [u32; 2], stack: &[Replay<'_>]) -> Key {
    let masks = stack
        .iter()
        .map(|m| match m.batch {
            DrawBatch::StencilPath {
                key,
                instance,
                more,
                ..
            } => {
                let mut bytes = Vec::with_capacity((1 + more.len()) * size_of::<GpuPathInstance>());
                bytes.extend_from_slice(bytemuck::bytes_of(instance));
                bytes.extend_from_slice(bytemuck::cast_slice(more));
                (Some(*key), m.scissor, bytes)
            }
            DrawBatch::StencilRRect { instance, .. } => {
                (None, m.scissor, bytemuck::bytes_of(instance).to_vec())
            }
            _ => unreachable!(),
        })
        .collect();
    Key { size, masks }
}

impl WgpuRenderer {
    /// Plan before encoding: a failed proof, a deep or highly alternating
    /// stack, or no recurring expensive geometry keeps the original pass.
    pub(super) fn plan_clip_stacks<'a>(
        &mut self,
        batches: BatchSpan<'a>,
        size: [u32; 2],
        width: u32,
        height: u32,
        scale: f32,
        mut bases: [u64; 6],
    ) -> Option<Vec<Run<'a>>> {
        let threshold = 256.max(charge(size) / 4096);
        let triangles = |key: &PathMeshKey, count: usize| {
            self.gpu_path_cache
                .get(key)
                .map(|m| u64::from(m.index_count / 3) * count as u64)
        };
        let expensive = |batch: &DrawBatch| match batch {
            DrawBatch::StencilPath {
                increment: true,
                key,
                more,
                ..
            } => triangles(key, 1 + more.len()).is_some_and(|t| t >= threshold),
            _ => false,
        };
        if charge(size) > MAX_BYTES || !batches.iter().any(expensive) {
            return None;
        }
        let mut stack = Vec::<Replay>::new();
        let mut runs = Vec::<Run>::new();
        let mut run_start = None;
        let body = batches.body();
        let prefix = batches.iter().count() - body.len();
        for (i, batch) in batches.iter().enumerate() {
            let (clip, increment, offset, cost) = match batch {
                DrawBatch::StencilPath {
                    clip,
                    key,
                    increment,
                    instance,
                    more,
                } => {
                    if instance.slot != 0 || more.len() > 256 || more.iter().any(|p| p.slot != 0) {
                        return None;
                    }
                    (*clip, *increment, bases[4], triangles(key, 1 + more.len())?)
                }
                DrawBatch::StencilRRect {
                    clip,
                    increment,
                    instance,
                } if instance.slot == 0 => (*clip, *increment, bases[3], 0),
                DrawBatch::StencilRRect { .. } => return None,
                _ => {
                    let index = i.checked_sub(prefix)?;
                    if run_start.is_none() {
                        if runs.len() >= MAX_RUNS {
                            return None;
                        }
                        runs.push(Run {
                            content: &body[index..],
                            masks: stack.clone(),
                            bases,
                            key: None,
                        });
                        run_start = Some(index);
                    }
                    if let Some(clip) = super::stencil_merge::batch_clip(batch)
                        && clip != ClipState::Empty
                    {
                        if usize::from(stencil_depth(clip)) != stack.len() {
                            return None;
                        }
                        super::rendering::advance_streams(batch, &mut bases);
                    }
                    continue;
                }
            };
            if let Some(start) = run_start.take() {
                runs.last_mut()?.content = &body[start..i - prefix];
            }
            if usize::from(stencil_depth(clip)) != stack.len() {
                return None;
            }
            if increment {
                if stack.len() == MAX_DEPTH {
                    return None;
                }
                stack.push(Replay {
                    batch,
                    offset,
                    scissor: scissor_rect(clip, width, height, scale)?,
                    triangles: cost,
                });
            } else {
                // Lowering guarantees matching decrements, including
                // instanced sibling runs. Never synthesize a missing parent.
                stack.pop()?;
            }
            super::rendering::advance_streams(batch, &mut bases);
        }
        let mut charge_total = 0;
        let mut useful = false;
        let mut first = Vec::new();
        for run in &mut runs {
            if run.masks.iter().any(|m| m.triangles >= threshold) {
                charge_total += charge(size);
                if charge_total > MAX_BYTES {
                    return None;
                }
                run.key = self
                    .clip_stacks
                    .admit(key_for(size, &run.masks), &mut first);
                useful |= run.key.is_some();
            }
        }
        for key in first {
            if self.clip_stacks.seen.len() == MAX_ENTRIES {
                self.clip_stacks.seen.pop_front();
            }
            self.clip_stacks.seen.push_back(key);
        }
        useful.then_some(runs)
    }

    pub(super) fn stack_attachment(
        &mut self,
        key: Option<Key>,
        scratch: &StencilPass,
    ) -> (StencilPass, Option<Entry>) {
        let size = scratch.size;
        let Some(key) = key else {
            return (StencilPass::transient(scratch.view.clone(), size), None);
        };
        let entries = &mut self.clip_stacks.entries;
        let mut ops = wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
        };
        let frame = self.counters.frames;
        if let Some(i) = entries.iter().position(|e| e.key == key) {
            let mut hit = entries.remove(i).expect("found stack");
            hit.frame = frame;
            let view = hit.stencil.view.clone();
            entries.push_front(hit);
            self.counters.clip_stack_hits += 1;
            return (StencilPass { view, ops, size }, None);
        }
        let mut total = entries.iter().map(|e| charge(e.key.size)).sum::<u64>();
        while entries.len() >= MAX_ENTRIES || total + charge(size) > MAX_BYTES {
            total -= charge(entries.pop_back().expect("bounded stack").key.size);
        }
        let stencil = WindowStencil::new(&self.device, size[0], size[1]);
        self.counters.clip_stack_allocations += 1;
        ops.load = wgpu::LoadOp::Clear(0);
        let view = stencil.view.clone();
        // Publish only once the run has been recorded successfully.
        (
            StencilPass { view, ops, size },
            Some(Entry {
                key,
                stencil,
                frame,
            }),
        )
    }
}
