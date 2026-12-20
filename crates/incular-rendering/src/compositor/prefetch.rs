//! Pictures a flatten culls just outside a clip, published with the scene
//! ([`DisplayList::prefetch_pictures`]) so renderers can prepare them
//! before they scroll into view.
//!
//! Scrolling content is built and laid out ahead of the viewport (Flutter's
//! cache extent), but a flatten culls whatever its clip hides, so a renderer
//! first meets a row's glyphs in the frame that shows it and has to
//! rasterize them there. Handing the culled neighbours over lets that work
//! happen in earlier frames instead.

use super::*;
use crate::display_list::PrefetchPicture;

/// How far outside a clip, in logical pixels, culled content is still
/// handed out: Flutter's `RenderAbstractViewport.defaultCacheExtent`, the
/// margin scrolling lists build their children ahead by.
pub const PREFETCH_MARGIN: f32 = 250.;

/// Pictures one flatten hands out at most. A list's cache extent holds a
/// few rows on each side; this bounds the walk for anything larger.
const PREFETCH_LIMIT: usize = 64;

/// Layers below this depth are not searched.
const PREFETCH_DEPTH: u32 = 32;

/// `clip` grown by [`PREFETCH_MARGIN`] on every side.
fn prefetch_bounds(clip: Rect) -> Rect {
    Rect::from_origin_size(
        Offset::new(
            clip.origin.x - PREFETCH_MARGIN,
            clip.origin.y - PREFETCH_MARGIN,
        ),
        Size::new(
            clip.size.width + PREFETCH_MARGIN * 2.,
            clip.size.height + PREFETCH_MARGIN * 2.,
        ),
    )
}

/// Position of the viewport along the list, in child order. Keep the last
/// direction when a stationary list re-flattens: changing the order then
/// would discard the renderer's partially completed prefetch cursor.
#[derive(Debug, Default)]
pub(super) struct Prediction {
    previous: Option<(f64, f32, f64)>,
    before_first: bool,
}

impl Prediction {
    fn update(&mut self, order: ListOrder, world: Transform, clip: Rect) -> bool {
        let [a, _, _, d, x, y] = world.coefficients();
        let (scale, translation) = match order.axis {
            Axis::Horizontal => (a, x),
            Axis::Vertical => (d, y),
        };
        let (offset, size) = match order.axis {
            Axis::Horizontal => (clip.origin.x, clip.size.width),
            Axis::Vertical => (clip.origin.y, clip.size.height),
        };
        // Compare relative motion, not layer translation alone: a list and
        // its clip moving together did not scroll. Mirroring the transform
        // and reversing the child order are independent flips.
        let position = (f64::from(offset) - translation)
            * if order.descending {
                -scale.signum()
            } else {
                scale.signum()
            };
        self.before_first = match self.previous {
            Some((last, old_size, old_scale)) if old_size == size && old_scale == scale => {
                position < last || (position == last && self.before_first)
            }
            _ => false,
        };
        self.previous = Some((position, size, scale));
        self.before_first
    }
}

impl LayerTree {
    /// Notes the pictures of `id`'s subtree, drawn under `parent_world`,
    /// that this flatten culled against `clip` but that lie within
    /// [`PREFETCH_MARGIN`] of it. `placed` is the subtree's bounds as the
    /// cull placed them (`None` when it paints nothing): a subtree far from
    /// the clip, as most of a long list is, is dismissed by that one test.
    /// Images recorded for capture prepare nothing: they are rasterized
    /// once.
    pub(super) fn note_prefetch(
        &mut self,
        id: LayerId,
        parent_world: Transform,
        clip: Rect,
        placed: Option<Rect>,
    ) {
        let near = prefetch_bounds(clip);
        if self.prefetching() && placed.is_some_and(|placed| near.intersects(placed)) {
            self.collect_prefetch(id, parent_world, near, 0);
        }
    }

    /// Notes the indexed children of `id` that this flatten culled against
    /// `clip`, having drawn those in `drawn`, and that lie near the clip.
    pub(super) fn note_prefetch_children(
        &mut self,
        id: LayerId,
        world: Transform,
        clip: Rect,
        drawn: &std::ops::Range<usize>,
    ) -> Option<usize> {
        if !self.prefetching() {
            return None;
        }
        let near = prefetch_bounds(clip);
        let reach = self.visible_children(id, world, near)?;
        // Slot promotion grows the cull clip symmetrically. It is not
        // a resize and must not reverse the prediction.
        let viewport = self.slots.reported_clip(Some(clip)).unwrap_or(clip);
        let content = self.layers.get_mut(id.0)?.content.as_deref_mut()?;
        let order = content.order?;
        let before_first = content.prediction.update(order, world, viewport);
        let before = reach.start..drawn.start.max(reach.start);
        let after = drawn.end.min(reach.end)..reach.end;
        // Take the approaching side first, nearest to farthest. Stop at
        // the cap without copying an arbitrarily large margin of tiny rows
        // into the child stack. This walk never mutates the child list.
        'sides: for previous in [before_first, !before_first] {
            let range = if previous { &before } else { &after };
            for index in 0..range.len() {
                if !self.prefetching() {
                    break 'sides;
                }
                let at = if previous {
                    range.end - 1 - index
                } else {
                    range.start + index
                };
                let child = self.layers.get(id.0).expect("indexed layer").children[at];
                self.collect_prefetch(child, world, near, 0);
            }
        }
        // The conservative index may include a row precisely touching
        // the clip. Its actual cull happens later during the child walk.
        if before_first {
            Some(0)
        } else {
            drawn.len().checked_sub(1)
        }
    }

    /// Give the approaching boundary child first refusal, even when the
    /// margin already filled the cap. Preserve normal paint order and
    /// restore the reserved slot when that child has no culled pictures.
    pub(super) fn flatten_predicted_edge(
        &mut self,
        child: LayerId,
        world: Transform,
        clip: Option<Rect>,
        out: &mut DisplayList,
        start: usize,
    ) {
        let spare = (self.prefetch.len() == PREFETCH_LIMIT && start < PREFETCH_LIMIT)
            .then(|| self.prefetch.pop().expect("full prefetch set"));
        let old = self.prefetch.len();
        self.flatten_layer(child, world, clip, out);
        let added = self.prefetch.len() - old;
        if added != 0 {
            self.prefetch[start..].rotate_right(added);
        } else if let Some(last) = spare {
            self.prefetch.push(last);
        }
    }

    /// Publishes this flatten's prefetch set with the scene. An unchanged
    /// set keeps its slice, so a renderer resumes preparing it instead of
    /// starting over. A changed one is written into the slice published
    /// before last when its readers have let go and it has the same length,
    /// so scrolling, which moves the placements every frame, allocates
    /// nothing. The current slice is never rewritten: one address never
    /// names two different sets in consecutive scenes.
    pub(super) fn publish_prefetch(&mut self) {
        let held = self.prefetch_published.as_deref().unwrap_or_default();
        let unchanged = held.len() == self.prefetch.len()
            && held.iter().zip(&self.prefetch).all(|(held, new)| {
                std::ptr::eq(held.picture().display_list(), new.picture().display_list())
                    && held.transform() == new.transform()
            });
        if !unchanged {
            let mut next = self.prefetch_spare.take();
            match next.as_mut().and_then(Arc::get_mut) {
                Some(spare) if spare.len() == self.prefetch.len() => {
                    spare.clone_from_slice(&self.prefetch);
                }
                _ => next = (!self.prefetch.is_empty()).then(|| self.prefetch.as_slice().into()),
            }
            self.prefetch_spare = std::mem::replace(&mut self.prefetch_published, next);
        }
        self.flatten_published
            .set_prefetch_pictures(self.prefetch_published.clone());
        self.prefetch.clear();
    }

    fn prefetching(&self) -> bool {
        !self.recording_layer_image && self.prefetch.len() < PREFETCH_LIMIT
    }

    fn collect_prefetch(&mut self, id: LayerId, world: Transform, near: Rect, depth: u32) {
        if self.prefetch.len() >= PREFETCH_LIMIT || depth > PREFETCH_DEPTH {
            return;
        }
        let super::CullBounds {
            bounds, cullable, ..
        } = self.cull_bounds(id);
        let outside = bounds.is_none_or(|bounds| {
            world
                .try_transform_rect_bbox(bounds)
                .is_none_or(|placed| !near.intersects(placed))
        });
        if cullable && outside {
            return;
        }
        let Some(layer) = self.layers.get(id.0) else {
            return;
        };
        let child_world = match &layer.kind {
            LayerKind::Picture {
                display_list,
                bounds,
            } => {
                let near_enough = world
                    .try_transform_rect_bbox(*bounds)
                    .is_some_and(|placed| near.intersects(placed));
                if near_enough && !display_list.is_empty() && !display_list.has_pictures() {
                    let picture = crate::PictureRef::new(Arc::clone(display_list), id);
                    self.prefetch.push(PrefetchPicture::new(picture, world));
                }
                world
            }
            LayerKind::Transform {
                transform,
                sampling: None,
            } => world.then(*transform),
            LayerKind::Leader { offset, .. } => world.then(Transform::translation(*offset)),
            // Content these place by state the walk does not follow, or
            // draws through a texture of its own, is prepared when shown.
            LayerKind::Transform { .. }
            | LayerKind::ProjectiveTransform { .. }
            | LayerKind::ProjectiveBandGroup { .. }
            | LayerKind::Follower(_)
            | LayerKind::BackdropFilter { .. }
            | LayerKind::Morphology { .. }
            | LayerKind::ViewportStretch { .. }
            | LayerKind::Blur { .. } => return,
            _ => world,
        };
        if layer.children.is_empty() {
            return;
        }
        self.visit_children(id, false, |tree, child| {
            tree.collect_prefetch(child, child_world, near, depth + 1);
        });
    }
}
