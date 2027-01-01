//! Small renderer-neutral geometry and paint values.

use std::{
    borrow::Cow,
    ops::{Add, Sub},
};

use palette::{FromColor, Hsl, Hsv, LinSrgba, Srgba};

pub use kurbo::Affine;
use kurbo::{Point, Vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    /// A size of `width` by `height`.
    ///
    /// # Panics
    ///
    /// Panics if either extent is non-finite or negative; use
    /// [`Self::maybe_new`] for untrusted input. An unbounded maximum is a
    /// constraint, not a size: use `Constraints::at_most` or
    /// `Constraints::new` with `f32::INFINITY`.
    #[must_use]
    #[track_caller]
    pub fn new(width: f32, height: f32) -> Self {
        Self::maybe_new(width, height).expect(
            "sizes must be finite and non-negative (an unbounded maximum is a constraint, not a size: use `Constraints::at_most` or `Constraints::new` with `f32::INFINITY`)",
        )
    }

    /// [`Self::new`] returning `None` for a non-finite or negative extent.
    #[must_use]
    pub fn maybe_new(width: f32, height: f32) -> Option<Self> {
        (width.is_finite() && height.is_finite() && width >= 0.0 && height >= 0.0)
            .then_some(Self { width, height })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offset {
    pub x: f32,
    pub y: f32,
}

impl Offset {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Replaces non-finite components with zero.
    #[must_use]
    pub fn finite_or_zero(self) -> Self {
        Self::new(finite_or_zero(self.x), finite_or_zero(self.y))
    }
}

/// Replaces NaN and infinities with zero so untrusted geometry cannot poison
/// layout or rendering.
#[inline]
#[must_use]
pub fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// [`finite_or_zero`] clamped to be non-negative, for extents, insets and radii.
#[inline]
#[must_use]
pub fn finite_non_negative(value: f32) -> f32 {
    finite_or_zero(value).max(0.0)
}

impl Add for Offset {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Offset {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Offset,
    pub size: Size,
}

impl Rect {
    #[must_use]
    pub fn from_origin_size(origin: Offset, size: Size) -> Self {
        Self { origin, size }
    }

    #[must_use]
    pub fn contains(self, point: Offset) -> bool {
        point.x >= self.origin.x
            && point.x <= self.origin.x + self.size.width
            && point.y >= self.origin.y
            && point.y <= self.origin.y + self.size.height
    }

    #[must_use]
    pub fn intersects(self, other: Self) -> bool {
        self.origin.x < other.origin.x + other.size.width
            && other.origin.x < self.origin.x + self.size.width
            && self.origin.y < other.origin.y + other.size.height
            && other.origin.y < self.origin.y + self.size.height
    }

    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let left = self.origin.x.max(other.origin.x);
        let top = self.origin.y.max(other.origin.y);
        let right = (self.origin.x + self.size.width).min(other.origin.x + other.size.width);
        let bottom = (self.origin.y + self.size.height).min(other.origin.y + other.size.height);
        if !(right >= left && bottom >= top) {
            return None;
        }
        // Infinite rects subtract to NaN; no intersection rather than a panic.
        let size = Size::maybe_new(right - left, bottom - top)?;
        Some(Self::from_origin_size(Offset::new(left, top), size))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const WHITE: Self = Self::rgba(255, 255, 255, 255);
    pub const BLACK: Self = Self::rgba(0, 0, 0, 255);

    #[must_use]
    pub const fn rgba(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }

    /// An opaque color.
    #[must_use]
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self::rgba(red, green, blue, 255)
    }

    /// An opaque color written as on the web: `Color::hex(0x2B62E3)`.
    /// Panics above `0xFFFFFF`; [`Self::from_argb32`] takes an alpha byte.
    #[must_use]
    pub const fn hex(rgb: u32) -> Self {
        assert!(rgb <= 0xFF_FFFF, "Color::hex takes 0xRRGGBB, without alpha");
        Self::from_argb32(0xFF00_0000 | rgb)
    }

    /// Decodes a packed alpha/red/green/blue value in that byte order.
    #[must_use]
    pub const fn from_argb32(value: u32) -> Self {
        let [alpha, red, green, blue] = value.to_be_bytes();
        Self::rgba(red, green, blue, alpha)
    }

    /// Packs this color into alpha/red/green/blue bytes.
    #[must_use]
    pub const fn to_argb32(self) -> u32 {
        u32::from_be_bytes([self.alpha, self.red, self.green, self.blue])
    }

    /// Converts the compact encoded sRGBA8 value to straight, linear-sRGB
    /// components. Palette owns the CPU transfer function; WGSL retains its
    /// equivalent explicit shader-side math at the GPU boundary.
    #[must_use]
    pub fn to_linear_rgba(self) -> [f32; 4] {
        let linear = Srgba::new(
            self.red as f32 / 255.0,
            self.green as f32 / 255.0,
            self.blue as f32 / 255.0,
            self.alpha as f32 / 255.0,
        )
        .into_linear();
        [
            linear.color.red,
            linear.color.green,
            linear.color.blue,
            linear.alpha,
        ]
    }

    /// Converts straight linear-sRGB components into compact encoded sRGBA8.
    /// Non-finite and out-of-range components are sanitized to `0.0..=1.0`.
    /// Palette owns the transfer function in both directions so CPU color-space
    /// boundaries cannot drift from [`Self::to_linear_rgba`].
    #[must_use]
    pub fn from_linear_rgba([red, green, blue, alpha]: [f32; 4]) -> Self {
        let encoded = Srgba::<u8>::from_linear(LinSrgba::new(
            unit(red),
            unit(green),
            unit(blue),
            unit(alpha),
        ));
        Self::rgba(
            encoded.color.red,
            encoded.color.green,
            encoded.color.blue,
            encoded.alpha,
        )
    }

    /// Encodes double-precision HSL directly to sRGBA8. Hue is in degrees;
    /// alpha, saturation, and lightness use the HSL model's unit range.
    #[must_use]
    pub fn from_ahsl(alpha: f64, hue: f64, saturation: f64, lightness: f64) -> Self {
        let lightness = unit_f64(lightness);
        let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * unit_f64(saturation);
        color_from_precise_hue(alpha, hue, chroma, lightness - chroma / 2.0)
    }

    /// Encodes double-precision HSV directly to sRGBA8. Hue is in degrees;
    /// alpha, saturation, and value use the HSV model's unit range.
    #[must_use]
    pub fn from_ahsv(alpha: f64, hue: f64, saturation: f64, value: f64) -> Self {
        let value = unit_f64(value);
        let chroma = unit_f64(saturation) * value;
        color_from_precise_hue(alpha, hue, chroma, value - chroma)
    }

    /// Converts this sRGB color to the HSL representation used by style and
    /// theme code. Hue is expressed in degrees and alpha in `0.0..=1.0`.
    #[must_use]
    pub fn to_hsl(self) -> HslColor {
        HslColor::from_color(self)
    }

    /// Converts this sRGB color to HSV. Hue is expressed in degrees and alpha
    /// in `0.0..=1.0`.
    #[must_use]
    pub fn to_hsv(self) -> HsvColor {
        HsvColor::from_color(self)
    }
}

/// Hue, saturation, lightness, and opacity in an sRGB color space.
///
/// Hue accepts either endpoint of `0.0..=360.0`; saturation, lightness, and alpha are
/// normalized to `0.0..=1.0`. Constructors accept non-finite values but
/// sanitize them, keeping configuration values safe to use in rendering.
/// Components retain double precision until packed into RGBA bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HslColor {
    pub hue: f64,
    pub saturation: f64,
    pub lightness: f64,
    pub alpha: f64,
}

impl HslColor {
    #[must_use]
    pub fn new(
        hue: impl Into<f64>,
        saturation: impl Into<f64>,
        lightness: impl Into<f64>,
        alpha: impl Into<f64>,
    ) -> Self {
        Self {
            hue: normalize_hue(hue.into()),
            saturation: unit_f64(saturation.into()),
            lightness: unit_f64(lightness.into()),
            alpha: unit_f64(alpha.into()),
        }
    }

    #[must_use]
    pub fn with_hue(self, hue: impl Into<f64>) -> Self {
        Self {
            hue: normalize_hue(hue.into()),
            ..self
        }
    }

    #[must_use]
    pub fn with_saturation(self, saturation: impl Into<f64>) -> Self {
        Self {
            saturation: unit_f64(saturation.into()),
            ..self
        }
    }

    #[must_use]
    pub fn with_lightness(self, lightness: impl Into<f64>) -> Self {
        Self {
            lightness: unit_f64(lightness.into()),
            ..self
        }
    }

    #[must_use]
    pub fn with_alpha(self, alpha: impl Into<f64>) -> Self {
        Self {
            alpha: unit_f64(alpha.into()),
            ..self
        }
    }

    /// Interpolates optional color models, scaling only alpha when one is
    /// absent. Two references to the same model return a borrow. Use a
    /// double-precision factor to retain exact byte rounding after conversion.
    #[must_use]
    pub fn lerp_ref<'a>(
        a: Option<&'a Self>,
        b: Option<&'a Self>,
        t: impl Into<f64>,
    ) -> Option<Cow<'a, Self>> {
        lerp_optional_color(a, b, t.into(), Self::lerp_components, |color, factor| {
            color.with_alpha(color.alpha * factor)
        })
    }

    #[must_use]
    pub fn from_color(color: Color) -> Self {
        let source = palette_color(color);
        let hsl = Hsl::from_color(source.color);
        Self::new(
            hsl.hue.into_degrees(),
            hsl.saturation,
            hsl.lightness,
            source.alpha,
        )
    }

    #[must_use]
    pub fn to_color(self) -> Color {
        Color::from_ahsl(self.alpha, self.hue, self.saturation, self.lightness)
    }

    fn lerp_components(&self, other: &Self, t: f64) -> Self {
        Self::new(
            lerp_hue(self.hue, other.hue, t),
            lerp_unit_channel(self.saturation, other.saturation, t),
            lerp_unit_channel(self.lightness, other.lightness, t),
            lerp_unit_channel(self.alpha, other.alpha, t),
        )
    }
}

/// Hue, saturation, value, and opacity in an sRGB color space.
///
/// Components retain double precision until packed into RGBA bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HsvColor {
    pub hue: f64,
    pub saturation: f64,
    pub value: f64,
    pub alpha: f64,
}

impl HsvColor {
    #[must_use]
    pub fn new(
        hue: impl Into<f64>,
        saturation: impl Into<f64>,
        value: impl Into<f64>,
        alpha: impl Into<f64>,
    ) -> Self {
        Self {
            hue: normalize_hue(hue.into()),
            saturation: unit_f64(saturation.into()),
            value: unit_f64(value.into()),
            alpha: unit_f64(alpha.into()),
        }
    }

    #[must_use]
    pub fn with_hue(self, hue: impl Into<f64>) -> Self {
        Self {
            hue: normalize_hue(hue.into()),
            ..self
        }
    }

    #[must_use]
    pub fn with_saturation(self, saturation: impl Into<f64>) -> Self {
        Self {
            saturation: unit_f64(saturation.into()),
            ..self
        }
    }

    #[must_use]
    pub fn with_value(self, value: impl Into<f64>) -> Self {
        Self {
            value: unit_f64(value.into()),
            ..self
        }
    }

    #[must_use]
    pub fn with_alpha(self, alpha: impl Into<f64>) -> Self {
        Self {
            alpha: unit_f64(alpha.into()),
            ..self
        }
    }

    /// Interpolates optional color models, scaling only alpha when one is
    /// absent. Two references to the same model return a borrow. Use a
    /// double-precision factor to retain exact byte rounding after conversion.
    #[must_use]
    pub fn lerp_ref<'a>(
        a: Option<&'a Self>,
        b: Option<&'a Self>,
        t: impl Into<f64>,
    ) -> Option<Cow<'a, Self>> {
        lerp_optional_color(a, b, t.into(), Self::lerp_components, |color, factor| {
            color.with_alpha(color.alpha * factor)
        })
    }

    #[must_use]
    pub fn from_color(color: Color) -> Self {
        let source = palette_color(color);
        let hsv = Hsv::from_color(source.color);
        Self::new(
            hsv.hue.into_degrees(),
            hsv.saturation,
            hsv.value,
            source.alpha,
        )
    }

    #[must_use]
    pub fn to_color(self) -> Color {
        Color::from_ahsv(self.alpha, self.hue, self.saturation, self.value)
    }

    fn lerp_components(&self, other: &Self, t: f64) -> Self {
        Self::new(
            lerp_hue(self.hue, other.hue, t),
            lerp_unit_channel(self.saturation, other.saturation, t),
            lerp_unit_channel(self.value, other.value, t),
            lerp_unit_channel(self.alpha, other.alpha, t),
        )
    }
}

fn lerp_optional_color<'a, T: Copy>(
    a: Option<&'a T>,
    b: Option<&'a T>,
    t: f64,
    lerp: impl FnOnce(&T, &T, f64) -> T,
    fade: impl FnOnce(T, f64) -> T,
) -> Option<Cow<'a, T>> {
    match (a, b) {
        (None, None) => None,
        (Some(a), Some(b)) if std::ptr::eq(a, b) => Some(Cow::Borrowed(a)),
        (Some(a), Some(b)) => Some(Cow::Owned(lerp(a, b, t))),
        (Some(a), None) => Some(Cow::Owned(fade(*a, 1.0 - t))),
        (None, Some(b)) => Some(Cow::Owned(fade(*b, t))),
    }
}

// PartialEq compares signed zeros as equal. The hash must do the same even
// when a caller constructs a model directly with public float fields.
fn hash_color_channels(channels: [f64; 4], state: &mut impl std::hash::Hasher) {
    for value in channels {
        state.write_u64(if value == 0.0 { 0 } else { value.to_bits() });
    }
}

impl std::hash::Hash for HslColor {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        hash_color_channels(
            [self.hue, self.saturation, self.lightness, self.alpha],
            state,
        );
    }
}

impl std::hash::Hash for HsvColor {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        hash_color_channels([self.hue, self.saturation, self.value, self.alpha], state);
    }
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Constructors accept both 0 and 360 degrees. Interpolation normalizes
/// the resulting hue independently, after choosing its short arc.
fn normalize_hue(hue: f64) -> f64 {
    if (0.0..=360.0).contains(&hue) {
        hue
    } else if hue.is_finite() {
        hue.rem_euclid(360.0)
    } else {
        0.0
    }
}

fn unit_f64(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn color_from_precise_hue(alpha: f64, hue: f64, chroma: f64, base: f64) -> Color {
    let hue = normalize_hue(hue);
    let secondary = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (red, green, blue) = if hue < 60.0 {
        (chroma, secondary, 0.0)
    } else if hue < 120.0 {
        (secondary, chroma, 0.0)
    } else if hue < 180.0 {
        (0.0, chroma, secondary)
    } else if hue < 240.0 {
        (0.0, secondary, chroma)
    } else if hue < 300.0 {
        (secondary, 0.0, chroma)
    } else {
        (chroma, 0.0, secondary)
    };
    let byte = |channel: f64| (unit_f64(channel) * 255.0).round() as u8;
    Color::rgba(
        byte(red + base),
        byte(green + base),
        byte(blue + base),
        byte(alpha),
    )
}

fn palette_color(color: Color) -> Srgba<f64> {
    Srgba::new(
        f64::from(color.red) / 255.0,
        f64::from(color.green) / 255.0,
        f64::from(color.blue) / 255.0,
        f64::from(color.alpha) / 255.0,
    )
}

/// A retained two-dimensional affine transform.
///
/// Incular keeps its ordinary layout geometry in `f32`; Kurbo is the single
/// authority for affine composition, inversion, and geometric bounds. The
/// conversion happens only at this boundary, so applications do not need to
/// adopt a second basic point/rectangle vocabulary for normal widget code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform(Affine);

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self(Affine::IDENTITY);

    #[must_use]
    pub fn translation(offset: Offset) -> Self {
        Self(Affine::translate(Vec2::new(
            f64::from(offset.x),
            f64::from(offset.y),
        )))
    }

    #[must_use]
    pub const fn scale(scale: f32) -> Self {
        Self(Affine::scale(scale as f64))
    }

    #[must_use]
    pub const fn scale_non_uniform(x: f32, y: f32) -> Self {
        Self(Affine::scale_non_uniform(x as f64, y as f64))
    }

    /// Rotates clockwise in Incular's y-down coordinate system.
    #[must_use]
    pub fn rotation(radians: f32) -> Self {
        Self(Affine::rotate(f64::from(radians)))
    }

    #[must_use]
    pub const fn skew(x: f32, y: f32) -> Self {
        Self(Affine::skew(x as f64, y as f64))
    }

    /// The affine `[a, b, c, d, e, f]` mapping `(x, y)` to
    /// `(a·x + c·y + e, b·x + d·y + f)`: a 2D `Matrix4` given by the first
    /// two entries of its first, second and fourth columns.
    #[must_use]
    pub const fn from_coefficients(coefficients: [f64; 6]) -> Self {
        Self(Affine::new(coefficients))
    }

    /// The `[a, b, c, d, e, f]` coefficients [`Self::from_coefficients`]
    /// takes.
    #[must_use]
    pub fn coefficients(self) -> [f64; 6] {
        self.0.as_coeffs()
    }

    #[must_use]
    pub const fn from_kurbo(affine: Affine) -> Self {
        Self(affine)
    }

    #[must_use]
    pub const fn to_kurbo(self) -> Affine {
        self.0
    }

    /// Applies `other` first, then this transform.
    #[must_use]
    pub fn then(self, other: Self) -> Self {
        Self(self.0 * other.0)
    }

    /// True if the affine can map a local area to drawable coordinates.
    /// Zero-area and non-finite transforms short-circuit paint before their
    /// bounds are projected or their child painters are called.
    #[must_use]
    pub fn has_drawable_area(self) -> bool {
        let [a, b, c, d, e, f] = self.coefficients();
        if !e.is_finite() || !f.is_finite() {
            return false;
        }
        if a == 1. && d == 1. && b == 0. && c == 0. {
            return true; // Retained layer placements are usually translations.
        }
        let determinant = a * d - b * c;
        determinant.is_finite() && determinant != 0.
    }

    #[must_use]
    pub fn inverse(self) -> Option<Self> {
        let inverse = self.0.inverse();
        inverse.is_finite().then_some(Self(inverse))
    }

    #[must_use]
    pub fn inverse_translation(self) -> Self {
        self.inverse().unwrap_or(Self::IDENTITY)
    }

    #[must_use]
    pub fn translation_offset(self) -> Offset {
        let coefficients = self.0.as_coeffs();
        Offset::new(coefficients[4] as f32, coefficients[5] as f32)
    }

    #[must_use]
    pub fn is_translation(self) -> bool {
        let [a, b, c, d, _, _] = self.0.as_coeffs();
        a == 1. && b == 0. && c == 0. && d == 1.
    }

    /// Conservative bound on the linear part's operator norm: no unit
    /// vector stretches more than this. It is the Frobenius norm, which
    /// dominates the operator norm, rounded up to a representable value
    /// so the bound never underestimates through float conversion.
    /// Unlike largest-column norms it also covers shear, where diagonal
    /// directions stretch more than either basis vector.
    ///
    /// Degenerate zero maps report `0.0`. Non-finite inputs report
    /// infinity, consistent with [`Self::inverse`] failing on them:
    /// downstream geometry is culled rather than measured.
    #[must_use]
    pub fn magnification_bound(self) -> f32 {
        let [a, b, c, d, _, _] = self.0.as_coeffs();
        let bound = a.hypot(b).hypot(c.hypot(d));
        if !bound.is_finite() {
            f32::INFINITY
        } else if bound == 0.0 {
            // All-zero linear part stretches nothing exactly; rounding up
            // a true zero would only whitelist nothing.
            0.0
        } else {
            (bound as f32).next_up()
        }
    }

    #[must_use]
    pub fn transform_point(self, point: Offset) -> Offset {
        let point = self.0 * Point::new(f64::from(point.x), f64::from(point.y));
        Offset::new(point.x as f32, point.y as f32)
    }

    /// Maps a displacement through the linear part of this affine transform.
    /// Unlike a point, a vector does not include the translation.
    #[must_use]
    pub fn transform_vector(self, vector: Offset) -> Offset {
        let [a, b, c, d, _, _] = self.0.as_coeffs();
        let (x, y) = (f64::from(vector.x), f64::from(vector.y));
        Offset::new((a * x + c * y) as f32, (b * x + d * y) as f32)
    }

    #[must_use]
    pub fn inverse_transform_point(self, point: Offset) -> Option<Offset> {
        self.inverse().map(|inverse| inverse.transform_point(point))
    }

    #[must_use]
    pub fn transform_rect_bbox(self, rect: Rect) -> Rect {
        let [left, top, right, bottom] = self.rect_bbox_edges(rect);
        Rect::from_origin_size(
            Offset::new(left as f32, top as f32),
            Size::new((right - left) as f32, (bottom - top) as f32),
        )
    }

    /// Projects a rectangle without panicking when the affine or its bounds
    /// cannot be represented in logical f32 geometry.
    #[must_use]
    pub fn try_transform_rect_bbox(self, rect: Rect) -> Option<Rect> {
        if !self.0.is_finite()
            || !(rect.origin.x + rect.size.width).is_finite()
            || !(rect.origin.y + rect.size.height).is_finite()
        {
            return None;
        }
        let [left, top, right, bottom] = self.rect_bbox_edges(rect);
        let size = Size::maybe_new((right - left) as f32, (bottom - top) as f32)?;
        let (left, top) = (left as f32, top as f32);
        if !(left + size.width).is_finite() || !(top + size.height).is_finite() {
            return None;
        }
        Some(Rect::from_origin_size(Offset::new(left, top), size))
    }

    fn rect_bbox_edges(self, rect: Rect) -> [f64; 4] {
        // Retained placements are generally axis-aligned. Keep this fast
        // path, and use the same f32 input edge rounding as the general one.
        let [a, b, c, d, e, f] = self.0.as_coeffs();
        let x0 = f64::from(rect.origin.x);
        let y0 = f64::from(rect.origin.y);
        let x1 = f64::from(rect.origin.x + rect.size.width);
        let y1 = f64::from(rect.origin.y + rect.size.height);
        if b == 0.
            && c == 0.
            && rect.origin.x.is_finite()
            && rect.origin.y.is_finite()
            && rect.size.width.is_finite()
            && rect.size.height.is_finite()
        {
            let (x0, x1) = (a * x0 + e, a * x1 + e);
            let (y0, y1) = (d * y0 + f, d * y1 + f);
            [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
        } else {
            let rect = self.0.transform_rect_bbox(kurbo::Rect::new(x0, y0, x1, y1));
            [rect.x0, rect.y0, rect.x1, rect.y1]
        }
    }
}

bitflags::bitflags! {
    /// Multi-dimensional damage invalidation representation across independent retained runtime phases.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct Invalidation: u8 {
        /// No invalidation required.
        const NONE = 0;
        /// Subtree widget build / structural reconciliation required.
        const BUILD = 1 << 0;
        /// Layout measurement and positioning recalculation required.
        const LAYOUT = 1 << 1;
        /// Picture display list re-recording required.
        const PAINT = 1 << 2;
        /// Retained compositor layer properties or transforms modified.
        const COMPOSITE = 1 << 3;
        /// Accessibility semantics tree update required.
        const SEMANTICS = 1 << 4;
        /// Hit-test routing / pointer target cache update required.
        const HIT_TEST = 1 << 5;
    }
}

/// Alias for [`Invalidation`] for backwards compatibility.
pub type DirtyFlags = Invalidation;

/// A type that can be linearly interpolated between two values.
pub trait Lerp {
    /// Linearly interpolates between `self` and `other` with parameter `t` in `[0.0, 1.0]`.
    #[must_use]
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Lerp for f64 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self + (other - self) * f64::from(t)
    }
}

/// Flutter's IntTween rounds to the nearest integer, with ties away from zero.
impl Lerp for i32 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        let begin = f64::from(*self);
        (begin + (f64::from(*other) - begin) * f64::from(t)).round() as Self
    }
}

impl Lerp for i64 {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        if t == 0. || self == other {
            *self
        } else if t == 1. {
            *other
        } else {
            let delta = i128::from(*other) - i128::from(*self);
            (*self as f64 + delta as f64 * f64::from(t)).round() as Self
        }
    }
}

/// Pairs interpolate component-wise, so one implicit animation can carry
/// values that change together.
impl<A: Lerp, B: Lerp> Lerp for (A, B) {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        (self.0.lerp(&other.0, t), self.1.lerp(&other.1, t))
    }
}

impl Lerp for Offset {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            x: self.x.lerp(&other.x, t),
            y: self.y.lerp(&other.y, t),
        }
    }
}

/// Extrapolates like Flutter's `Size.lerp`: an overshooting `t` can yield a
/// negative extent, which callers that need a layout size must clamp.
impl Lerp for Size {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            width: self.width.lerp(&other.width, t),
            height: self.height.lerp(&other.height, t),
        }
    }
}

/// Flutter's nullable SizeTween treats one null endpoint as a zero size.
impl Lerp for Option<Size> {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        match (self, other) {
            (None, None) => None,
            (begin, end) => Some(
                begin
                    .unwrap_or(Size::ZERO)
                    .lerp(&end.unwrap_or(Size::ZERO), t),
            ),
        }
    }
}

/// Flutter's `Matrix4Tween.lerp`: both matrices are decomposed into
/// translation, rotation quaternion and scale (vector_math's
/// `Matrix4.decompose`); translation and scale interpolate linearly and the
/// rotation by a normalized quaternion lerp, then the parts recompose. Skew is
/// lost, as in Flutter.
impl Lerp for Transform {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        let t = f64::from(t);
        let (begin_translation, begin_rotation, begin_scale) = decompose(self.0);
        let (end_translation, end_rotation, end_scale) = decompose(other.0);
        let mix = |a: f64, b: f64| a * (1.0 - t) + b * t;
        let translation = [
            mix(begin_translation[0], end_translation[0]),
            mix(begin_translation[1], end_translation[1]),
        ];
        let mut rotation = [0.0; 4];
        for (value, (&begin, &end)) in rotation
            .iter_mut()
            .zip(begin_rotation.iter().zip(end_rotation.iter()))
        {
            *value = mix(begin, end);
        }
        let length = rotation
            .iter()
            .map(|value| value * value)
            .sum::<f64>()
            .sqrt();
        if length != 0.0 {
            for value in &mut rotation {
                *value /= length;
            }
        }
        let scale = [
            mix(begin_scale[0], end_scale[0]),
            mix(begin_scale[1], end_scale[1]),
        ];
        Self(compose(translation, rotation, scale))
    }
}

/// vector_math's `Matrix4.decompose` for a 2D affine embedded in a 4x4
/// matrix: translation, an `[x, y, z, w]` quaternion, and the x/y scale.
fn decompose(affine: Affine) -> ([f64; 2], [f64; 4], [f64; 2]) {
    let [a, b, c, d, e, f] = affine.as_coeffs();
    let mut sx = a.hypot(b);
    let sy = c.hypot(d);
    if a * d - b * c < 0.0 {
        sx = -sx;
    }
    // The normalized 3x3 rotation block, `m[row][column]`; the z column and
    // row are the identity's.
    let m = [
        [a / sx, c / sy, 0.0],
        [b / sx, d / sy, 0.0],
        [0.0, 0.0, 1.0],
    ];
    ([e, f], quaternion_from_rotation(m), [sx, sy])
}

/// vector_math's `Quaternion.setFromRotation`.
fn quaternion_from_rotation(m: [[f64; 3]; 3]) -> [f64; 4] {
    let mut q = [0.0; 4];
    let trace = m[0][0] + m[1][1] + m[2][2];
    if trace > 0.0 {
        let mut s = (trace + 1.0).sqrt();
        q[3] = s * 0.5;
        s = 0.5 / s;
        q[0] = (m[2][1] - m[1][2]) * s;
        q[1] = (m[0][2] - m[2][0]) * s;
        q[2] = (m[1][0] - m[0][1]) * s;
    } else {
        let i = if m[0][0] < m[1][1] {
            if m[1][1] < m[2][2] { 2 } else { 1 }
        } else if m[0][0] < m[2][2] {
            2
        } else {
            0
        };
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        let mut s = (m[i][i] - m[j][j] - m[k][k] + 1.0).sqrt();
        q[i] = s * 0.5;
        s = 0.5 / s;
        q[3] = (m[k][j] - m[j][k]) * s;
        q[j] = (m[j][i] + m[i][j]) * s;
        q[k] = (m[k][i] + m[i][k]) * s;
    }
    q
}

/// vector_math's `Matrix4.compose`, projected back onto the 2D affine.
fn compose(translation: [f64; 2], rotation: [f64; 4], scale: [f64; 2]) -> Affine {
    let [x, y, z, w] = rotation;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy) = (x * x2, x * y2);
    let (yy, zz) = (y * y2, z * z2);
    let wz = w * z2;
    Affine::new([
        (1.0 - (yy + zz)) * scale[0],
        (xy + wz) * scale[0],
        (xy - wz) * scale[1],
        (1.0 - (xx + zz)) * scale[1],
        translation[0],
        translation[1],
    ])
}

impl Lerp for Rect {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            origin: self.origin.lerp(&other.origin, t),
            size: self.size.lerp(&other.size, t),
        }
    }
}

impl Color {
    /// Interpolates encoded sRGBA channels without clamping the factor.
    /// Output channels still saturate to the representable byte range.
    #[must_use]
    pub fn lerp_unclamped(self, other: Self, t: f32) -> Self {
        let mix = |a: u8, b: u8| -> u8 {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self::rgba(
            mix(self.red, other.red),
            mix(self.green, other.green),
            mix(self.blue, other.blue),
            mix(self.alpha, other.alpha),
        )
    }
}

impl Lerp for Color {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self.lerp_unclamped(*other, t.clamp(0.0, 1.0))
    }
}

fn lerp_hue(a: f64, b: f64, t: f64) -> f64 {
    let a = normalize_hue(a);
    let mut delta = normalize_hue(b) - a;
    // Keep the raw direction at exactly half a turn. This makes the
    // two antipodal paths reversible at complementary factors.
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    let angle = a + delta * t;
    if (0.0..360.0).contains(&angle) {
        return angle;
    }
    let folded = angle.rem_euclid(360.0);
    if folded == 360.0 { 0.0 } else { folded }
}

fn lerp_unit_channel(a: f64, b: f64, t: f64) -> f64 {
    if a == b {
        return a;
    }
    // Preserve the operation order of Flutter's lerpDouble. Rewriting as
    // a + (b - a) * t can change a later eight-bit rounding midpoint.
    (a * (1.0 - t) + b * t).clamp(0.0, 1.0)
}

impl Lerp for HslColor {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self.lerp_components(other, f64::from(t))
    }
}

impl Lerp for HsvColor {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self.lerp_components(other, f64::from(t))
    }
}

/// Identifies the invalidation scope required when a property changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChangeImpact {
    /// No visual or layout change.
    #[default]
    None,
    /// Requires only compositor layer property / transform update.
    Composite,
    /// Requires painting display list regeneration without layout changes.
    Paint,
    /// Requires layout measurement and positioning recalculation.
    Layout,
    /// Requires rebuilding widget subtree.
    Build,
}
