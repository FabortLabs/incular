use super::super::*;

impl WidgetTree {
    pub(super) fn paint_scrolling_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        _size: Size,
        cache: &mut DisplayList,
    ) {
        match *kind {
            RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. } => {
                self.paint_overscroll_glow(id, cache);
                self.paint_scrollbar(id, cache);
                self.sync_scrollbar_thumb(id);
            }
            _ => unreachable!("scroll paint received a non-scrolling render kind"),
        }
    }
}
