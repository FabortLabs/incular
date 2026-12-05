//! Shared fixtures and inspection helpers for retained-tree tests.

#![allow(dead_code, unused_imports)]

pub(super) use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

pub(super) use incular_core::{Color, Offset, RestorationKey, RestorationScope, Size};
pub(super) use incular_rendering::{DisplayList, PaintCommand};
pub(super) use incular_scroll::ScrollController;
pub(super) use incular_widgets::internal::{
    ActionSurface, CustomScrollView, Sliver, SliverFixedExtentList, SliverList,
    SliverVariedExtentList, Widget, WidgetTree,
};
pub(super) use incular_widgets::{
    AbsorbPointer, DismissDirection, Dismissible, DragTarget, Draggable, Expanded, Flexible,
    GestureDetector, IgnorePointer, IndexedStack, Positioned, SizedBox, Spacer,
};
pub(super) use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct MemoryRestorationBackend(RefCell<BTreeMap<Vec<RestorationKey>, Value>>);

pub(super) fn fixed_sliver_list<W>(
    item_count: usize,
    item_extent: f32,
    controller: ScrollController,
    builder: impl Fn(usize) -> W + 'static,
) -> Widget
where
    W: Into<Widget> + 'static,
{
    CustomScrollView::new(vec![Box::new(SliverFixedExtentList::new(
        item_count,
        item_extent,
        builder,
    )) as Box<dyn Sliver>])
    .controller(controller)
    .into()
}

impl incular_core::RestorationBackend for MemoryRestorationBackend {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.0.borrow().get(path).cloned()
    }

    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.0.borrow_mut().insert(path.to_vec(), value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        self.0.borrow_mut().remove(path);
    }
}

pub(super) fn restoration_key(value: &str) -> RestorationKey {
    RestorationKey::new(value).unwrap()
}

pub(super) fn restoration_scope() -> RestorationScope {
    RestorationScope::root(Rc::new(MemoryRestorationBackend::default()))
        .child_unchecked(restoration_key("window"))
        .child_unchecked(restoration_key("main"))
}

pub(super) fn rect_origins(list: &DisplayList) -> Vec<Offset> {
    let mut transforms = vec![Offset::ZERO];
    let mut origins = Vec::new();
    // Slots placed and clipped-out rects dropped, as a renderer draws.
    let list = visible(list);
    for command in list.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(*transforms.last().unwrap() + transform.translation_offset());
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, .. } | PaintCommand::HardEdgeRect { rect, .. } => {
                origins.push(rect.origin + *transforms.last().unwrap());
            }
            PaintCommand::GlyphRun { .. }
            | PaintCommand::ClearGlyphRun { .. }
            | PaintCommand::PushSurfacePartition { .. }
            | PaintCommand::PopSurfacePartition
            | PaintCommand::Image { .. }
            | PaintCommand::LayerImage { .. }
            | PaintCommand::RRect { .. }
            | PaintCommand::Border { .. }
            | PaintCommand::FillPath { .. }
            | PaintCommand::StrokePath { .. }
            | PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipPath { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PopClip
            | PaintCommand::PushOpacity { .. }
            | PaintCommand::PopOpacity
            | PaintCommand::PushBlur { .. }
            | PaintCommand::PushMorphology { .. }
            | PaintCommand::PushViewportStretch { .. }
            | PaintCommand::PushDropShadow { .. }
            | PaintCommand::PushColorFilter { .. }
            | PaintCommand::PushImageColorFilter { .. }
            | PaintCommand::PushImageOpacity { .. }
            | PaintCommand::PushBlend { .. }
            | PaintCommand::PushShaderMask { .. }
            | PaintCommand::PushBackdropFilter { .. }
            | PaintCommand::PushMatrixFilter { .. }
            | PaintCommand::PushProjectiveTransform { .. }
            | PaintCommand::Picture { .. }
            | PaintCommand::PushSlot { .. }
            | PaintCommand::PopSlot
            | PaintCommand::PopEffect => {}
        }
    }
    origins
}
pub(super) fn glyph_origins(list: &DisplayList) -> Vec<Offset> {
    let mut transforms = vec![Offset::ZERO];
    let mut origins = Vec::new();
    // Expanded lists place slots, as a renderer does.
    let list = list.expanded();
    for command in list.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(*transforms.last().unwrap() + transform.translation_offset());
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::GlyphRun { run, .. } | PaintCommand::ClearGlyphRun { run, .. } => {
                origins.push(run.origin + *transforms.last().unwrap());
            }
            PaintCommand::Rect { .. }
            | PaintCommand::HardEdgeRect { .. }
            | PaintCommand::PushSurfacePartition { .. }
            | PaintCommand::PopSurfacePartition
            | PaintCommand::Image { .. }
            | PaintCommand::LayerImage { .. }
            | PaintCommand::RRect { .. }
            | PaintCommand::Border { .. }
            | PaintCommand::FillPath { .. }
            | PaintCommand::StrokePath { .. }
            | PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipPath { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PopClip
            | PaintCommand::PushOpacity { .. }
            | PaintCommand::PopOpacity
            | PaintCommand::PushBlur { .. }
            | PaintCommand::PushMorphology { .. }
            | PaintCommand::PushViewportStretch { .. }
            | PaintCommand::PushDropShadow { .. }
            | PaintCommand::PushColorFilter { .. }
            | PaintCommand::PushImageColorFilter { .. }
            | PaintCommand::PushImageOpacity { .. }
            | PaintCommand::PushBlend { .. }
            | PaintCommand::PushShaderMask { .. }
            | PaintCommand::PushBackdropFilter { .. }
            | PaintCommand::PushMatrixFilter { .. }
            | PaintCommand::PushProjectiveTransform { .. }
            | PaintCommand::Picture { .. }
            | PaintCommand::PushSlot { .. }
            | PaintCommand::PopSlot
            | PaintCommand::PopEffect => {}
        }
    }
    origins
}
pub(super) fn rrect_origins(list: &DisplayList) -> Vec<Offset> {
    let mut transforms = vec![Offset::ZERO];
    let mut origins = Vec::new();
    // Expanded lists place slots, as a renderer does.
    let list = list.expanded();
    for command in list.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(*transforms.last().unwrap() + transform.translation_offset());
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::RRect { rrect, .. } => {
                origins.push(rrect.rect.origin + *transforms.last().unwrap());
            }
            _ => {}
        }
    }
    origins
}
pub(super) fn box_(key: u64) -> Widget {
    Widget::box_(Size::new(10., 10.), Color::WHITE).with_key(key)
}
pub(super) fn glyph_count(list: &DisplayList) -> usize {
    incular_rendering::expand_pictures(list.commands())
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { run, .. } => Some(run.glyphs.len()),
            _ => None,
        })
        .sum()
}

/// Plays Flutter's `RawScrollbar` fade-in (`_kScrollbarFadeDuration`, 300 ms,
/// widgets/scrollbar.dart): the thumb is transparent at rest and cannot be
/// painted or pressed until the fade has run.
pub(super) fn settle_scrollbar_fade(tree: &mut WidgetTree) {
    let start = std::time::Instant::now();
    tree.pump_scrollbar_fades(start);
    tree.pump_scrollbar_fades(start + std::time::Duration::from_millis(300));
}

/// `list` as a renderer draws it: slots placed (`DisplayList::expanded`) and
/// rects, rounded rects and hard-edge rects that lie wholly outside the
/// active clip dropped. A scene records content around a moving slot's clip
/// so it can scroll in without recording again; this removes that margin.
/// Clips under a transform other than a translation are not tracked.
pub(super) fn visible(list: &DisplayList) -> DisplayList {
    let expanded = list.expanded();
    // World offsets; `None` below a transform other than a translation.
    let mut offsets = vec![Some(Offset::ZERO)];
    // World-space clips; `None` where a clip cannot be placed exactly.
    let mut clips: Vec<Option<incular_core::Rect>> = Vec::new();
    let mut out = DisplayList::new();
    for command in expanded.commands() {
        let offset = *offsets.last().unwrap();
        let place = |rect: incular_core::Rect| {
            offset
                .map(|offset| incular_core::Rect::from_origin_size(rect.origin + offset, rect.size))
        };
        let bounds = match command {
            PaintCommand::PushTransform { transform } => {
                offsets.push(
                    offset
                        .filter(|_| transform.is_translation())
                        .map(|offset| offset + transform.translation_offset()),
                );
                None
            }
            PaintCommand::PopTransform => {
                offsets.pop();
                None
            }
            PaintCommand::PushClip { rect } => {
                clips.push(place(*rect));
                None
            }
            PaintCommand::PushClipRRect { rrect, .. } => {
                clips.push(place(rrect.rect));
                None
            }
            PaintCommand::PushClipOval { .. } | PaintCommand::PushClipPath { .. } => {
                clips.push(None);
                None
            }
            PaintCommand::PopClip => {
                clips.pop();
                None
            }
            PaintCommand::Rect { rect, .. } | PaintCommand::HardEdgeRect { rect, .. } => {
                place(*rect)
            }
            PaintCommand::RRect { rrect, .. } => place(rrect.rect),
            _ => None,
        };
        let clip = clips.iter().rev().find_map(|clip| *clip);
        if let (Some(bounds), Some(clip)) = (bounds, clip)
            && !bounds.intersects(clip)
        {
            continue;
        }
        out.push(command.clone());
    }
    out
}
