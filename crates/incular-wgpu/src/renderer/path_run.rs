//! Bounded CPU-only work ahead of ordered path uploads. No worker receives
//! renderer state, a GPU handle, a brush or a reference to the command list.
use super::resources::{PreparedMesh, build_mesh, mesh_key};
use super::*;
use crate::preparation::prepare;

const MAX_DRAWS: usize = 48;
const MIN_MISSES: usize = 8;
const MIN_ELEMENTS: usize = 512;

struct Job<'a> {
    path: &'a Path,
    key: PathMeshKey,
    // None means not scheduled, Some(None) an attempted empty tessellation.
    mesh: Option<Option<PreparedMesh>>,
}

fn build(jobs: &mut [Job<'_>]) {
    for job in jobs {
        job.mesh = Some(build_mesh(job.key.kind, job.path));
    }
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
        if self.gpu_path_cache.contains_key(&first.key)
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
        let mut seen = incular_core::fast_hash::FastHashSet::default();
        let mut elements = 0;
        for draw in std::iter::once(first)
            .chain(
                commands[1..]
                    .iter()
                    .map_while(|c| candidate(c, placement, clip)),
            )
            .take(MAX_DRAWS)
        {
            if !self.gpu_path_cache.contains_key(&draw.key) && seen.insert(draw.key) {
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
            prepare(&mut jobs, build).len()
        } else {
            0
        };
        self.counters.path_worker_tessellations += helpers as u64;
        let count = draws.len();
        let mut ready = jobs.into_iter().peekable();
        for Draw { path, brush, key } in draws {
            let mesh = ready.next_if(|job| job.key == key).and_then(|job| job.mesh);
            if self.ensure_mesh_with(key, path, || {
                mesh.unwrap_or_else(|| build_mesh(key.kind, path))
            }) {
                self.push_mesh_path(batches, clip, path, key, brush, placement, true);
            }
        }
        Some(count)
    }
}

/// A stencil run can span intervening content, unlike consecutive paints.
/// Results are local to this command walk. Never insert a speculative mesh
/// into the renderer or allocate its GPU range before the real clip push.
#[derive(Default)]
pub(super) struct ClipRun {
    scanned_to: usize,
    ready: incular_core::fast_hash::FastHashMap<PathMeshKey, Option<PreparedMesh>>,
}

impl ClipRun {
    pub(super) fn reset(&mut self) {
        self.scanned_to = 0;
        self.ready.clear();
    }

    pub(super) fn should_scan(&self, index: usize, len: usize) -> bool {
        index >= self.scanned_to && len - index >= MIN_MISSES
    }

    pub(super) fn mesh(&mut self, key: PathMeshKey, path: &Path) -> Option<PreparedMesh> {
        self.ready
            .remove(&key)
            .unwrap_or_else(|| build_mesh(key.kind, path))
    }

    pub(super) fn scan(
        &mut self,
        renderer: &mut WgpuRenderer,
        commands: &[PaintCommand],
        start: usize,
        transforms: &[Transform],
        parent: ClipState,
        scale: f32,
    ) {
        // Bound scouting independently of the number of masks: a single
        // clip may wrap an arbitrarily long document. Stop at a different
        // rendering scope rather than guessing its placement or visibility.
        self.reset();
        self.scanned_to = start;
        let mut jobs = Vec::new();
        let mut seen = incular_core::fast_hash::FastHashSet::default();
        let mut elements = 0;
        let mut local = Vec::new();
        let mut inherited = transforms;
        let mut clips = Vec::new();
        #[cfg(incular_d3d11)]
        let _ = scale;
        for command in commands[start..].iter().take(MAX_DRAWS * 4) {
            let Some(&transform) = local.last().or_else(|| inherited.last()) else {
                break;
            };
            self.scanned_to += 1;
            match command {
                PaintCommand::PushTransform { transform: next } => {
                    local.push(transform.then(*next))
                }
                PaintCommand::PopTransform => {
                    if local.pop().is_none() {
                        inherited = &inherited[..inherited.len() - 1];
                    }
                }
                PaintCommand::PopClip => {
                    if clips.pop().is_none() {
                        break;
                    }
                }
                PaintCommand::PushClipPath {
                    path,
                    fill_rule,
                    coverage,
                    ..
                } => {
                    let current = clips.last().copied().unwrap_or(parent);
                    let depth = stencil_depth(current);
                    if depth == MAX_STENCIL_CLIP_DEPTH {
                        break;
                    }
                    let Some(bounds) = path.tight_bounds() else {
                        break;
                    };
                    let scissor = intersect_clip_with_rect(
                        current,
                        ClipRect::hard(transform.transform_rect_bbox(bounds)),
                    );
                    if scissor == ClipState::Empty {
                        break;
                    }
                    // Exclude shapes the ordinary lowering may resolve
                    // analytically, including isolated soft clip scopes.
                    #[cfg(not(incular_d3d11))]
                    if match coverage {
                        incular_painting::ClipCoverage::HardEdge => {
                            path.axis_aligned_oval_bounds().is_some()
                        }
                        _ => {
                            path.elliptical_rrect_clip().is_some()
                                || super::lowering::AnalyticPathClip::new(
                                    path, *fill_rule, transform, scale,
                                )
                                .is_some()
                        }
                    } {
                        break;
                    }
                    #[cfg(incular_d3d11)]
                    let _ = coverage;
                    clips.push(with_stencil_depth(scissor, depth + 1));
                    let key = PathMeshKey {
                        path: path.id(),
                        kind: PathMeshKind::Fill(*fill_rule),
                    };
                    if renderer.gpu_path_cache.contains_key(&key) || !seen.insert(key) {
                        continue;
                    }
                    elements += path.bez_path().elements().len();
                    if elements > 16384 {
                        break;
                    }
                    jobs.push(Job {
                        path,
                        key,
                        mesh: None,
                    });
                    if jobs.len() == MAX_DRAWS {
                        break;
                    }
                }
                // Balanced pictures are walked separately. Ignore draws
                // which don't affect our stacks; effects and slots end it.
                PaintCommand::Picture { .. }
                | PaintCommand::Rect { .. }
                | PaintCommand::CanvasRect { .. }
                | PaintCommand::CanvasColor { .. }
                | PaintCommand::CanvasShader { .. }
                | PaintCommand::HardEdgeRect { .. }
                | PaintCommand::RRect { .. }
                | PaintCommand::Border { .. }
                | PaintCommand::Image { .. }
                | PaintCommand::LayerImage { .. }
                | PaintCommand::ExternalTexture { .. }
                | PaintCommand::TintedAtlasSprite { .. }
                | PaintCommand::GlyphRun { .. }
                | PaintCommand::ClearGlyphRun { .. }
                | PaintCommand::SolidVertices { .. }
                | PaintCommand::ColoredVertices { .. }
                | PaintCommand::GradientVertices { .. }
                | PaintCommand::StrokePath { .. } => {}
                // A fill before a matching later clip owns that miss.
                PaintCommand::FillPath {
                    path, fill_rule, ..
                }
                | PaintCommand::HardEdgePath {
                    path, fill_rule, ..
                } => {
                    seen.insert(PathMeshKey {
                        path: path.id(),
                        kind: PathMeshKind::Fill(*fill_rule),
                    });
                }
                _ => break,
            }
        }
        if jobs.len() >= MIN_MISSES && elements >= MIN_ELEMENTS {
            renderer.counters.path_worker_tessellations += prepare(&mut jobs, build).len() as u64;
            self.ready.extend(
                jobs.into_iter()
                    .filter_map(|job| job.mesh.map(|mesh| (job.key, mesh))),
            );
        }
    }
}
