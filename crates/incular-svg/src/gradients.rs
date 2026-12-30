//! Gradients, worked out for the shape they paint.

use std::{collections::HashMap, sync::Arc};

use incular_core::{Color, Offset};
use incular_rendering::{
    Brush, GradientStop, GradientStops, LinearGradient, RadialGradient, TileMode,
};
use kurbo::{Affine, Point, Rect};

use crate::{
    draw::{Scope, unit_square_to},
    values::{Axis, Viewport, is_drawable, length, transform, uniform_scale},
    xml::{ElementId, Tree},
};

/// A brush, and the space its coordinates are in.
pub(crate) struct Shading {
    pub(crate) brush: Brush,
    /// From the brush's coordinates to the picture's, when they differ.
    pub(crate) space: Option<Affine>,
}

/// Stops as they were read, and the list made of them.
type KeptStops = (Vec<(f32, Color)>, GradientStops);

/// The stops made so far. The renderer keeps a texture for each list, so
/// shapes that share a gradient share its list.
#[derive(Default)]
pub(crate) struct Gradients {
    stops: HashMap<ElementId, Vec<KeptStops>>,
}

impl Gradients {
    fn shared_stops(&mut self, id: ElementId, stops: Vec<(f32, Color)>) -> GradientStops {
        let known = self.stops.entry(id).or_default();
        if let Some((_, shared)) = known.iter().find(|(from, _)| *from == stops) {
            return shared.clone();
        }
        let shared = GradientStops::new(
            stops
                .iter()
                .map(|&(offset, color)| GradientStop { offset, color })
                .collect(),
        );
        known.push((stops, shared.clone()));
        shared
    }

    /// The gradient `chain` starts with, for a shape that covers `shapes`.
    /// The rest of the chain supplies what the first leaves out.
    pub(crate) fn shading(
        &mut self,
        tree: &Tree<'_>,
        chain: &[ElementId],
        stops: Vec<(f32, Color)>,
        shapes: Rect,
        scope: &Scope<'_>,
    ) -> Option<Shading> {
        let id = *chain.first()?;
        let &(_, last) = stops.last()?;
        let solid = |color: Color| {
            (color.alpha > 0).then_some(Shading {
                brush: Brush::Solid(color),
                space: None,
            })
        };
        if stops.len() == 1 {
            return solid(last);
        }
        let find = |name| chain.iter().find_map(|&id| tree.attribute(id, name));
        let own = match find("gradientTransform") {
            Some(text) => transform(text)?,
            None => Affine::IDENTITY,
        };
        let (space, viewport) = if find("gradientUnits") == Some("userSpaceOnUse") {
            (own, scope.viewport)
        } else {
            (unit_square_to(Some(shapes))? * own, Viewport::UNIT)
        };
        let space = scope.to_output * space;
        if !is_drawable(space) {
            return solid(last);
        }
        let read = |name, axis, default: f64| {
            find(name)
                .and_then(|text| length(text, axis, viewport, scope.style.font_size))
                .unwrap_or(default)
        };
        let tile_mode = match find("spreadMethod") {
            Some("reflect") => TileMode::Mirror,
            Some("repeat") => TileMode::Repeated,
            _ => TileMode::Clamp,
        };
        if tree.element(id).name == "linearGradient" {
            let start = Point::new(
                read("x1", Axis::Horizontal, 0.),
                read("y1", Axis::Vertical, 0.),
            );
            let end = Point::new(
                read("x2", Axis::Horizontal, viewport.width),
                read("y2", Axis::Vertical, 0.),
            );
            let Some((start, end)) = line_in_output(space, start, end) else {
                return solid(last);
            };
            return Some(Shading {
                brush: Brush::LinearGradient(Arc::new(LinearGradient {
                    tile_mode,
                    ..LinearGradient::new(start, end, self.shared_stops(id, stops))
                })),
                space: None,
            });
        }
        let half = Viewport {
            width: viewport.width / 2.,
            height: viewport.height / 2.,
        };
        let center = Point::new(
            read("cx", Axis::Horizontal, half.width),
            read("cy", Axis::Vertical, half.height),
        );
        let diagonal = viewport.width.hypot(viewport.height) / std::f64::consts::SQRT_2;
        let radius = read("r", Axis::Diagonal, diagonal / 2.);
        if radius <= 0. {
            return solid(last);
        }
        let focal_radius = read("fr", Axis::Diagonal, 0.).clamp(0., radius * 0.999);
        let mut focal = Point::new(
            read("fx", Axis::Horizontal, center.x),
            read("fy", Axis::Vertical, center.y),
        );
        // A focal point outside of the circle moves to its edge, as in
        // SVG 1.1 and in browsers.
        let reach = (radius - focal_radius) * 0.999;
        let away = focal - center;
        if away.hypot() > reach {
            focal = center + away * (reach / away.hypot());
        }
        // A round gradient stays round when its space is only enlarged and
        // turned. Otherwise it is drawn in that space, which is brought to
        // about the picture's scale to keep curves smooth.
        let (points, scale, space) = match uniform_scale(space) {
            Some(scale) => (space, scale, None),
            None => {
                let scale = space.determinant().abs().sqrt();
                let enlarged = Affine::scale(scale);
                (enlarged, scale, Some(space * Affine::scale(1. / scale)))
            }
        };
        let is_focal = focal != center;
        Some(Shading {
            brush: Brush::RadialGradient(Arc::new(RadialGradient {
                tile_mode,
                focal: is_focal.then(|| offset(points * focal)),
                focal_radius: (focal_radius * scale) as f32,
                ..RadialGradient::new(
                    offset(points * center),
                    (radius * scale) as f32,
                    self.shared_stops(id, stops),
                )
            })),
            space,
        })
    }
}

fn offset(point: Point) -> Offset {
    Offset::new(point.x as f32, point.y as f32)
}

/// The start and end of a linear gradient in the picture's coordinates.
///
/// Its color bands stay parallel under every affine transform but don't stay
/// square to the line between its ends, so the new end is where a line
/// square to the bands meets the last one.
fn line_in_output(space: Affine, start: Point, end: Point) -> Option<(Offset, Offset)> {
    let along = end - start;
    let squared = along.hypot2();
    if squared <= 0. {
        return None;
    }
    let [a, b, c, d, _, _] = space.inverse().as_coeffs();
    // How fast the gradient advances per unit of the picture's coordinates.
    let rate = kurbo::Vec2::new(
        (a * along.x + b * along.y) / squared,
        (c * along.x + d * along.y) / squared,
    );
    let start = space * start;
    let end = start + rate / rate.hypot2();
    (start.is_finite() && end.is_finite()).then(|| (offset(start), offset(end)))
}
