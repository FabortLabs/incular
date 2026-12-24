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
            PaintCommand::Rect { rect, .. }
            | PaintCommand::CanvasRect { rect, .. }
            | PaintCommand::HardEdgeRect { rect, .. } => {
                origins.push(rect.origin + *transforms.last().unwrap());
            }
            PaintCommand::GlyphRun { .. }
            | PaintCommand::ClearGlyphRun { .. }
            | PaintCommand::CanvasColor { .. }
            | PaintCommand::CanvasShader { .. }
            | PaintCommand::ClipBacking { .. }
            | PaintCommand::PushSurfacePartition { .. }
            | PaintCommand::PopSurfacePartition
            | PaintCommand::Image { .. }
            | PaintCommand::TintedAtlasSprite { .. }
            | PaintCommand::LayerImage { .. }
            | PaintCommand::ExternalTexture { .. }
            | PaintCommand::RRect { .. }
            | PaintCommand::Border { .. }
            | PaintCommand::SolidVertices { .. }
            | PaintCommand::ColoredVertices { .. }
            | PaintCommand::GradientVertices { .. }
            | PaintCommand::FillPath { .. }
            | PaintCommand::StrokePath { .. }
            | PaintCommand::HardEdgePath { .. }
            | PaintCommand::FilteredPath { .. }
            | PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRectDifference { .. }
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
            | PaintCommand::PushCanvasLayer { .. }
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
            | PaintCommand::CanvasRect { .. }
            | PaintCommand::CanvasColor { .. }
            | PaintCommand::CanvasShader { .. }
            | PaintCommand::HardEdgeRect { .. }
            | PaintCommand::ClipBacking { .. }
            | PaintCommand::PushSurfacePartition { .. }
            | PaintCommand::PopSurfacePartition
            | PaintCommand::Image { .. }
            | PaintCommand::TintedAtlasSprite { .. }
            | PaintCommand::LayerImage { .. }
            | PaintCommand::ExternalTexture { .. }
            | PaintCommand::RRect { .. }
            | PaintCommand::Border { .. }
            | PaintCommand::SolidVertices { .. }
            | PaintCommand::ColoredVertices { .. }
            | PaintCommand::GradientVertices { .. }
            | PaintCommand::FillPath { .. }
            | PaintCommand::StrokePath { .. }
            | PaintCommand::HardEdgePath { .. }
            | PaintCommand::FilteredPath { .. }
            | PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRectDifference { .. }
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
            | PaintCommand::PushCanvasLayer { .. }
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

mod visible;
pub(super) use visible::visible;
