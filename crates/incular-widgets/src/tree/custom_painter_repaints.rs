//! Optional painter notifications invalidate only the mounted picture.

use super::*;
use incular_core::reactivity::{DependencySource, Subscription};

struct PainterSubscriptions {
    sources: [Option<u64>; 2],
    _handles: [Option<Subscription>; 2],
}

#[derive(Default)]
pub(super) struct CustomPainterRepaints {
    pending: Rc<RefCell<FastHashMap<RenderObjectId, u8>>>,
    listeners: FastHashMap<RenderObjectId, PainterSubscriptions>,
}

fn repaint_sources(kind: &RenderKind) -> [Option<DependencySource>; 2] {
    match kind {
        RenderKind::Colored { color, .. } => [color.repaint_source(), None],
        RenderKind::CustomPaint {
            painter: Some(painter),
            ..
        } => [painter.repaint_source(), None],
        RenderKind::TextField(field) => field.painters.as_ref().map_or([None, None], |painters| {
            [
                painters.background.as_ref().and_then(|p| p.source()),
                painters.foreground.as_ref().and_then(|p| p.source()),
            ]
        }),
        _ => [None, None],
    }
}

impl CustomPainterRepaints {
    pub(super) fn has_pending(&self) -> bool {
        !self.pending.borrow().is_empty()
    }
}

impl WidgetTree {
    pub(super) fn sync_custom_painter_repaint(&mut self, render: RenderObjectId) {
        let mut sources = self
            .renders
            .get(render.0)
            .map_or([None, None], |render| repaint_sources(render.object.kind()));
        if !self.snapshot_boundaries.is_empty() && self.snapshot_boundaries.contains(&render) {
            sources[0] = self
                .element_for_render(render)
                .and_then(|element| self.elements.get(element.0))
                .and_then(|element| super::painting::snapshot::configuration(element.widget.kind()))
                .and_then(|config| config.painter.as_ref())
                .map(crate::SnapshotPainterHandle::repaint_source);
        }
        let ids = sources
            .each_ref()
            .map(|source| source.as_ref().map(DependencySource::id));
        if ids == [None, None] {
            if let Some(state) = &mut self.custom_painter_repaints {
                state.listeners.remove(&render);
                state.pending.borrow_mut().remove(&render);
            }
            return;
        }
        let state = self
            .custom_painter_repaints
            .get_or_insert_with(Default::default);
        if state
            .listeners
            .get(&render)
            .is_some_and(|old| old.sources == ids)
        {
            return;
        }
        let shared = ids[0].is_some() && ids[0] == ids[1];
        if shared {
            // One source can drive both logical passes.
            sources[1] = None;
        }
        let mut sources = sources.into_iter().enumerate();
        let subscriptions = std::array::from_fn(|_| {
            let (slot, source) = sources.next().expect("two supported painter slots");
            source.map(|source| {
                let pending = Rc::downgrade(&state.pending);
                let changed = if shared { 0b11 } else { 1 << slot };
                source.subscribe(render, move || {
                    if let Some(pending) = pending.upgrade() {
                        let mut pending = pending.borrow_mut();
                        let first = !pending.contains_key(&render);
                        *pending.entry(render).or_insert(0) |= changed;
                        drop(pending);
                        if first {
                            incular_animation::schedule_frame();
                        }
                    }
                })
            })
        });
        state.listeners.insert(
            render,
            PainterSubscriptions {
                sources: ids,
                _handles: subscriptions,
            },
        );
    }

    pub(super) fn detach_custom_painter_repaint(&mut self, render: RenderObjectId) {
        if let Some(state) = &mut self.custom_painter_repaints {
            state.listeners.remove(&render);
            state.pending.borrow_mut().remove(&render);
        }
    }

    pub(super) fn flush_custom_painter_repaints(&mut self) -> bool {
        let Some(state) = &self.custom_painter_repaints else {
            return false;
        };
        if !state.has_pending() {
            return false;
        }
        let pending = std::mem::take(&mut *state.pending.borrow_mut());
        let mut any = false;
        for (render, slots) in pending {
            if let Some(node) = self.renders.get_mut(render.0)
                && (matches!(
                    node.object.kind(),
                    RenderKind::Colored { .. }
                        | RenderKind::CustomPaint { .. }
                        | RenderKind::TextField(_)
                ) || self.snapshot_boundaries.contains(&render))
            {
                if let Some(recording) = node
                    .text_field_state_mut()
                    .and_then(|state| state.editable_paint.as_mut())
                {
                    recording.pending |= slots;
                } else {
                    // An unpainted editor or ordinary CustomPaint needs its initial picture.
                    node.dirty.insert(DirtyFlags::PAINT);
                }
                self.propagate_subtree_paint(render);
                any = true;
            }
        }
        any
    }
}
