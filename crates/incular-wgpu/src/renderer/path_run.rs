//! Bounded CPU-only work ahead of ordered path uploads. No worker receives
//! renderer state, a GPU handle, a brush or a reference to the command list.
use super::resources::{build_mesh, mesh_key};
use super::*;
use std::{sync::Mutex, thread};

const MAX_DRAWS: usize = 48;
const MIN_MISSES: usize = 8;
const MIN_ELEMENTS: usize = 512;

struct Job<'a> {
    path: &'a Path,
    key: PathMeshKey,
    // None means not scheduled, Some(None) an attempted empty tessellation.
    mesh: Option<Option<PathMesh>>,
}

fn build(jobs: &mut [Job<'_>]) {
    for job in jobs {
        job.mesh = Some(build_mesh(job.key.kind, job.path));
    }
}

fn prepare(jobs: &mut [Job<'_>]) -> usize {
    // Multiple windows may lower concurrently. Never wait for another
    // renderer or let each window multiply the process's worker count.
    static HELPERS: Mutex<()> = Mutex::new(());
    let Ok(_guard) = HELPERS.try_lock() else {
        return 0;
    };
    // Leave a hardware thread for input/compositing when possible.
    let lanes = thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(1)
        .min(3);
    if lanes < 2 {
        return 0;
    }
    let mut started = 0;
    thread::scope(|scope| {
        let size = jobs.len().div_ceil(lanes);
        let (owner, rest) = jobs.split_at_mut(size);
        for chunk in rest.chunks_mut(size) {
            let count = chunk.len();
            if thread::Builder::new()
                .name("incular-path".into())
                .spawn_scoped(scope, move || build(chunk))
                .is_err()
            {
                // Spawn failure: leave the suffix to the normal serial path.
                break;
            }
            started += count;
        }
        if started != 0 {
            build(owner);
        }
    });
    started
}

struct Draw<'a> {
    path: &'a Path,
    brush: &'a Brush,
    key: PathMeshKey,
}

fn candidate(
    command: &PaintCommand,
    placement: PathPlacement,
    clip: ClipState,
) -> Option<Draw<'_>> {
    let (path, brush, kind) = match command {
        PaintCommand::FillPath {
            path,
            brush,
            fill_rule,
        } => (path, brush, PathMeshKind::Fill(*fill_rule)),
        PaintCommand::StrokePath {
            path,
            brush,
            stroke,
        } => (path, brush, stroke_mesh_kind(*stroke, placement)?),
        _ => return None,
    };
    // All analytic shortcuts in append_path (including the square
    // hairline point) have at most nine elements. Never prebuild them.
    if path.bez_path().elements().len() <= 9 || !path_visible(path, kind, placement, clip) {
        return None;
    }
    Some(Draw {
        path,
        brush,
        key: mesh_key(path, kind, placement),
    })
}

impl WgpuRenderer {
    pub(super) fn lower_mesh_run(
        &mut self,
        commands: &[PaintCommand],
        placement: PathPlacement,
        clip: ClipState,
        batches: &mut Vec<DrawBatch>,
    ) -> Option<usize> {
        if commands.len() < MIN_MISSES || clip == ClipState::Empty {
            return None;
        }
        let first = candidate(&commands[0], placement, clip)?;
        // Avoid allocating or repeating visibility/placement on the warm path.
        if self.cpu_path_cache.contains_key(&first.key)
            || !commands[1..MIN_MISSES].iter().all(|command| {
                matches!(
                    command,
                    PaintCommand::FillPath { .. } | PaintCommand::StrokePath { .. }
                )
            })
        {
            if self.ensure_path_mesh(first.key, first.path) {
                self.push_mesh_path(
                    batches,
                    clip,
                    first.path,
                    first.key,
                    first.brush,
                    placement,
                    true,
                );
            }
            return Some(1);
        }

        let mut draws = Vec::new();
        let mut jobs = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut elements = 0;
        for draw in std::iter::once(first)
            .chain(
                commands[1..]
                    .iter()
                    .map_while(|c| candidate(c, placement, clip)),
            )
            .take(MAX_DRAWS)
        {
            if !self.cpu_path_cache.contains_key(&draw.key) && seen.insert(draw.key) {
                elements += draw.path.bez_path().elements().len();
                jobs.push(Job {
                    path: draw.path,
                    key: draw.key,
                    mesh: None,
                });
            }
            draws.push(draw);
        }
        let helpers = if jobs.len() >= MIN_MISSES && elements >= MIN_ELEMENTS {
            prepare(&mut jobs)
        } else {
            0
        };
        self.counters.path_worker_tessellations += helpers as u64;
        let count = draws.len();
        let mut ready = jobs.into_iter().peekable();
        for Draw { path, brush, key } in draws {
            let mesh = ready.next_if(|job| job.key == key).and_then(|job| job.mesh);
            if self.ensure_mesh_with(key, || mesh.unwrap_or_else(|| build_mesh(key.kind, path))) {
                self.push_mesh_path(batches, clip, path, key, brush, placement, true);
            }
        }
        Some(count)
    }
}
