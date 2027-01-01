use std::sync::Arc;

use incular_rendering::{LayerId, LayerImageScene};

use super::*;
use crate::{
    SnapshotMode, SnapshotPainterHandle,
    painting_effects::{SnapshotConfig, default_snapshot_picture},
};

pub(in crate::tree) struct FrozenSnapshot {
    pub(in crate::tree) picture: LayerId,
    image: Arc<LayerImageScene>,
    config: SnapshotConfig,
    destination_size: Size,
}

pub(super) enum SnapshotPaint {
    Live(Option<SnapshotPainterHandle>),
    Capture(SnapshotConfig),
    Retained,
}

pub(in crate::tree) fn configuration(kind: &WidgetKind) -> Option<&SnapshotConfig> {
    match kind {
        WidgetKind::RepaintBoundary { snapshot, .. } => snapshot.as_ref(),
        _ => None,
    }
}

pub(in crate::tree) fn configuration_needs_paint(
    old: Option<&SnapshotConfig>,
    next: Option<&SnapshotConfig>,
) -> bool {
    let (Some(old), Some(next)) = (old, next) else {
        return old.is_some() != next.is_some();
    };
    old.allow != next.allow
        || (old.controller == next.controller && old.revision != next.revision)
        || old.pixel_ratio != next.pixel_ratio
        || old.autoresize != next.autoresize
        || old.mode != next.mode
        || match (&old.painter, &next.painter) {
            (Some(old), Some(next)) => next.should_repaint(old),
            (None, None) => false,
            _ => true,
        }
}

impl WidgetTree {
    pub(in crate::tree) fn rebind_snapshot_controller(
        &mut self,
        id: RenderObjectId,
        old: Option<&SnapshotConfig>,
        next: Option<&SnapshotConfig>,
    ) {
        let (Some(old), Some(next)) = (old, next) else {
            return;
        };
        if old.controller == next.controller || old.allow != next.allow {
            return;
        }
        // Replacing the notification owner with the same policy neither
        // changes the capture nor fires a paint. Future clear now belongs
        // to the new owner, even if no frame paints between the two.
        let rebind = |config: &mut SnapshotConfig| {
            config.controller = next.controller.clone();
            config.revision = next.revision;
        };
        if let Some(snapshot) = self.frozen_snapshots.get_mut(&id) {
            rebind(&mut snapshot.config);
        }
        if let Some(fallback) = self.snapshot_live_fallbacks.get_mut(&id) {
            rebind(fallback);
        }
    }

    pub(in crate::tree) fn snapshot_output_picture(&self, id: RenderObjectId) -> Option<LayerId> {
        if self.frozen_snapshots.is_empty() && self.snapshot_live_pictures.is_empty() {
            return None;
        }
        self.frozen_snapshots
            .get(&id)
            .map(|snapshot| snapshot.picture)
            .or_else(|| self.snapshot_live_pictures.get(&id).copied())
    }

    fn release_live_snapshot_picture(&mut self, id: RenderObjectId) -> bool {
        if let Some(layer) = remove_rare(&mut self.snapshot_live_pictures, &id) {
            self.compositor.remove(layer);
            return true;
        }
        false
    }

    pub(in crate::tree) fn release_frozen_snapshot(&mut self, id: RenderObjectId) -> bool {
        if let Some(old) = remove_rare(&mut self.frozen_snapshots, &id) {
            self.compositor.remove(old.picture);
            return true;
        }
        false
    }

    pub(in crate::tree) fn forget_frozen_snapshot(&mut self, id: RenderObjectId) {
        self.release_frozen_snapshot(id);
        self.release_live_snapshot_picture(id);
        if !self.snapshot_live_fallbacks.is_empty() {
            self.snapshot_live_fallbacks.remove(&id);
        }
        if !self.snapshot_platform_errors.is_empty() {
            self.snapshot_platform_errors.remove(&id);
        }
    }

    pub(super) fn has_snapshot_platform_error(&self) -> bool {
        let root = self.root.and_then(|element| self.render_id(element));
        self.snapshot_platform_errors
            .iter()
            .any(|&render| root.is_some_and(|root| self.snapshot_paint_path_reaches(render, root)))
    }

    /// Tests the active render path, not whether an offstage descriptor
    /// contains a surface. A nested frozen picture has no platform layer.
    fn snapshot_paint_path_reaches(
        &self,
        mut current: RenderObjectId,
        target: RenderObjectId,
    ) -> bool {
        loop {
            let Some(node) = self.renders.get(current.0) else {
                return false;
            };
            if !node.participates_in_paint() || self.hides_render_paint(current, node.object.kind())
            {
                return false;
            }
            if current == target {
                return true;
            }
            let Some(parent) = node.parent else {
                return false;
            };
            if self.frozen_snapshots.contains_key(&parent) || !self.paints_child(parent, current) {
                return false;
            }
            current = parent;
        }
    }

    /// Whether a visible native presentation surface would be missing from
    /// an explicit retained screenshot of this boundary.
    pub fn repaint_boundary_has_native_surface(&self, boundary: ElementId) -> bool {
        self.render_id(boundary)
            .is_some_and(|render| self.has_platform_surface_to_snapshot(render))
    }

    fn has_platform_surface_to_snapshot(&self, boundary: RenderObjectId) -> bool {
        self.tracked.platform_views.iter().copied().any(|element| {
            let Some(entry) = self.elements.get(element.0) else {
                return false;
            };
            let render = entry.render;
            let Some(marker) = crate::platform_view::platform_view_marker(entry.widget.kind())
            else {
                return false;
            };
            marker.presentation
                && self
                    .renders
                    .get(render.0)
                    .is_some_and(|node| node.size.width > 0. && node.size.height > 0.)
                && self.snapshot_paint_path_reaches(render, boundary)
        })
    }

    pub(super) fn begin_snapshot_paint(&mut self, id: RenderObjectId) -> SnapshotPaint {
        if !self.snapshot_platform_errors.is_empty() {
            self.snapshot_platform_errors.remove(&id);
        }
        let Some(element) = self.element_for_render(id) else {
            return SnapshotPaint::Live(None);
        };
        let node = self.render_live(id, "snapshot render remains live");
        let root = node.object.layers.root;
        let size = node.size;
        let paint_dirty = node.dirty.contains(DirtyFlags::PAINT);
        let config = configuration(
            self.element_live(element, "snapshot element remains live")
                .widget
                .kind(),
        )
        .cloned();
        let has_descriptor = config.is_some();
        let painter = config.as_ref().and_then(|config| config.painter.clone());
        let Some(config) = config.filter(|config| config.allow) else {
            if !self.snapshot_live_fallbacks.is_empty() {
                self.snapshot_live_fallbacks.remove(&id);
            }
            let had_frozen = self.release_frozen_snapshot(id);
            let discarded_live = painter.is_none() && self.release_live_snapshot_picture(id);
            let detached_empty = has_descriptor
                && self
                    .compositor
                    .layer(root)
                    .is_some_and(|(_, children)| children.is_empty());
            if had_frozen || detached_empty || discarded_live {
                // An empty enabled snapshot detached its child without
                // creating a resource that would be present here.
                self.sync_render_children(element);
            }
            return SnapshotPaint::Live(painter);
        };

        if size.width <= 0.
            || size.height <= 0.
            || !size.width.is_finite()
            || !size.height.is_finite()
        {
            self.release_frozen_snapshot(id);
            self.release_live_snapshot_picture(id);
            self.compositor.set_children(root, []);
            self.finish_retained_snapshot_paint(id);
            return SnapshotPaint::Retained;
        }

        if let Some(previous) = self.snapshot_live_fallbacks.get_mut(&id) {
            if previous.controller != config.controller || previous.revision == config.revision {
                *previous = config;
                if painter.is_none() && self.release_live_snapshot_picture(id) {
                    self.sync_render_children(element);
                }
                return SnapshotPaint::Live(painter);
            }
            self.snapshot_live_fallbacks.remove(&id);
        }

        if let Some(old) = self.frozen_snapshots.get_mut(&id) {
            let same_controller = old.config.controller == config.controller;
            let valid = (!same_controller || old.config.revision == config.revision)
                && old.config.pixel_ratio == config.pixel_ratio
                && (!config.autoresize || old.image.logical_size() == size);
            if valid {
                let repaint = old.destination_size != size
                    || (paint_dirty && (old.config.painter.is_some() || config.painter.is_some()));
                old.config = config;
                if repaint {
                    old.destination_size = size;
                    let (display, bounds) =
                        image_picture(&old.image, size, old.config.painter.as_ref());
                    self.compositor.update_picture(old.picture, display, bounds);
                }
                self.finish_retained_snapshot_paint(id);
                return SnapshotPaint::Retained;
            }
        }

        self.release_frozen_snapshot(id);
        self.release_live_snapshot_picture(id);
        self.sync_render_children(element);
        SnapshotPaint::Capture(config)
    }

    fn finish_retained_snapshot_paint(&mut self, id: RenderObjectId) {
        let node = self.render_live_mut(id, "snapshot render remains live");
        node.dirty.remove(DirtyFlags::PAINT);
        // Descendants keep their paint bits. Clear/resize/disable will dirty
        // this boundary again and resume them, but ordinary live changes
        // cannot rerun their painters while a snapshot is presented.
        node.subtree_needs_paint = false;
    }

    pub(super) fn finish_snapshot_paint(&mut self, id: RenderObjectId, config: SnapshotConfig) {
        if config.mode != SnapshotMode::Forced && self.has_platform_surface_to_snapshot(id) {
            match config.mode {
                SnapshotMode::Normal => {
                    self.snapshot_platform_errors.insert(id);
                }
                SnapshotMode::Permissive => {
                    let painter = config.painter.clone();
                    self.snapshot_live_fallbacks.insert(id, config);
                    if let Some(painter) = painter {
                        self.paint_snapshot_live(id, &painter);
                    }
                }
                SnapshotMode::Forced => unreachable!(),
            }
            return;
        }
        let node = self.render_live(id, "snapshot render remains live");
        let size = node.size;
        let root = node.object.layers.root;
        let bounds = Rect::from_origin_size(Offset::ZERO, size);
        let Some(image) = self
            .compositor
            .record_offset_layer_for_image(root, bounds, config.pixel_ratio)
            .map(Arc::new)
        else {
            return;
        };
        let (display, bounds) = image_picture(&image, size, config.painter.as_ref());
        let picture = self.compositor.create_picture(display, bounds);
        self.compositor.set_children(root, [picture]);
        self.frozen_snapshots.insert(
            id,
            FrozenSnapshot {
                picture,
                image,
                config,
                destination_size: size,
            },
        );
    }
    /// Invoke the live delegate before capturing any child commands. A
    /// painter can omit the child entirely or reuse its recorded output.
    pub(super) fn paint_snapshot_live(
        &mut self,
        id: RenderObjectId,
        painter: &SnapshotPainterHandle,
    ) {
        let node = self.render_live(id, "live snapshot render remains live");
        let root = node.object.layers.root;
        let size = node.size;
        let element = self
            .element_for_render(id)
            .expect("snapshot render has a mounted element");
        if size.width <= 0.
            || size.height <= 0.
            || !size.width.is_finite()
            || !size.height.is_finite()
        {
            self.release_live_snapshot_picture(id);
            self.compositor.set_children(root, []);
            self.finish_retained_snapshot_paint(id);
            return;
        }
        let previous_picture = self.snapshot_live_pictures.remove(&id);
        let mut recorded: Option<DisplayList> = None;
        let mut paint_child = || {
            if let Some(recorded) = &recorded {
                return recorded.clone();
            }
            self.sync_render_children(element);
            let children =
                visible_paint_children(self.render_live(id, "live snapshot render remains live"))
                    .to_vec();
            for child in children {
                self.paint_render(child);
            }
            let bounds = Rect::from_origin_size(Offset::ZERO, size);
            let display = self
                .compositor
                .record_offset_layer_for_image(root, bounds, 1.)
                .map_or_else(DisplayList::new, |scene| scene.display_list().clone());
            recorded = Some(display.clone());
            display
        };
        let result = painter.paint(size, &mut paint_child);
        let bounds = painted_bounds(result.commands(), size);
        let picture = if let Some(picture) = previous_picture {
            self.compositor
                .update_picture_if_changed(picture, &result, bounds);
            picture
        } else {
            self.compositor.create_picture(result, bounds)
        };
        self.compositor.set_children(root, [picture]);
        self.snapshot_live_pictures.insert(id, picture);
        self.finish_retained_snapshot_paint(id);
    }
}

fn image_picture(
    image: &Arc<LayerImageScene>,
    size: Size,
    painter: Option<&SnapshotPainterHandle>,
) -> (DisplayList, Rect) {
    if let Some(painter) = painter {
        let display = painter.paint_snapshot(size, image);
        let bounds = painted_bounds(display.commands(), size);
        (display, bounds)
    } else {
        (
            default_snapshot_picture(size, image.clone()),
            Rect::from_origin_size(Offset::ZERO, size),
        )
    }
}
