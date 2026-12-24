use super::super::*;
use crate::tree::widget::LoweringFamily;

#[doc(hidden)]
pub fn render_kind(widget: &Widget, context: &DependencyContext) -> RenderKind {
    match widget.kind().structure().lowering_family {
        LoweringFamily::Visual => lower_visual(widget, context),
        LoweringFamily::Layout => lower_layout(widget, context),
        LoweringFamily::Scrolling => lower_scrolling(widget, context),
        LoweringFamily::Effects => lower_effects(widget, context),
    }
}

/// Whether [`render_kind`] reads something from its context, or a bound
/// property, for this widget. Many never do, whatever their fields hold, and
/// others only to resolve a value given in reading direction. Kinds not
/// looked at here count as reading.
pub(in crate::tree) fn reads_context(widget: &Widget) -> bool {
    use crate::AlignmentGeometry;
    match widget.kind() {
        WidgetKind::LayoutBuilder { .. }
        | WidgetKind::Limited { .. }
        | WidgetKind::Flexible { .. }
        | WidgetKind::Positioned { .. }
        | WidgetKind::LayoutId { .. }
        | WidgetKind::AspectRatio { .. }
        | WidgetKind::Gesture { .. }
        | WidgetKind::RawInput { .. }
        | WidgetKind::IgnorePointer { .. }
        | WidgetKind::AbsorbPointer { .. }
        | WidgetKind::Visibility { .. }
        | WidgetKind::ProxyLayout { .. }
        | WidgetKind::RepaintBoundary { .. }
        | WidgetKind::AnimationTicker { .. } => false,
        WidgetKind::Constrained { constraints, .. } => constraints.source().is_some(),
        WidgetKind::Padding {
            padding,
            custom_border,
            ..
        } => {
            custom_border.is_some()
                || !matches!(padding, incular_config::EdgeInsetsGeometry::Physical(_))
        }
        WidgetKind::Align { alignment, .. } => !matches!(alignment, AlignmentGeometry::Physical(_)),
        WidgetKind::Stack { alignment, .. } => {
            !matches!(alignment, Some(AlignmentGeometry::Physical(_)))
        }
        WidgetKind::Flex { text_direction, .. } | WidgetKind::Wrap { text_direction, .. } => {
            text_direction.is_none()
        }
        WidgetKind::Decorated {
            resolve_paint_radius,
            ..
        } => *resolve_paint_radius,
        _ => true,
    }
}

mod effects;
mod layout;
mod scrolling;
mod visual;

use effects::lower_effects;
use layout::lower_layout;
use scrolling::lower_scrolling;
use visual::lower_visual;
