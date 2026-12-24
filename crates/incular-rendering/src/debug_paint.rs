use std::sync::Arc;

use incular_config::Axis;
use incular_core::{Color, Offset, Rect, Size};

use crate::{Canvas, CornerRadii, FillRule, Paint, PathBuilder};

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

/// The green of Flutter's sliver debug guides.
pub const DEBUG_SLIVER_GUIDE_COLOR: Color = Color::rgba(0x33, 0xcc, 0x33, 0xff);

/// Draws what Flutter's `debugPaintSizeEnabled` shows on a sliver: a dot at
/// its leading corner, a line along its leading edge and two arrows in the
/// direction it grows. `bounds` is the sliver's painted area, and `reversed`
/// says whether it grows up or to the left.
///
/// Flutter blurs these strokes with a solid mask filter. Returns that blur's
/// sigma; the caller composites the strokes over their own blurred copy.
/// This function emits no paint commands in release builds.
pub fn debug_paint_sliver_guides(
    canvas: &mut Canvas,
    bounds: Rect,
    axis: Axis,
    reversed: bool,
) -> f32 {
    let (extent, cross) = match axis {
        Axis::Vertical => (bounds.size.height, bounds.size.width),
        Axis::Horizontal => (bounds.size.width, bounds.size.height),
    };
    let width = (extent / 30.).min(4.);
    if !cfg!(debug_assertions) || width <= 0. {
        return 0.;
    }
    let paint = Paint::new()
        .color(DEBUG_SLIVER_GUIDE_COLOR)
        .stroke()
        .stroke_width(width);
    let place = |main: f32, cross: f32| {
        bounds.origin
            + match axis {
                Axis::Vertical => Offset::new(cross, main),
                Axis::Horizontal => Offset::new(main, cross),
            }
    };
    let padding = width.max(2.);
    canvas.draw_circle(place(padding, padding), padding * 0.5, &paint);
    canvas.draw_line(place(0., 0.), place(0., cross), &paint);
    let (tail, tip) = if reversed {
        (extent - padding, padding)
    } else {
        (padding, extent - padding)
    };
    // The head is a fifth of the shaft, and points away from the tail even
    // when the sliver is too short for its padding.
    let head = (extent - 2. * padding).abs() * 0.2;
    let barb = if reversed { tip + head } else { tip - head };
    for fraction in [0.25, 0.75] {
        let at = cross * fraction;
        if tail == tip {
            continue;
        }
        let mut arrow = PathBuilder::default();
        arrow
            .move_to(place(tail, at))
            .line_to(place(tip, at))
            .move_to(place(barb, at - head))
            .line_to(place(tip, at))
            .line_to(place(barb, at + head));
        canvas.draw_path(Arc::new(arrow.build()), &paint, FillRule::NonZero);
    }
    width
}
