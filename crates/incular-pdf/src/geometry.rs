//! Incular's shapes as those of the PDF writer and of the CPU rasterizer.

use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::{Brush, Path, RRect};
use krilla::geom as pdf;

/// What a walk over path segments writes to. Both libraries have the same
/// builder under two names.
pub(crate) trait Outline {
    fn move_to(&mut self, x: f32, y: f32);
    fn line_to(&mut self, x: f32, y: f32);
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32);
    fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32);
    fn close(&mut self);
}

macro_rules! outline {
    ($builder:ty) => {
        impl Outline for $builder {
            fn move_to(&mut self, x: f32, y: f32) {
                <$builder>::move_to(self, x, y);
            }
            fn line_to(&mut self, x: f32, y: f32) {
                <$builder>::line_to(self, x, y);
            }
            fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
                <$builder>::quad_to(self, x1, y1, x, y);
            }
            fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
                <$builder>::cubic_to(self, x1, y1, x2, y2, x, y);
            }
            fn close(&mut self) {
                <$builder>::close(self);
            }
        }
    };
}

outline!(pdf::PathBuilder);
outline!(tiny_skia::PathBuilder);

/// Writes `path`, placed by `transform`, to `outline`.
pub(crate) fn trace(path: &Path, transform: Transform, outline: &mut impl Outline) {
    let affine = transform.to_kurbo();
    let [a, b, c, d, e, f] = affine.as_coeffs();
    let at = |x: f64, y: f64| ((a * x + c * y + e) as f32, (b * x + d * y + f) as f32);
    for element in path.bez_path().elements() {
        use kurbo::PathEl::{ClosePath, CurveTo, LineTo, MoveTo, QuadTo};
        match *element {
            MoveTo(p) => {
                let (x, y) = at(p.x, p.y);
                outline.move_to(x, y);
            }
            LineTo(p) => {
                let (x, y) = at(p.x, p.y);
                outline.line_to(x, y);
            }
            QuadTo(c, p) => {
                let ((x1, y1), (x, y)) = (at(c.x, c.y), at(p.x, p.y));
                outline.quad_to(x1, y1, x, y);
            }
            CurveTo(c, k, p) => {
                let ((x1, y1), (x2, y2), (x, y)) = (at(c.x, c.y), at(k.x, k.y), at(p.x, p.y));
                outline.cubic_to(x1, y1, x2, y2, x, y);
            }
            ClosePath => outline.close(),
        }
    }
}

/// `path` for the PDF writer. `None` for an empty or endless one.
pub(crate) fn pdf_path(path: &Path, transform: Transform) -> Option<pdf::Path> {
    let mut builder = pdf::PathBuilder::new();
    trace(path, transform, &mut builder);
    builder.finish()
}

/// `path` for the rasterizer. `None` for an empty or endless one.
pub(crate) fn raster_path(path: &Path, transform: Transform) -> Option<tiny_skia::Path> {
    let mut builder = tiny_skia::PathBuilder::new();
    trace(path, transform, &mut builder);
    builder.finish()
}

pub(crate) fn pdf_transform(transform: Transform) -> pdf::Transform {
    let [a, b, c, d, e, f] = transform.coefficients().map(|value| value as f32);
    pdf::Transform::from_row(a, b, c, d, e, f)
}

pub(crate) fn raster_transform(transform: Transform) -> tiny_skia::Transform {
    let [a, b, c, d, e, f] = transform.coefficients().map(|value| value as f32);
    tiny_skia::Transform::from_row(a, b, c, d, e, f)
}

pub(crate) fn rect_path(rect: Rect) -> Path {
    let mut builder = Path::builder();
    builder.add_rect(rect);
    builder.build()
}

pub(crate) fn rrect_path(rrect: RRect) -> Path {
    let mut builder = Path::builder();
    builder.add_rrect(rrect);
    builder.build()
}

/// The brush of a rounded rectangle, which is recorded from the corner of the
/// rectangle, in the coordinates of the rectangle.
pub(crate) fn rrect_brush(brush: &Brush, rrect: RRect) -> Brush {
    brush.clone().relative_to(Offset::ZERO - rrect.rect.origin)
}

pub(crate) fn oval_path(rect: Rect) -> Path {
    let mut builder = Path::builder();
    builder.add_oval(rect);
    builder.build()
}

/// The area between a border's outer and inner edge, for the even-odd rule.
pub(crate) fn border_path(rrect: RRect, width: f32) -> Path {
    let mut builder = Path::builder();
    builder.add_rrect(rrect);
    let inner = rrect.inset(width);
    if inner.rect.size.width > 0. && inner.rect.size.height > 0. {
        builder.add_rrect(inner);
    }
    builder.build()
}

/// Everything in `area` but `hole`, for the even-odd rule.
pub(crate) fn excluding(area: Rect, hole: Rect) -> Path {
    let mut builder = Path::builder();
    builder.add_rect(area);
    if let Some(hole) = area.intersection(hole) {
        builder.add_rect(hole);
    }
    builder.build()
}

pub(crate) fn inflated(rect: Rect, by: Offset) -> Rect {
    Rect::from_origin_size(
        rect.origin - by,
        Size::new(rect.size.width + 2. * by.x, rect.size.height + 2. * by.y),
    )
}

pub(crate) fn is_empty(rect: Rect) -> bool {
    !(rect.size.width > 0. && rect.size.height > 0.)
}
