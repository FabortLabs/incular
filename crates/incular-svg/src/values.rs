//! The values of attributes: lengths, transforms, view boxes and references.

use incular_rendering::SvgNumbers;
use kurbo::{Affine, Rect, Vec2};

/// What percentages and `em` refer to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewport {
    pub(crate) width: f64,
    pub(crate) height: f64,
}

#[derive(Clone, Copy)]
pub(crate) enum Axis {
    Horizontal,
    Vertical,
    /// Lengths that belong to neither, such as a radius.
    Diagonal,
}

impl Viewport {
    /// The viewport of `objectBoundingBox` units.
    pub(crate) const UNIT: Self = Self {
        width: 1.,
        height: 1.,
    };

    fn extent(self, axis: Axis) -> f64 {
        match axis {
            Axis::Horizontal => self.width,
            Axis::Vertical => self.height,
            Axis::Diagonal => self.width.hypot(self.height) / std::f64::consts::SQRT_2,
        }
    }
}

/// A length in user units, or `None` when `text` isn't one.
pub(crate) fn length(text: &str, axis: Axis, viewport: Viewport, font_size: f64) -> Option<f64> {
    let mut reader = SvgNumbers::new(text);
    let value = read_length(&mut reader, axis, viewport, font_size)?;
    reader.skip_spaces();
    reader.rest().is_empty().then_some(value)
}

fn read_length(
    reader: &mut SvgNumbers<'_>,
    axis: Axis,
    viewport: Viewport,
    font_size: f64,
) -> Option<f64> {
    let value = reader.number()?;
    if reader.take(b'%') {
        return Some(value / 100. * viewport.extent(axis));
    }
    // CSS defines the absolute units by a 96 px inch.
    Some(match reader.letters() {
        "" | "px" => value,
        "pt" => value * 96. / 72.,
        "pc" => value * 16.,
        "in" => value * 96.,
        "cm" => value * 96. / 2.54,
        "mm" => value * 96. / 25.4,
        "q" | "Q" => value * 96. / 101.6,
        "em" => value * font_size,
        "rem" => value * DEFAULT_FONT_SIZE,
        "ex" | "ch" => value * font_size * 0.5,
        "vw" => value / 100. * viewport.width,
        "vh" => value / 100. * viewport.height,
        _ => return None,
    })
}

pub(crate) const DEFAULT_FONT_SIZE: f64 = 16.;

/// A list of lengths, such as a dash pattern. `None` for `none`, for a
/// mistake, and when there is nothing in it.
pub(crate) fn lengths(text: &str, viewport: Viewport, font_size: f64) -> Option<Vec<f32>> {
    let mut reader = SvgNumbers::new(text);
    let mut result = Vec::new();
    loop {
        reader.skip_separator();
        if reader.rest().is_empty() {
            return (!result.is_empty()).then_some(result);
        }
        result.push(read_length(&mut reader, Axis::Diagonal, viewport, font_size)? as f32);
    }
}

/// A share between 0 and 1: `.5` or `50%`.
pub(crate) fn share(text: &str) -> Option<f32> {
    let mut reader = SvgNumbers::new(text);
    let value = reader.number()?;
    let value = if reader.take(b'%') {
        value / 100.
    } else {
        value
    };
    reader.skip_spaces();
    reader
        .rest()
        .is_empty()
        .then_some(value.clamp(0., 1.) as f32)
}

/// Pairs of coordinates, up to the first mistake or odd number.
pub(crate) fn points(text: &str) -> Vec<(f64, f64)> {
    let mut reader = SvgNumbers::new(text);
    std::iter::from_fn(|| Some((reader.number()?, reader.number()?))).collect()
}

/// A `transform` attribute, or `None` when it has a mistake. Takes the
/// units CSS writes too.
pub(crate) fn transform(text: &str) -> Option<Affine> {
    let mut reader = SvgNumbers::new(text);
    let mut result = Affine::IDENTITY;
    loop {
        reader.skip_separator();
        if reader.rest().is_empty() || reader.rest() == "none" {
            return result.is_finite().then_some(result);
        }
        let name = reader.letters();
        reader.skip_spaces();
        if !reader.take(b'(') {
            return None;
        }
        let mut arguments = [0.; 6];
        let mut count = 0;
        while reader.has_number() {
            let value = reader.number()?;
            let value = match reader.letters() {
                "" | "px" | "deg" => value,
                "rad" => value.to_degrees(),
                "turn" => value * 360.,
                "grad" => value * 0.9,
                _ => return None,
            };
            *arguments.get_mut(count)? = value;
            count += 1;
        }
        reader.skip_spaces();
        if !reader.take(b')') {
            return None;
        }
        let [a, b, c, ..] = arguments;
        result *= match (name, count) {
            ("matrix", 6) => Affine::new(arguments),
            ("translate", 1 | 2) => Affine::translate(Vec2::new(a, b)),
            ("translateX", 1) => Affine::translate(Vec2::new(a, 0.)),
            ("translateY", 1) => Affine::translate(Vec2::new(0., a)),
            ("scale", 1) => Affine::scale_non_uniform(a, a),
            ("scale", 2) => Affine::scale_non_uniform(a, b),
            ("scaleX", 1) => Affine::scale_non_uniform(a, 1.),
            ("scaleY", 1) => Affine::scale_non_uniform(1., a),
            ("rotate", 1) => Affine::rotate(a.to_radians()),
            ("rotate", 3) => {
                Affine::translate(Vec2::new(b, c))
                    * Affine::rotate(a.to_radians())
                    * Affine::translate(Vec2::new(-b, -c))
            }
            ("skewX", 1) => Affine::new([1., 0., a.to_radians().tan(), 1., 0., 0.]),
            ("skewY", 1) => Affine::new([1., a.to_radians().tan(), 0., 1., 0., 0.]),
            _ => return None,
        };
    }
}

/// `transform-origin` in an area of the size of `viewport`.
pub(crate) fn origin(text: &str, viewport: Viewport, font_size: f64) -> Option<Vec2> {
    let mut words = text.split_ascii_whitespace();
    let (first, second) = (words.next()?, words.next());
    // A third word moves it out of the plane.
    if words.count() > 1 {
        return None;
    }
    let read = |word, low, high, axis| {
        Some(if word == low {
            0.
        } else if word == high {
            viewport.extent(axis)
        } else if word == "center" {
            viewport.extent(axis) / 2.
        } else {
            return length(word, axis, viewport, font_size);
        })
    };
    let across = |word| read(word, "left", "right", Axis::Horizontal);
    let down = |word| read(word, "top", "bottom", Axis::Vertical);
    let second = second.unwrap_or("center");
    let in_order = || Some(Vec2::new(across(first)?, down(second)?));
    // Two keywords can stand the other way round.
    in_order().or_else(|| Some(Vec2::new(across(second)?, down(first)?)))
}

/// `viewBox`, or `None` when it is missing, wrong or has no area.
pub(crate) fn view_box(text: &str) -> Option<Rect> {
    let mut reader = SvgNumbers::new(text);
    let mut next = || reader.number();
    let (x, y, width, height) = (next()?, next()?, next()?, next()?);
    (width > 0. && height > 0.).then(|| Rect::new(x, y, x + width, y + height))
}

/// Where a view box goes in an area of `width` by `height` from the origin,
/// and whether the parts that stick out are cut off.
pub(crate) fn fit_view_box(
    view_box: Rect,
    width: f64,
    height: f64,
    preserve_aspect_ratio: Option<&str>,
) -> Affine {
    let mut words = preserve_aspect_ratio
        .unwrap_or_default()
        .split_ascii_whitespace()
        .skip_while(|word| *word == "defer");
    let align = words.next().unwrap_or("xMidYMid");
    let (x, y) = (width / view_box.width(), height / view_box.height());
    let (x, y) = match (align, words.next()) {
        ("none", _) => (x, y),
        (_, Some("slice")) => (x.max(y), x.max(y)),
        _ => (x.min(y), x.min(y)),
    };
    let part = |low: &str, high: &str| {
        if align.contains(low) {
            0.
        } else if align.contains(high) {
            1.
        } else {
            0.5
        }
    };
    let left = (width - view_box.width() * x) * part("xMin", "xMax");
    let top = (height - view_box.height() * y) * part("YMin", "YMax");
    Affine::translate(Vec2::new(left, top))
        * Affine::scale_non_uniform(x, y)
        * Affine::translate(Vec2::new(-view_box.x0, -view_box.y0))
}

/// The id in `url(#id)`, and what follows it. `Err` for a reference to
/// another file.
pub(crate) fn url(text: &str) -> Option<Result<(&str, &str), ()>> {
    let inside = text.trim_start().strip_prefix("url(")?;
    let (target, rest) = inside.split_once(')')?;
    let target = target.trim().trim_matches(['"', '\'']);
    Some(match target.strip_prefix('#') {
        Some(id) => Ok((id, rest.trim())),
        None => Err(()),
    })
}

/// The factor by which `transform` enlarges everything alike, or `None`
/// when it stretches or skews.
pub(crate) fn uniform_scale(transform: Affine) -> Option<f64> {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    let scale = a.hypot(b);
    let near = |difference: f64| difference.abs() <= scale * 1e-6;
    let rotated = near(a - d) && near(b + c);
    let mirrored = near(a + d) && near(b - c);
    (scale > 0. && (rotated || mirrored)).then_some(scale)
}

/// Whether `transform` keeps an area drawable.
pub(crate) fn is_drawable(transform: Affine) -> bool {
    let determinant = transform.determinant();
    transform.is_finite() && determinant.is_finite() && determinant != 0.
}
