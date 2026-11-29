//! Shared annotation geometry and hit order for live and published layer queries.

use std::{any::Any, sync::Arc};

use incular_core::{Offset, Rect, Transform};

use super::{
    AnnotationSearchOptions, FillRule, FlattenedAnnotation, LayerId, LayerKind, LayerTree, Path,
    RRect, clip_world_bounds, leader_world_transform,
};

struct AnnotationPlacement {
    world_to_local: Transform,
    region: Option<Rect>,
    options: AnnotationSearchOptions,
    clip: Option<usize>,
    // Index in the temporary pre-order site list; its value is the
    // post-order index of the next enclosing annotation to check.
    parent_site: Option<usize>,
}

struct AnnotationClip {
    world_to_local: Transform,
    shape: AnnotationClipShape,
    parent: Option<usize>,
}

enum AnnotationClipShape {
    Rect(Rect),
    RRect(RRect),
    Oval(Rect),
    Path(Arc<Path>, FillRule),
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
}

#[derive(Default)]
pub(super) struct AnnotationScene {
    space: AnnotationSpace,
    flattened_annotations: Vec<FlattenedAnnotation>,
    annotation_placements: Vec<AnnotationPlacement>,
    annotation_clips: Vec<AnnotationClip>,
    annotation_sites: Vec<usize>,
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
    }

    fn annotations_hit_clips(&self, mut clip: Option<usize>, point: Offset) -> bool {
        while let Some(index) = clip {
            let current = &self.annotation_clips[index];
            if !current
                .shape
                .contains(current.world_to_local.transform_point(point))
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
                        let local = placement.world_to_local.transform_point(point);
                        (local.x.is_finite()
                            && local.y.is_finite()
                            && placement
                                .region
                                .is_none_or(|region| annotation_rect_contains(region, local)))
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

    pub(super) fn collect(
        &mut self,
        tree: &LayerTree,
        id: LayerId,
        world_transform: Transform,
        clip: Option<(Rect, usize)>,
        parent_site: Option<usize>,
    ) {
        let Some((kind, children)) = tree.layer(id) else {
            return;
        };
        let visit_children = |scene: &mut Self, world, clip, site| {
            for &child in children.iter().rev() {
                scene.collect(tree, child, world, clip, site);
            }
        };
        match kind {
            LayerKind::Transform { transform, .. } => {
                let next = world_transform.then(*transform);
                visit_children(self, next, clip, parent_site);
            }
            LayerKind::ProjectiveTransform { matrix, .. } => {
                // Annotation placements currently own an affine inverse.
                // Do not publish a false flat hit region for a projective child.
                if let Some(transform) = super::projective::visible_affine(**matrix) {
                    visit_children(self, world_transform.then(transform), clip, parent_site);
                }
            }
            LayerKind::ClipRect { .. }
            | LayerKind::ClipRRect { .. }
            | LayerKind::ClipOval { .. }
            | LayerKind::ClipPath { .. } => {
                let Some(world_to_local) = world_transform.inverse() else {
                    return;
                };
                let Some(world_bounds) = clip_world_bounds(kind, world_transform) else {
                    return;
                };
                if !(world_bounds.size.width > 0. && world_bounds.size.height > 0.) {
                    return;
                }
                // After a reflection two clips can share an included leading
                // edge even if their world bounds only touch. Leave edge
                // ownership to the exact local-space clip checks.
                let (bounds, parent) = if let Some((active, parent)) = clip {
                    let Some(bounds) = active.intersection(world_bounds) else {
                        return;
                    };
                    (bounds, Some(parent))
                } else {
                    (world_bounds, None)
                };
                let shape = match kind {
                    LayerKind::ClipRect { rect, .. } => AnnotationClipShape::Rect(*rect),
                    LayerKind::ClipRRect { rrect, .. } => AnnotationClipShape::RRect(*rrect),
                    LayerKind::ClipOval { rect, .. } => AnnotationClipShape::Oval(*rect),
                    LayerKind::ClipPath {
                        path, fill_rule, ..
                    } => AnnotationClipShape::Path(path.clone(), *fill_rule),
                    _ => unreachable!("this branch only visits clip layers"),
                };
                let index = self.annotation_clips.len();
                self.annotation_clips.push(AnnotationClip {
                    world_to_local,
                    shape,
                    parent,
                });
                visit_children(self, world_transform, Some((bounds, index)), parent_site);
            }
            LayerKind::Follower(follower) => {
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
                visit_children(self, next, clip, parent_site);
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
                        let world = world_transform.try_transform_rect_bbox(region)?;
                        match clip {
                            Some((active, _)) => Some(active.intersection(world)?),
                            None => Some(world),
                        }
                    } else {
                        clip.map(|(bounds, _)| bounds)
                    };
                    (options.offset.x.is_finite() && options.offset.y.is_finite())
                        .then_some((world_bounds, world_to_local))
                });
                let site = placement.map(|_| {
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
                let next = leader_world_transform(world_transform, *offset);
                visit_children(self, next, clip, parent_site);
            }
            LayerKind::Picture { .. }
            | LayerKind::Opacity { .. }
            | LayerKind::ProjectiveBandGroup { .. }
            | LayerKind::Blur { .. }
            | LayerKind::Morphology { .. }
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
