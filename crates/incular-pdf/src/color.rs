//! Colors, gradients and color filters.

use incular_core::{Color, Offset};
use incular_rendering::{
    Brush, ColorFilter, ColorFilterStage, GradientStops, two_point_conical_gradient_t, working_rgba,
};
use krilla::{color::rgb, num::NormalizedF32};

fn byte(value: f32) -> u8 {
    (value.clamp(0., 1.) * 255.).round() as u8
}

pub(crate) fn unit(value: f32) -> NormalizedF32 {
    NormalizedF32::new(if value.is_finite() {
        value.clamp(0., 1.)
    } else {
        0.
    })
    .unwrap_or(NormalizedF32::ZERO)
}

pub(crate) fn pdf_color(color: Color) -> rgb::Color {
    rgb::Color::new(color.red, color.green, color.blue)
}

pub(crate) fn opacity(color: Color) -> NormalizedF32 {
    unit(f32::from(color.alpha) / 255.)
}

pub(crate) fn from_straight([r, g, b, a]: [f32; 4]) -> Color {
    Color::rgba(byte(r), byte(g), byte(b), byte(a))
}

/// Whether the filter maps every color on its own scale and leaves alpha
/// alone. Filtering the colors of a drawing is then the same as filtering the
/// drawing.
pub(crate) fn is_affine(filter: ColorFilter) -> bool {
    let matrix = filter.to_matrix();
    filter.stage() == ColorFilterStage::None
        && matrix[15..] == [0., 0., 0., 1., 0.]
        && [3, 8, 13].iter().all(|&alpha| matrix[alpha] == 0.)
}

pub(crate) fn filter_color(filter: ColorFilter, color: Color) -> Color {
    from_straight(filter.apply(working_rgba(color)))
}

/// Applies `change` to every premultiplied RGBA pixel, in straight color.
pub(crate) fn map_premultiplied(pixels: &mut [u8], change: impl Fn([f32; 4]) -> [f32; 4]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = pixel.map(|channel| f32::from(channel) / 255.);
        let straight = if a > 0. {
            [r / a, g / a, b / a, a]
        } else {
            [0.; 4]
        };
        let [r, g, b, a] = change(straight);
        let a = a.clamp(0., 1.);
        *pixel = [
            byte(r.clamp(0., 1.) * a),
            byte(g.clamp(0., 1.) * a),
            byte(b.clamp(0., 1.) * a),
            byte(a),
        ];
    }
}

/// The straight color of a brush at `point`. `None` outside a decal gradient.
pub(crate) fn sample(brush: &Brush, point: Offset) -> Option<[f32; 4]> {
    let (t, tile, stops): (f32, _, &GradientStops) = match brush {
        Brush::Solid(color) => return Some(working_rgba(*color)),
        Brush::LinearGradient(gradient) => {
            let (axis, from) = (gradient.end - gradient.start, point - gradient.start);
            let length = axis.x * axis.x + axis.y * axis.y;
            let t = if length > f32::EPSILON {
                (from.x * axis.x + from.y * axis.y) / length
            } else {
                1.
            };
            (t, gradient.tile_mode, &gradient.stops)
        }
        Brush::RadialGradient(gradient) => {
            let t = if gradient.is_focal() {
                two_point_conical_gradient_t(
                    gradient.focal.unwrap_or(gradient.center),
                    gradient.focal_radius,
                    gradient.center,
                    gradient.radius,
                    point,
                )?
            } else if gradient.radius > 0. {
                let from = point - gradient.center;
                from.x.hypot(from.y) / gradient.radius
            } else {
                1.
            };
            (t, gradient.tile_mode, &gradient.stops)
        }
        Brush::SweepGradient(gradient) => (
            gradient.parameter(point),
            gradient.tile_mode,
            &gradient.stops,
        ),
    };
    Some(stops.sample_straight(tile.apply(t)?))
}
