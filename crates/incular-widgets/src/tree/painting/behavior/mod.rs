//! Family-local display-list generation.
//!
//! Painting orchestration and painter-order traversal stay in `painting.rs`;
//! this module owns only render-kind-specific local drawing behavior.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaintFamily {
    Visual,
    Content,
    Scrolling,
    ShaderMask,
    Noop,
}

impl PaintFamily {
    fn for_kind(kind: &RenderKind) -> Self {
        match kind {
            RenderKind::Box { .. }
            | RenderKind::Shape { .. }
            | RenderKind::CustomPaint { .. }
            | RenderKind::Colored { .. }
            | RenderKind::Decorated { .. }
            | RenderKind::Banner { .. }
            | RenderKind::Button { .. }
            | RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(_),
            } => Self::Visual,

            RenderKind::Text { .. }
            | RenderKind::SelectableText { .. }
            | RenderKind::SelectionArea
            | RenderKind::SelectionContainer
            | RenderKind::SelectionListener
            | RenderKind::IndexedSemantics
            | RenderKind::SemanticsDebugger { .. }
            | RenderKind::Image { .. }
            | RenderKind::TextField(_) => Self::Content,

            RenderKind::Scroll { .. }
            | RenderKind::SliverViewport { .. }
            | RenderKind::TwoDimensionalScrollView { .. } => Self::Scrolling,
            RenderKind::ShaderMask { .. } => Self::ShaderMask,

            RenderKind::Padding { .. }
            | RenderKind::Constrained { .. }
            | RenderKind::Limited { .. }
            | RenderKind::Overflow { .. }
            | RenderKind::SizedOverflow { .. }
            | RenderKind::Unconstrained { .. }
            | RenderKind::ProxyLayout { .. }
            | RenderKind::Fractional { .. }
            | RenderKind::Baseline { .. }
            | RenderKind::RepaintBoundary
            | RenderKind::ConditionalRepaintBoundary { .. }
            | RenderKind::AnimationTicker { .. }
            | RenderKind::Gesture
            | RenderKind::Align { .. }
            | RenderKind::Flex { .. }
            | RenderKind::Flexible { .. }
            | RenderKind::ListBody { .. }
            | RenderKind::OverflowBar { .. }
            | RenderKind::Wrap { .. }
            | RenderKind::Table { .. }
            | RenderKind::Stack { .. }
            | RenderKind::CustomLayout { .. }
            | RenderKind::LayoutId { .. }
            | RenderKind::Positioned { .. }
            | RenderKind::IndexedStack { .. }
            | RenderKind::ClipRect { .. }
            | RenderKind::ClipRRect { .. }
            | RenderKind::ClipOval { .. }
            | RenderKind::ClipPath { .. }
            | RenderKind::LayoutBuilder
            | RenderKind::Visibility { .. }
            | RenderKind::AspectRatio { .. }
            | RenderKind::SizeObserver { .. }
            | RenderKind::RawScrollbar { .. }
            | RenderKind::ListWheelScrollView { .. }
            | RenderKind::ListWheelViewport { .. }
            | RenderKind::DraggableScrollableSheet { .. }
            | RenderKind::DraggableScrollableActuator { .. }
            | RenderKind::TwoDimensionalViewport { .. }
            | RenderKind::PersistentHeader { .. }
            | RenderKind::Translate { .. }
            | RenderKind::Transform { .. }
            | RenderKind::InlineScale { .. }
            | RenderKind::Scale { .. }
            | RenderKind::Affine { .. }
            | RenderKind::Rotation { .. }
            | RenderKind::FittedBox { .. }
            | RenderKind::Opacity { .. }
            | RenderKind::Blur { .. }
            | RenderKind::ViewportStretch { .. }
            | RenderKind::DropShadow { .. }
            | RenderKind::ImageFilterChain { .. }
            | RenderKind::ColorFiltered { .. }
            | RenderKind::Blend { .. }
            | RenderKind::BackdropFilter { .. }
            | RenderKind::AnnotatedRegion { .. }
            | RenderKind::Leader { .. }
            | RenderKind::Follower { .. } => Self::Noop,
        }
    }
}

mod content;
mod scrolling;
mod shader_mask;
mod visual;

impl WidgetTree {
    pub(super) fn paint_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        size: Size,
        cache: &mut DisplayList,
    ) -> Option<Color> {
        match PaintFamily::for_kind(kind) {
            PaintFamily::Visual => self.paint_visual_kind(id, kind, size, cache),
            PaintFamily::Content => {
                self.paint_content_kind(id, kind, size, cache);
                None
            }
            PaintFamily::Scrolling => {
                self.paint_scrolling_kind(id, kind, size, cache);
                None
            }
            PaintFamily::ShaderMask => {
                self.paint_shader_mask_kind(id, kind, size);
                None
            }
            PaintFamily::Noop => None,
        }
    }
}
