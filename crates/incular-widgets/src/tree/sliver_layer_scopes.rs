//! A sliver effect owns one retained layer per consecutive paint scope,
//! not a clip or opacity isolation per materialized row.

use super::*;
use crate::scrolling::sliver_clip::SliverClipShape;
use crate::scrolling::sliver_layer::{SliverLayerKey, SliverLayerPlacement};
use incular_core::reactivity::Subscription;
use incular_rendering::{FillRule, LayerId, LayerKind, LayerTree};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct SliverLayerScopes {
    layers: HashMap<(SliverLayerKey, usize), LayerId>,
    listeners: HashMap<u64, Subscription>,
}

impl SliverLayerScopes {
    pub(super) fn remove_all(self, compositor: &mut LayerTree) {
        for layer in self.layers.into_values() {
            compositor.remove(layer);
        }
    }
}

struct PendingScope {
    placement: SliverLayerPlacement,
    children: Vec<LayerId>,
    segment: usize,
}

fn finish(
    active: &mut Vec<PendingScope>,
    root: &mut Vec<LayerId>,
    layers: &mut SliverLayerScopes,
    previous: &mut SliverLayerScopes,
    compositor: &mut LayerTree,
) {
    let Some(PendingScope {
        placement,
        children,
        segment,
    }) = active.pop()
    else {
        return;
    };
    let k = (placement.key(), segment);
    let layer = match placement {
        SliverLayerPlacement::Opacity(opacity) => {
            if let Some(layer) = previous.layers.remove(&k) {
                compositor.update_opacity(layer, opacity.alpha);
                layer
            } else {
                compositor.create_opacity(opacity.alpha)
            }
        }
        SliverLayerPlacement::Clip(placement) => {
            let mut reuse = |compatible: fn(&LayerKind) -> bool| {
                let id = *previous.layers.get(&k)?;
                let (kind, _) = compositor.layer(id)?;
                if compatible(kind) {
                    previous.layers.remove(&k)
                } else {
                    None
                }
            };
            match placement.shape {
                SliverClipShape::Rect(rect) => {
                    if let Some(layer) = reuse(|kind| matches!(kind, LayerKind::ClipRect { .. })) {
                        compositor.update_clip(layer, rect);
                        compositor.update_clip_rect_coverage(layer, placement.coverage);
                        layer
                    } else {
                        compositor.create_clip_rect_with_coverage(rect, placement.coverage)
                    }
                }
                SliverClipShape::RRect(rrect) if rrect.radii.has_elliptical_corners() => {
                    let path = std::sync::Arc::new(rrect.to_path());
                    let fill = FillRule::NonZero;
                    if let Some(layer) = reuse(|kind| matches!(kind, LayerKind::ClipPath { .. })) {
                        compositor.update_clip_path(layer, path, fill);
                        compositor.update_clip_path_coverage(layer, placement.coverage);
                        layer
                    } else {
                        compositor.create_clip_path_with_coverage(path, fill, placement.coverage)
                    }
                }
                SliverClipShape::RRect(rrect) => {
                    let rrect = incular_rendering::RRect::new(
                        rrect.rect,
                        rrect.radii.to_corner_radii(),
                    );
                    if let Some(layer) = reuse(|kind| matches!(kind, LayerKind::ClipRRect { .. })) {
                        compositor.update_clip_rrect(layer, rrect);
                        compositor.update_clip_rrect_coverage(layer, placement.coverage);
                        layer
                    } else {
                        compositor.create_clip_rrect_with_coverage(rrect, placement.coverage)
                    }
                }
            }
        }
    };
    compositor.set_children(layer, children);
    layers.layers.insert(k, layer);
    active
        .last_mut()
        .map_or(root, |p| &mut p.children)
        .push(layer);
}

impl WidgetTree {
    pub(super) fn arrange_sliver_layer_scopes(
        &mut self,
        owner: ElementId,
        renders: &[RenderObjectId],
        ordered_layers: Vec<LayerId>,
    ) -> Vec<LayerId> {
        let sources = renders
            .iter()
            .filter_map(|id| {
                let node = self.renders.get(id.0)?;
                let clips = node.parent_sliver_layers.as_ref()?;
                (!node.parked).then(|| (node.object.layers.root, (clips.clone(), node.offset)))
            })
            .collect::<HashMap<_, _>>();
        let mut previous = self
            .element_live_mut(owner, "sliver layer scope owner")
            .scrolling_state_mut()
            .sliver_layer_scopes
            .take()
            .map(|b| *b)
            .unwrap_or_default();
        if sources.is_empty() {
            previous.remove_all(&mut self.compositor);
            return ordered_layers;
        }

        let mut layers = SliverLayerScopes::default();
        for (clips, _) in sources.values() {
            for clip in clips.iter() {
                let Some(source) = clip.dependency() else {
                    continue;
                };
                layers.listeners.entry(source.id()).or_insert_with(|| {
                    if let Some(existing) = previous.listeners.remove(&source.id()) {
                        return existing;
                    }
                    let updates =
                        Rc::downgrade(self.sliver_reclips.get_or_insert_with(Default::default));
                    source.subscribe(owner, move || {
                        if let Some(updates) = updates.upgrade()
                            && updates.borrow_mut().insert(owner)
                        {
                            incular_animation::schedule_frame();
                        }
                    })
                });
            }
        }
        let mut seen = HashMap::<SliverLayerKey, usize>::new();
        let mut root = Vec::new();
        let mut active = Vec::<PendingScope>::new();
        for layer in ordered_layers {
            let (clips, origin) = sources
                .get(&layer)
                .map_or((&[][..], Offset::ZERO), |(clips, offset)| {
                    (clips.as_ref(), *offset)
                });
            let shared = active
                .iter()
                .zip(clips)
                .take_while(|(a, b)| a.placement.key() == b.key())
                .count();
            while active.len() > shared {
                finish(
                    &mut active,
                    &mut root,
                    &mut layers,
                    &mut previous,
                    &mut self.compositor,
                );
            }
            for clip in &clips[shared..] {
                let next = seen.entry(clip.key()).or_default();
                let placement = clip.in_parent_space(origin);
                active.push(PendingScope {
                    placement,
                    children: Vec::new(),
                    segment: *next,
                });
                *next += 1;
            }
            active
                .last_mut()
                .map_or(&mut root, |p| &mut p.children)
                .push(layer);
        }
        while !active.is_empty() {
            finish(
                &mut active,
                &mut root,
                &mut layers,
                &mut previous,
                &mut self.compositor,
            );
        }
        previous.remove_all(&mut self.compositor);
        self.element_live_mut(owner, "sliver layer scope owner")
            .scrolling_state_mut()
            .sliver_layer_scopes = Some(Box::new(layers));
        root
    }

    pub(super) fn sliver_layer_scopes_present(&self, owner: ElementId) -> bool {
        self.has_sliver_layer_scopes(owner)
            || self.elements.get(owner.0).is_some_and(|element| {
                matches!(element.widget.kind(), WidgetKind::SliverViewport { .. })
                    && element.children.iter().any(|child| {
                        self.render_id(*child)
                            .and_then(|render| self.renders.get(render.0))
                            .is_some_and(|node| node.parent_sliver_layers.is_some())
                    })
            })
    }

    pub(super) fn has_sliver_layer_scopes(&self, owner: ElementId) -> bool {
        self.elements.get(owner.0).is_some_and(|entry| {
            entry
                .scrolling_state
                .as_ref()
                .is_some_and(|s| s.sliver_layer_scopes.is_some())
        })
    }
}

impl WidgetTree {
    pub(super) fn flush_sliver_reclips(&mut self) -> bool {
        let Some(updates) = &self.sliver_reclips else {
            return false;
        };
        if updates.borrow().is_empty() {
            return false;
        }
        let pending = std::mem::take(&mut *updates.borrow_mut());
        let mut changed = false;
        for owner in pending {
            if self.has_sliver_layer_scopes(owner) {
                self.sync_render_children(owner);
                if let Some(render) = self.render_id(owner) {
                    self.mark_render_semantics(render, SemanticsDirty::Subtree);
                }
                changed = true;
            }
        }
        if changed {
            self.input.hover_hit_revision = self.input.hover_hit_revision.wrapping_add(1);
        }
        changed
    }
}
