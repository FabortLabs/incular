use super::super::*;

impl WidgetTree {
    pub(super) fn paint_scrolling_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        size: Size,
        cache: &mut DisplayList,
    ) {
        match *kind {
            RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. } => {
                self.paint_overscroll_glow(id, cache);
                self.paint_scrollbar(id, cache);
                self.sync_scrollbar_thumb(id);
            }
            RenderKind::TwoDimensionalScrollView { .. } => {
                if let Some(element) = self.element_for_render(id) {
                    for indicator in self.grid_overscroll_indicators(element) {
                        indicator.paint_glow(cache, size);
                    }
                }
            }
            _ => unreachable!("scroll paint received a non-scrolling render kind"),
        }
    }
}
