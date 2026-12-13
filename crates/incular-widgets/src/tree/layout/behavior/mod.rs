//! Family-local retained layout behavior.
//!
//! The dispatcher is intentionally exhaustive and algorithm-free. Individual
//! families own their layout algorithms while `WidgetTree` retains scheduling,
//! recursion protection, cache management, and topology ownership.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutFamily {
    Core,
    Sliver,
    Containers,
    Text,
    Scrolling,
    Effects,
}

impl LayoutFamily {
    fn for_kind(kind: &RenderKind) -> Self {
        match kind {
            RenderKind::Box { .. }
            | RenderKind::Shape { .. }
            | RenderKind::CustomPaint { .. }
            | RenderKind::Colored { .. }
            | RenderKind::Decorated { .. }
            | RenderKind::Banner { .. }
            | RenderKind::Button { .. }
            | RenderKind::Padding { .. }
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
            | RenderKind::SelectionArea
            | RenderKind::SelectionContainer
            | RenderKind::SelectionListener
            | RenderKind::IndexedSemantics
            | RenderKind::SemanticsDebugger { .. }
            | RenderKind::PersistentHeader { .. } => Self::Core,

            RenderKind::SliverViewport { .. } => Self::Sliver,

            RenderKind::Align { .. }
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
            | RenderKind::SizeObserver { .. } => Self::Containers,

            RenderKind::Text { .. }
            | RenderKind::SelectableText { .. }
            | RenderKind::Image { .. }
            | RenderKind::TextField(_) => Self::Text,

            RenderKind::Scroll { .. }
            | RenderKind::RawScrollbar { .. }
            | RenderKind::ListWheelScrollView { .. }
            | RenderKind::ListWheelViewport { .. }
            | RenderKind::DraggableScrollableSheet { .. }
            | RenderKind::DraggableScrollableActuator { .. }
            | RenderKind::TwoDimensionalScrollView { .. }
            | RenderKind::TwoDimensionalViewport { .. } => Self::Scrolling,

            RenderKind::Translate { .. }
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
            | RenderKind::ShaderMask { .. }
            | RenderKind::BackdropFilter { .. }
            | RenderKind::AnnotatedRegion { .. }
            | RenderKind::Leader { .. }
            | RenderKind::Follower { .. } => Self::Effects,
        }
    }
}
mod containers;
mod core;
mod effects;
mod scrolling;
mod sliver;
mod text;
pub(super) use text::shape_render_paragraph;

impl WidgetTree {
    pub(super) fn layout_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        match LayoutFamily::for_kind(kind) {
            LayoutFamily::Core => self.layout_core_kind(id, kind, children, constraints),
            LayoutFamily::Sliver => self.layout_sliver_kind(id, kind, children, constraints),
            LayoutFamily::Containers => self.layout_container_kind(id, kind, children, constraints),
            LayoutFamily::Text => self.layout_text_kind(id, kind, children, constraints),
            LayoutFamily::Scrolling => self.layout_scrolling_kind(id, kind, children, constraints),
            LayoutFamily::Effects => self.layout_effect_kind(id, kind, children, constraints),
        }
    }
}
