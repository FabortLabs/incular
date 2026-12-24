//! Shared annotation geometry and hit order for live and published layer queries.

use incular_core::recursion::with_recursive_tree_stack;
use std::{any::Any, sync::Arc};

use incular_core::{Matrix4, Offset, Point64, Rect, Transform};

use super::{
    AnnotationSearchOptions, FillRule, FlattenedAnnotation, LayerId, LayerKind, LayerTree, Path,
    RRect, clip_world_bounds, leader_world_transform,
};

struct AnnotationPlacement {
    world_to_local: AnnotationInverse,
    region: Option<Rect>,
    options: AnnotationSearchOptions,
    clip: Option<usize>,
    // Index in the temporary pre-order site list; its value is the
    // post-order index of the next enclosing annotation to check.
    parent_site: Option<usize>,
}

struct AnnotationClip {
    world_to_local: AnnotationInverse,
    shape: AnnotationClipShape,
    parent: Option<usize>,
}

enum AnnotationClipShape {
    Rect(Rect),
    RRect(RRect),
    Oval(Rect),
    Path(Arc<Path>, FillRule),
}

/// Affine transforms remain allocation-free. Each real projection owns one
/// shared inverse step, because nested TransformLayers each operate on their
/// child's flattened XY plane, not on one accumulated 3D volume.
#[derive(Clone, Copy)]
struct AnnotationTransform {
    affine: Transform,
    projection: Option<usize>,
}

struct AnnotationProjection {
    parent: AnnotationTransform,
    parent_inverse: AnnotationInverse,
    local_to_parent: Matrix4,
    parent_to_local: Matrix4,
}

struct AnnotationInverse {
    affine: Transform,
    projection: Option<usize>,
}

impl AnnotationTransform {
    fn affine(affine: Transform) -> Self {
        Self {
            affine,
            projection: None,
        }
    }

    fn then(&self, local: Transform) -> Self {
        Self {
            affine: self.affine.then(local),
            projection: self.projection,
        }
    }

    fn projected(
        &self,
        matrix: Matrix4,
        projections: &mut Vec<AnnotationProjection>,
    ) -> Option<Self> {
        if let Some(affine) = matrix.affine_xy_plane() {
            return (matrix.columns()[15] > 0.).then(|| self.then(affine));
        }
        let projection = AnnotationProjection {
            parent: *self,
            parent_inverse: self.inverse()?,
            local_to_parent: matrix,
            parent_to_local: matrix.inverse_xy_plane()?,
        };
        let index = projections.len();
        projections.push(projection);
        Some(Self {
            affine: Transform::IDENTITY,
            projection: Some(index),
        })
    }

    fn inverse(&self) -> Option<AnnotationInverse> {
        Some(AnnotationInverse {
            affine: self.affine.inverse()?,
            projection: self.projection,
        })
    }

    /// Unknown bounds at the camera horizon are not a miss. A query will
    /// still check the exact inverse, local shape and positive visible W.
    fn bounds(&self, local: Rect, projections: &[AnnotationProjection]) -> Option<Rect> {
        let local = self.affine.try_transform_rect_bbox(local)?;
        let Some(index) = self.projection else {
            return Some(local);
        };
        let projection = &projections[index];
        let parent = super::projective::projected_bounds(projection.local_to_parent, local, None)?;
        projection.parent.bounds(parent, projections)
    }
}

impl AnnotationInverse {
    fn point(&self, world: Offset, projections: &[AnnotationProjection]) -> Option<Offset> {
        let local = if self.projection.is_none() {
            self.affine.transform_point(world)
        } else {
            let result = self.precise_point(
                Point64::new(f64::from(world.x), f64::from(world.y)),
                projections,
            )?;
            Offset::new(result.x as f32, result.y as f32)
        };
        (local.x.is_finite() && local.y.is_finite()).then_some(local)
    }

    fn precise_point(
        &self,
        world: Point64,
        projections: &[AnnotationProjection],
    ) -> Option<Point64> {
        let local = if let Some(index) = self.projection {
            let projection = &projections[index];
            let parent = projection
                .parent_inverse
                .precise_point(world, projections)?;
            let matrix = projection.parent_to_local;
            let weights = matrix.columns();
            let w = weights[3] * parent.x + weights[7] * parent.y + weights[15];
            if !w.is_finite() || w <= 0. {
                return None;
            }
            matrix.transform_point(parent)
        } else {
            world
        };
        let [a, b, c, d, tx, ty] = self.affine.to_kurbo().as_coeffs();
        let local = Point64::new(
            a * local.x + c * local.y + tx,
            b * local.x + d * local.y + ty,
        );
        local.is_finite().then_some(local)
    }
}

impl AnnotationClipShape {
    fn contains(&self, point: Offset) -> bool {
        match self {
            Self::Rect(rect) => annotation_rect_contains(*rect, point),
            Self::RRect(rrect) => {
                annotation_rect_contains(rrect.rect, point) && rrect.contains(point)
            }
            Self::Oval(rect) => {
                let local = point - rect.origin;
                let x = 2. * local.x / rect.size.width - 1.;
                let y = 2. * local.y / rect.size.height - 1.;
                x * x + y * y <= 1.
            }
            Self::Path(path, rule) => path.contains(point, *rule),
        }
    }

    fn bounds(&self) -> Option<Rect> {
        match self {
            Self::Rect(rect) | Self::Oval(rect) => Some(*rect),
            Self::RRect(rrect) => Some(rrect.rect),
            Self::Path(path, _) => path.tight_bounds(),
        }
    }
}

/// Preserves an available bound when only one of two shapes is bounded.
/// A finite disjoint intersection is a miss instead of an unknown bound.
fn intersect_bounds(a: Option<Rect>, b: Option<Rect>) -> Option<Option<Rect>> {
    match (a, b) {
        (Some(a), Some(b)) => a.intersection(b).map(Some),
        _ => Some(a.or(b)),
    }
}

#[derive(Default)]
pub(super) struct AnnotationScene {
    space: AnnotationSpace,
    flattened_annotations: Vec<FlattenedAnnotation>,
    annotation_placements: Vec<AnnotationPlacement>,
    annotation_clips: Vec<AnnotationClip>,
    annotation_sites: Vec<usize>,
    projections: Vec<AnnotationProjection>,
    visits: u64,
}

#[derive(Default)]
enum AnnotationSpace {
    #[default]
    World,
    Subtree(Option<(Transform, Transform)>),
}

impl AnnotationScene {
    pub(super) fn for_subtree(parent_world: Option<(Transform, Transform)>) -> Self {
        Self {
            space: AnnotationSpace::Subtree(parent_world),
            ..Self::default()
        }
    }

    pub(super) fn flattened(&self) -> &[FlattenedAnnotation] {
        &self.flattened_annotations
    }

    pub(super) fn clear(&mut self) {
        self.flattened_annotations.clear();
        self.annotation_placements.clear();
        self.annotation_clips.clear();
        self.annotation_sites.clear();
        self.projections.clear();
    }

    fn annotations_hit_clips(&self, mut clip: Option<usize>, point: Offset) -> bool {
        while let Some(index) = clip {
            let current = &self.annotation_clips[index];
            if !current
                .world_to_local
                .point(point, &self.projections)
                .is_some_and(|local| current.shape.contains(local))
            {
                return false;
            }
            clip = current.parent;
        }
        true
    }

    pub(super) fn annotations_at<T: Any>(
        &self,
        point: Offset,
    ) -> impl Iterator<Item = (&T, Offset)> {
        let mut index = Some(0);
        let mut only_ancestors = false;
        std::iter::from_fn(move || {
            while let Some(current) = index {
                let entry = self.flattened_annotations.get(current)?;
                let placement = &self.annotation_placements[current];
                let hit = entry
                    .annotation
                    .downcast_ref::<T>()
                    .filter(|_| {
                        entry
                            .world_bounds
                            .is_none_or(|bounds| bounds.contains(point))
                            && self.annotations_hit_clips(placement.clip, point)
                    })
                    .and_then(|value| {
                        let local = placement.world_to_local.point(point, &self.projections)?;
                        placement
                            .region
                            .is_none_or(|region| annotation_rect_contains(region, local))
                            .then_some((value, local - placement.options.offset))
                    });
                only_ancestors |= hit.is_some() && placement.options.opaque;
                // An opaque hit skips its lower siblings, not the own
                // annotation of any enclosing annotated layer.
                index = if only_ancestors {
                    placement
                        .parent_site
                        .map(|site| self.annotation_sites[site])
                } else {
                    Some(current + 1)
                };
                if hit.is_some() {
                    return hit;
                }
            }
            None
        })
    }

    /// Returns how many layers it visited.
    pub(super) fn collect(
        &mut self,
        tree: &LayerTree,
        id: LayerId,
        world_transform: Transform,
    ) -> u64 {
        let world = AnnotationTransform::affine(world_transform);
        self.visits = 0;
        with_recursive_tree_stack(|| self.collect_transformed(tree, id, &world, None, None));
        self.visits
    }

    fn collect_transformed(
        &mut self,
        tree: &LayerTree,
        id: LayerId,
        world_transform: &AnnotationTransform,
        clip: Option<(Option<Rect>, usize)>,
        parent_site: Option<usize>,
    ) {
        if tree.stack_is_due() {
            return tree
                .regrow(|| self.collect_transformed(tree, id, world_transform, clip, parent_site));
        }
        let Some(layer) = tree.layers.get(id.0) else {
            return;
        };
        // Only publication, which walks the whole scene, marks the paths.
        if matches!(self.space, AnnotationSpace::World) && !layer.leads_to_annotation {
            return;
        }
        self.visits += 1;
        let (kind, children) = (&layer.kind, &layer.children);
        let visit_children = |scene: &mut Self, world: &AnnotationTransform, clip, site| {
            let depth = tree.descend();
            for &child in children.iter().rev() {
                scene.collect_transformed(tree, child, world, clip, site);
            }
            tree.ascend(depth);
        };
        match kind {
            LayerKind::Transform { transform, .. } => {
                let next = world_transform.then(*transform);
                visit_children(self, &next, clip, parent_site);
            }
            LayerKind::ProjectiveTransform { matrix, .. } => {
                if let Some(next) = world_transform.projected(**matrix, &mut self.projections) {
                    visit_children(self, &next, clip, parent_site);
                }
            }
            LayerKind::ClipRect { .. }
            | LayerKind::ClipRRect { .. }
            | LayerKind::ClipOval { .. }
            | LayerKind::ClipRSuperellipse { .. }
            | LayerKind::ClipPath { .. } => {
                let Some(world_to_local) = world_transform.inverse() else {
                    return;
                };
                let shape = match kind {
                    LayerKind::ClipRect { rect, .. } => AnnotationClipShape::Rect(*rect),
                    LayerKind::ClipRRect { rrect, .. } => AnnotationClipShape::RRect(*rrect),
                    LayerKind::ClipOval { rect, .. } => AnnotationClipShape::Oval(*rect),
                    // Flutter searches annotations in the superellipse's
                    // outer rect, including visually clipped corners.
                    LayerKind::ClipRSuperellipse { shape, .. } => {
                        AnnotationClipShape::Rect(shape.rect)
                    }
                    LayerKind::ClipPath {
                        path, fill_rule, ..
                    } => AnnotationClipShape::Path(path.clone(), *fill_rule),
                    _ => unreachable!("this branch only visits clip layers"),
                };
                let world_bounds = if world_transform.projection.is_none() {
                    let Some(world) = clip_world_bounds(kind, world_transform.affine) else {
                        return;
                    };
                    if !(world.size.width > 0. && world.size.height > 0.) {
                        return;
                    }
                    Some(world)
                } else {
                    let Some(local) = shape.bounds() else { return };
                    if !(local.size.width > 0. && local.size.height > 0.) {
                        return;
                    }
                    world_transform.bounds(local, &self.projections)
                };
                // After a reflection two clips can share an included leading
                // edge even if their world bounds only touch. Leave edge
                // ownership to the exact local-space clip checks.
                let Some(bounds) =
                    intersect_bounds(world_bounds, clip.and_then(|(bounds, _)| bounds))
                else {
                    return;
                };
                let parent = clip.map(|(_, index)| index);
                let index = self.annotation_clips.len();
                self.annotation_clips.push(AnnotationClip {
                    world_to_local,
                    shape,
                    parent,
                });
                visit_children(self, world_transform, Some((bounds, index)), parent_site);
            }
            LayerKind::Follower(follower) => {
                if world_transform.projection.is_some() {
                    // The link publishes affine world placement. Unlinked
                    // fallback can remain in this projection; do not invent
                    // affine coordinates for an independently linked plane.
                    if follower.show_when_unlinked
                        && tree.leader_placement(&follower.link).is_none()
                    {
                        visit_children(self, world_transform, clip, parent_site);
                    }
                    return;
                }
                let world_transform = world_transform.affine;
                let next = match self.space {
                    AnnotationSpace::World => tree.follower_transform(world_transform, follower),
                    AnnotationSpace::Subtree(Some((to_world, from_world))) => tree
                        .follower_transform(to_world.then(world_transform), follower)
                        .map(|resolved| from_world.then(resolved)),
                    // A linked leader lives in published scene coordinates.
                    // It cannot be mapped back through a singular ancestry.
                    AnnotationSpace::Subtree(None) => (follower.show_when_unlinked
                        && tree.leader_placement(&follower.link).is_none())
                    .then_some(world_transform),
                };
                let Some(next) = next else {
                    return;
                };
                visit_children(self, &AnnotationTransform::affine(next), clip, parent_site);
            }
            LayerKind::AnnotatedRegion {
                annotation,
                sized,
                size,
            } => {
                let options = tree
                    .annotation_options
                    .get(&id)
                    .copied()
                    .unwrap_or_default();
                let region = sized.then(|| Rect::from_origin_size(options.offset, *size));
                let placement = world_transform.inverse().and_then(|world_to_local| {
                    let world_bounds = if let Some(region) = region {
                        if !(size.width > 0. && size.height > 0.) {
                            return None;
                        }
                        let world = world_transform.bounds(region, &self.projections);
                        if world.is_none() && world_transform.projection.is_none() {
                            return None;
                        }
                        intersect_bounds(world, clip.and_then(|(bounds, _)| bounds))?
                    } else {
                        clip.and_then(|(bounds, _)| bounds)
                    };
                    (options.offset.x.is_finite() && options.offset.y.is_finite())
                        .then_some((world_bounds, world_to_local))
                });
                let site = placement.as_ref().map(|_| {
                    let site = self.annotation_sites.len();
                    self.annotation_sites.push(usize::MAX);
                    site
                });
                // Reverse every sibling list, not just children of an
                // annotated layer. The layer's own value is behind its children.
                visit_children(self, world_transform, clip, site.or(parent_site));
                if let (Some(site), Some((world_bounds, world_to_local))) = (site, placement) {
                    self.annotation_sites[site] = self.flattened_annotations.len();
                    self.flattened_annotations.push(FlattenedAnnotation {
                        annotation: annotation.clone(),
                        world_bounds,
                    });
                    self.annotation_placements.push(AnnotationPlacement {
                        world_to_local,
                        region,
                        options,
                        clip: clip.map(|(_, index)| index),
                        parent_site,
                    });
                }
            }
            LayerKind::Leader { offset, .. } => {
                let next =
                    world_transform.then(leader_world_transform(Transform::IDENTITY, *offset));
                visit_children(self, &next, clip, parent_site);
            }
            LayerKind::Picture { .. }
            | LayerKind::Opacity { .. }
            | LayerKind::ImageOpacity { .. }
            | LayerKind::ProjectiveBandGroup { .. }
            | LayerKind::Blur { .. }
            | LayerKind::Morphology { .. }
            | LayerKind::ViewportStretch { .. }
            | LayerKind::DropShadow { .. }
            | LayerKind::ColorFilter { .. }
            | LayerKind::Blend { .. }
            | LayerKind::ShaderMask { .. }
            | LayerKind::BackdropFilter { .. } => {
                visit_children(self, world_transform, clip, parent_site);
            }
        }
    }
}

fn annotation_rect_contains(rect: Rect, point: Offset) -> bool {
    point.x >= rect.origin.x
        && point.y >= rect.origin.y
        && point.x < rect.origin.x + rect.size.width
        && point.y < rect.origin.y + rect.size.height
}
