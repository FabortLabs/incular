use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size};

use crate::{Canvas, CornerRadii, FillRule, PathBuilder};

/// Draws Flutter's debug padding diagram, with a two-logical-pixel outline
/// around an occupied child. It does not touch the child's interior.
/// An absent or empty child displays the outer area in translucent gray.
/// This function emits no paint commands in release builds.
pub fn debug_paint_padding(canvas: &mut Canvas, outer: Rect, inner: Option<Rect>) {
    if !cfg!(debug_assertions) {
        return;
    }

    let Some(inner) = inner.filter(|rect| rect.size.width > 0. && rect.size.height > 0.) else {
        canvas.rect(outer, Color::rgba(0x90, 0x90, 0x90, 0x90));
        return;
    };
    let mut paint_ring = |bounds: Rect, color| {
        let mut path = PathBuilder::default();
        path.rounded_rect(bounds, CornerRadii::ZERO);
        path.rounded_rect(inner, CornerRadii::ZERO);
        canvas.fill_path(Arc::new(path.build()), color, FillRule::EvenOdd);
    };
    paint_ring(outer, Color::rgba(0, 0x90, 0xff, 0x90));

    let expanded = Rect::from_origin_size(
        inner.origin - Offset::new(2., 2.),
        Size::new(inner.size.width + 4., inner.size.height + 4.),
    );
    if let Some(outline) = expanded.intersection(outer) {
        paint_ring(outline, Color::rgba(0, 0x90, 0xff, 0xff));
    }
}
