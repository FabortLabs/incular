//! Colour glyphs, such as emoji, rasterized on the CPU to RGBA bitmaps.
//!
//! A colour glyph is a small picture: a `COLR` graph of filled outlines or a
//! bitmap strike (`sbix`, `CBDT`). It is rasterized once per font, size and
//! subpixel phase and drawn through the image pipeline, so the text pipelines
//! and their single-channel atlas stay as they are. As in Skia, compositing
//! happens on sRGB-encoded values and the text color only contributes its
//! opacity, except where a glyph asks for the foreground color.
use std::sync::Arc;

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use incular_assets::{FontHandle, FontId, FontLocation};
use incular_core::Color;
use incular_core::fast_hash::FastHashMap;
use incular_image::ImageHandle;
use incular_rendering::{BlendMode, blend_premultiplied};
use skrifa::bitmap::{BitmapData, BitmapStrikes, Origin};
use skrifa::color::{Brush, ColorPainter, ColorStop, CompositeMode, Extend, Transform};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::metrics::BoundingBox;
use skrifa::outline::{DrawSettings, OutlineGlyphCollection, pen::PathElement};
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// A `CPAL` entry that stands for the color of the text.
const FOREGROUND: u16 = 0xFFFF;
/// Decoded pixels kept for glyphs that are not on screen.
const MAX_BYTES: usize = 8 << 20;
/// The largest bitmap side; a glyph past it falls back to its outline.
const MAX_SIDE: i32 = 2048;

/// One rasterized colour glyph. `left` and `top` place its bitmap relative to
/// the pen position in device pixels, with y down.
#[derive(Clone)]
pub(crate) struct ColorGlyph {
    pub image: ImageHandle,
    pub left: i32,
    pub top: i32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    font: FontId,
    location: FontLocation,
    ppem_bits: u32,
    glyph: u16,
    phase: [u8; 2],
    /// Zero unless the glyph paints with the text color.
    foreground: [u8; 3],
}

struct Entry {
    /// `None` when the font has no colour version of the glyph.
    glyph: Option<ColorGlyph>,
    used: u64,
}

/// Rasterized colour glyphs shared by the windows of a device.
#[derive(Default)]
pub(crate) struct ColorGlyphs {
    entries: FastHashMap<Key, Entry>,
    /// Fonts with a glyph that paints with the text color.
    foreground_fonts: FastHashMap<FontId, bool>,
    bytes: usize,
    clock: u64,
}

impl ColorGlyphs {
    pub fn get(
        &mut self,
        font: &FontHandle,
        glyph: u16,
        ppem: f32,
        phase: [u8; 2],
        color: Color,
    ) -> Option<ColorGlyph> {
        let uses_foreground = *self
            .foreground_fonts
            .entry(font.id())
            .or_insert_with(|| uses_foreground(font));
        let foreground = if uses_foreground {
            [color.red, color.green, color.blue]
        } else {
            [0; 3]
        };
        self.clock += 1;
        let key = Key {
            font: font.id(),
            location: font.location().clone(),
            ppem_bits: ppem.to_bits(),
            glyph,
            phase,
            foreground,
        };
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.used = self.clock;
            return entry.glyph.clone();
        }
        let rasterized = rasterize(font, glyph, ppem, phase, foreground);
        self.bytes += bytes(rasterized.as_ref());
        self.entries.insert(
            key,
            Entry {
                glyph: rasterized.clone(),
                used: self.clock,
            },
        );
        if self.bytes > MAX_BYTES {
            self.evict();
        }
        rasterized
    }

    /// Drops the least recently used half. A glyph still on screen keeps its
    /// pixels through the draw that holds its image.
    fn evict(&mut self) {
        let mut ages: Vec<_> = self.entries.values().map(|entry| entry.used).collect();
        let middle = ages.len() / 2;
        let (_, &mut oldest_kept, _) = ages.select_nth_unstable(middle);
        self.entries.retain(|_, entry| entry.used >= oldest_kept);
        self.bytes = self
            .entries
            .values()
            .map(|entry| bytes(entry.glyph.as_ref()))
            .sum();
    }
}

fn bytes(glyph: Option<&ColorGlyph>) -> usize {
    glyph.map_or(0, |glyph| glyph.image.decoded().pixels().len())
}

fn uses_foreground(font: &FontHandle) -> bool {
    // Finding out for sure means walking every paint graph. A font without
    // `COLR` cannot name a palette entry, and the others pay a second bitmap
    // only when the same glyph appears in two text colors.
    FontRef::from_index(font.bytes(), font.face_index())
        .is_ok_and(|font| font.table_data(skrifa::Tag::new(b"COLR")).is_some())
}

/// Rasterizes one glyph, or `None` when the font has no colour version.
fn rasterize(
    handle: &FontHandle,
    glyph: u16,
    ppem: f32,
    phase: [u8; 2],
    foreground: [u8; 3],
) -> Option<ColorGlyph> {
    let font = FontRef::from_index(handle.bytes(), handle.face_index()).ok()?;
    let glyph = GlyphId::new(u32::from(glyph));
    let coordinates: Vec<_> = handle
        .location()
        .coordinates()
        .iter()
        .copied()
        .map(NormalizedCoord::from_bits)
        .collect();
    let location = LocationRef::new(&coordinates);
    let units_per_em = f32::from(font.metrics(Size::unscaled(), location).units_per_em);
    if units_per_em <= 0. {
        return None;
    }
    let phase = [f32::from(phase[0]) / 4., f32::from(phase[1]) / 4.];
    if let Some(color) = font.color_glyphs().get(glyph) {
        let scale = ppem / units_per_em;
        let to_device = Matrix([scale, 0., 0., -scale, phase[0], phase[1]]);
        let palettes = font.color_palettes();
        let palette = palettes.get(0);
        let mut painter = Painter {
            outlines: font.outline_glyphs(),
            palette: palette.as_ref().map_or(&[], |palette| palette.colors()),
            foreground: [foreground[0], foreground[1], foreground[2], 255].map(unit),
            location,
            transforms: vec![to_device],
            clips: Vec::new(),
            layers: Vec::new(),
            area: Area::EVERYTHING,
            drawn: Area::NOTHING,
        };
        // The first walk only measures what the glyph covers.
        color.paint(location, &mut painter).ok()?;
        let area = painter.drawn.bitmap()?;
        painter.area = area;
        painter.transforms.truncate(1);
        painter.clips.clear();
        painter.layers = vec![vec![[0.; 4]; area.pixels()]];
        color.paint(location, &mut painter).ok()?;
        return finish(area, painter.layers.swap_remove(0));
    }
    let strike = BitmapStrikes::new(&font).glyph_for_size(Size::new(ppem), glyph)?;
    let (mut source, mut width, mut height) = match strike.data {
        BitmapData::Png(bytes) => {
            let image = incular_image::decode_image_from_list(bytes).ok()?;
            let decoded = image.decoded();
            let pixels = decoded
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| premultiply([p[0], p[1], p[2], p[3]].map(unit)))
                .collect::<Vec<_>>();
            (pixels, decoded.width() as usize, decoded.height() as usize)
        }
        BitmapData::Bgra(bytes) => (
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| [p[2], p[1], p[0], p[3]].map(unit))
                .collect(),
            strike.width as usize,
            strike.height as usize,
        ),
        // A single-channel strike has no color of its own.
        BitmapData::Mask(_) => return None,
    };
    if width == 0 || height == 0 || source.len() != width * height || strike.ppem_y <= 0. {
        return None;
    }
    // The strike's own pixels, y down from the pen, to device pixels.
    let (scale_x, scale_y) = (ppem / strike.ppem_x.max(1.), ppem / strike.ppem_y);
    let units = ppem / units_per_em;
    let mut top = -strike.inner_bearing_y;
    if strike.placement_origin == Origin::BottomLeft {
        top -= height as f32;
    }
    let mut map = Matrix([
        scale_x,
        0.,
        0.,
        scale_y,
        phase[0] + strike.bearing_x * units + strike.inner_bearing_x * scale_x,
        phase[1] - strike.bearing_y * units + top * scale_y,
    ]);
    let area =
        Area::around([map.apply(0., 0.), map.apply(width as f32, height as f32)]).bitmap()?;
    // Skia samples the nearest mip level, then filters within it.
    let level = (1. / scale_y.max(f32::MIN_POSITIVE)).log2().round().max(0.) as u32;
    for _ in 0..level {
        if width < 2 && height < 2 {
            break;
        }
        let (w, h) = ((width / 2).max(1), (height / 2).max(1));
        source = halve(&source, width, height, w, h);
        map.0[0] *= width as f32 / w as f32;
        map.0[3] *= height as f32 / h as f32;
        (width, height) = (w, h);
    }
    let texel = |x: isize, y: isize| {
        if x < 0 || y < 0 || x >= width as isize || y >= height as isize {
            [0.; 4]
        } else {
            source[y as usize * width + x as usize]
        }
    };
    let mut pixels = Vec::with_capacity(area.pixels());
    for y in area.top..area.bottom {
        for x in area.left..area.right {
            let u = (x as f32 + 0.5 - map.0[4]) / map.0[0] - 0.5;
            let v = (y as f32 + 0.5 - map.0[5]) / map.0[3] - 0.5;
            let (left, above) = (u.floor(), v.floor());
            let (fx, fy) = (u - left, v - above);
            let (left, above) = (left as isize, above as isize);
            pixels.push(mix(
                mix(texel(left, above), texel(left + 1, above), fx),
                mix(texel(left, above + 1), texel(left + 1, above + 1), fx),
                fy,
            ));
        }
    }
    finish(area, pixels)
}

/// Box-filters `source` to `w` by `h`, half its size.
fn halve(source: &[[f32; 4]], width: usize, height: usize, w: usize, h: usize) -> Vec<[f32; 4]> {
    let mut half = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (x0, y0) = (x * 2, y * 2);
            let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
            let at = |x: usize, y: usize| source[y * width + x.min(width - 1)];
            half.push(mix(
                mix(at(x0, y0), at(x1, y0), 0.5),
                mix(at(x0, y1), at(x1, y1), 0.5),
                0.5,
            ));
        }
    }
    half
}

/// Converts premultiplied pixels to the straight alpha images hold.
fn finish(area: Area, pixels: Vec<[f32; 4]>) -> Option<ColorGlyph> {
    let mut bytes = Vec::with_capacity(pixels.len() * 4);
    for [red, green, blue, alpha] in pixels {
        let byte = |value: f32| (value * 255.).round().clamp(0., 255.) as u8;
        let straight = |value: f32| if alpha > 0. { byte(value / alpha) } else { 0 };
        bytes.extend([straight(red), straight(green), straight(blue), byte(alpha)]);
    }
    let (width, height) = (area.width() as u32, area.height() as u32);
    Some(ColorGlyph {
        image: ImageHandle::from_rgba8(width, height, bytes).ok()?,
        left: area.left,
        top: area.top,
    })
}

fn unit(value: u8) -> f32 {
    f32::from(value) / 255.
}

fn premultiply([red, green, blue, alpha]: [f32; 4]) -> [f32; 4] {
    [red * alpha, green * alpha, blue * alpha, alpha]
}

fn mix(from: [f32; 4], to: [f32; 4], amount: f32) -> [f32; 4] {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * amount)
}

/// Pixels `left..right` by `top..bottom`.
#[derive(Clone, Copy, PartialEq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Area {
    const EVERYTHING: Self = Self {
        left: i32::MIN / 4,
        top: i32::MIN / 4,
        right: i32::MAX / 4,
        bottom: i32::MAX / 4,
    };
    const NOTHING: Self = Self {
        left: i32::MAX / 4,
        top: i32::MAX / 4,
        right: i32::MIN / 4,
        bottom: i32::MIN / 4,
    };

    /// The pixels touched by the box around `points`.
    fn around(points: impl IntoIterator<Item = Point>) -> Self {
        points.into_iter().fold(Self::NOTHING, |area, p| {
            area.union(Self {
                left: p.x.floor() as i32,
                top: p.y.floor() as i32,
                right: p.x.ceil() as i32,
                bottom: p.y.ceil() as i32,
            })
        })
    }

    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn intersect(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    const fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    const fn width(self) -> usize {
        (self.right - self.left) as usize
    }

    const fn height(self) -> usize {
        (self.bottom - self.top) as usize
    }

    const fn pixels(self) -> usize {
        self.width() * self.height()
    }

    /// This area with a transparent border for filtered edges, unless it is
    /// empty or larger than a glyph bitmap may be.
    fn bitmap(self) -> Option<Self> {
        let grown = Self {
            left: self.left.max(-MAX_SIDE) - 1,
            top: self.top.max(-MAX_SIDE) - 1,
            right: self.right.min(MAX_SIDE) + 1,
            bottom: self.bottom.min(MAX_SIDE) + 1,
        };
        (!self.is_empty()
            && grown.right - grown.left <= MAX_SIDE
            && grown.bottom - grown.top <= MAX_SIDE)
            .then_some(grown)
    }
}

/// `x' = m0 x + m2 y + m4`, `y' = m1 x + m3 y + m5`.
#[derive(Clone, Copy)]
struct Matrix([f32; 6]);

impl Matrix {
    fn apply(self, x: f32, y: f32) -> Point {
        let [a, b, c, d, e, f] = self.0;
        point(a * x + c * y + e, b * x + d * y + f)
    }

    fn then(self, inner: Transform) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let t = inner;
        Self([
            a * t.xx + c * t.yx,
            b * t.xx + d * t.yx,
            a * t.xy + c * t.yy,
            b * t.xy + d * t.yy,
            a * t.dx + c * t.dy + e,
            b * t.dx + d * t.dy + f,
        ])
    }

    fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let determinant = a * d - b * c;
        if determinant == 0. || !determinant.is_finite() {
            return None;
        }
        let [a, b, c, d] = [d, -b, -c, a].map(|value| value / determinant);
        Some(Self([a, b, c, d, -(a * e + c * f), -(b * e + d * f)]))
    }
}

struct Clip {
    area: Area,
    /// Coverage of `area`, row by row; `None` covers it whole.
    mask: Option<Arc<[f32]>>,
}

impl Clip {
    fn coverage(&self, x: i32, y: i32) -> f32 {
        self.mask.as_ref().map_or(1., |mask| {
            mask[(y - self.area.top) as usize * self.area.width() + (x - self.area.left) as usize]
        })
    }
}

/// Paints a `COLR` graph. Without layers it only measures.
struct Painter<'a> {
    outlines: OutlineGlyphCollection<'a>,
    palette: &'a [skrifa::color::Color],
    foreground: [f32; 4],
    location: LocationRef<'a>,
    transforms: Vec<Matrix>,
    /// Each clip already includes the ones below it.
    clips: Vec<Clip>,
    /// Premultiplied pixels of `area`, the group being painted last.
    layers: Vec<Vec<[f32; 4]>>,
    area: Area,
    drawn: Area,
}

impl Painter<'_> {
    fn transform(&self) -> Matrix {
        *self.transforms.last().expect("the device transform")
    }

    fn clip_area(&self) -> Area {
        self.clips.last().map_or(self.area, |clip| clip.area)
    }

    fn color(&self, palette_index: u16, alpha: f32) -> [f32; 4] {
        let mut color = if palette_index == FOREGROUND {
            self.foreground
        } else {
            self.palette
                .get(usize::from(palette_index))
                .map_or([0.; 4], |c| [c.red, c.green, c.blue, c.alpha].map(unit))
        };
        color[3] *= alpha.clamp(0., 1.);
        color
    }

    /// Blends `source`, a premultiplied color per pixel, into the group being
    /// painted, within the current clip.
    fn composite(&mut self, mode: BlendMode, source: impl Fn(i32, i32) -> Option<[f32; 4]>) {
        let clip = self.clips.last();
        let area = clip.map_or(self.area, |clip| clip.area);
        let canvas = self.area;
        let Some(layer) = self.layers.last_mut() else {
            return;
        };
        for y in area.top..area.bottom {
            for x in area.left..area.right {
                let coverage = clip.map_or(1., |clip| clip.coverage(x, y));
                if coverage == 0. {
                    continue;
                }
                let Some(color) = source(x, y) else {
                    continue;
                };
                let pixel = &mut layer
                    [(y - canvas.top) as usize * canvas.width() + (x - canvas.left) as usize];
                *pixel = if mode == BlendMode::SrcOver {
                    let through = 1. - color[3] * coverage;
                    std::array::from_fn(|i| color[i] * coverage + pixel[i] * through)
                } else {
                    mix(*pixel, blend_premultiplied(mode, color, *pixel), coverage)
                };
            }
        }
    }
}

impl ColorPainter for Painter<'_> {
    fn push_transform(&mut self, transform: Transform) {
        self.transforms.push(self.transform().then(transform));
    }

    fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        let mut lines = Vec::new();
        if let Some(outline) = self.outlines.get(glyph) {
            let settings = DrawSettings::unhinted(Size::unscaled(), self.location);
            let mut elements = Vec::<PathElement>::new();
            // An outline that cannot be read covers nothing.
            if outline.draw(settings, &mut elements).is_ok() {
                lines = OutlineLines::flatten(self.transform(), &elements);
            }
        }
        let area = Area::around(lines.iter().flatten().copied()).intersect(self.clip_area());
        let mask = (!self.layers.is_empty() && !area.is_empty()).then(|| {
            let mut mask = coverage(&lines, area);
            if let Some(outer) = self.clips.last().filter(|clip| clip.mask.is_some()) {
                let width = area.width();
                for (index, value) in mask.iter_mut().enumerate() {
                    *value *= outer.coverage(
                        area.left + (index % width) as i32,
                        area.top + (index / width) as i32,
                    );
                }
            }
            mask.into()
        });
        self.clips.push(Clip { area, mask });
    }

    fn push_clip_box(&mut self, clip: BoundingBox) {
        let transform = self.transform();
        let area = Area::around(
            [
                (clip.x_min, clip.y_min),
                (clip.x_max, clip.y_min),
                (clip.x_min, clip.y_max),
                (clip.x_max, clip.y_max),
            ]
            .map(|(x, y)| transform.apply(x, y)),
        )
        .intersect(self.clip_area());
        // A clip box only bounds the glyph, so its edges are not smoothed.
        // One inside a clipped glyph keeps that glyph's coverage.
        let mask = self
            .clips
            .last()
            .filter(|outer| outer.mask.is_some() && !area.is_empty())
            .map(|outer| {
                (area.top..area.bottom)
                    .flat_map(|y| (area.left..area.right).map(move |x| (x, y)))
                    .map(|(x, y)| outer.coverage(x, y))
                    .collect()
            });
        self.clips.push(Clip { area, mask });
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        if self.layers.is_empty() {
            // An unclipped fill has no bounds of its own.
            let area = self.clip_area();
            if area != Area::EVERYTHING && !area.is_empty() {
                self.drawn = self.drawn.union(area);
            }
            return;
        }
        if let Brush::Solid {
            palette_index,
            alpha,
        } = brush
        {
            let color = premultiply(self.color(palette_index, alpha));
            self.composite(BlendMode::SrcOver, |_, _| Some(color));
            return;
        }
        let Some(inverse) = self.transform().inverse() else {
            return;
        };
        let (Brush::LinearGradient { color_stops, .. }
        | Brush::RadialGradient { color_stops, .. }
        | Brush::SweepGradient { color_stops, .. }) = brush
        else {
            return;
        };
        let stops: Vec<_> = color_stops
            .iter()
            .map(|stop: &ColorStop| (stop.offset, self.color(stop.palette_index, stop.alpha)))
            .collect();
        if stops.is_empty() {
            return;
        }
        self.composite(BlendMode::SrcOver, |x, y| {
            let p = inverse.apply(x as f32 + 0.5, y as f32 + 0.5);
            let (at, extend) = gradient_position(&brush, p)?;
            Some(premultiply(gradient_color(&stops, at, extend)))
        });
    }

    fn push_layer(&mut self, _mode: CompositeMode) {
        if !self.layers.is_empty() {
            self.layers.push(vec![[0.; 4]; self.area.pixels()]);
        }
    }

    fn pop_layer_with_mode(&mut self, mode: CompositeMode) {
        if self.layers.len() < 2 {
            return;
        }
        let source = self.layers.pop().expect("the group being painted");
        let canvas = self.area;
        self.composite(blend_mode(mode), |x, y| {
            Some(source[(y - canvas.top) as usize * canvas.width() + (x - canvas.left) as usize])
        });
    }
}

/// Where `p` falls on the gradient's color line, or `None` where it paints
/// nothing.
fn gradient_position(brush: &Brush<'_>, p: Point) -> Option<(f32, Extend)> {
    match *brush {
        Brush::Solid { .. } => None,
        Brush::LinearGradient { p0, p1, extend, .. } => {
            let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
            let length = dx * dx + dy * dy;
            (length > 0.).then_some((((p.x - p0.x) * dx + (p.y - p0.y) * dy) / length, extend))
        }
        Brush::RadialGradient {
            c0,
            r0,
            c1,
            r1,
            extend,
            ..
        } => {
            // The largest t whose circle passes through p and has a radius.
            let (cx, cy, dr) = (c1.x - c0.x, c1.y - c0.y, r1 - r0);
            let (px, py) = (p.x - c0.x, p.y - c0.y);
            let a = cx * cx + cy * cy - dr * dr;
            let b = px * cx + py * cy + r0 * dr;
            let c = px * px + py * py - r0 * r0;
            let inside = |t: &f32| t.is_finite() && r0 + t * dr >= 0.;
            if a.abs() <= f32::EPSILON * (dr * dr).max(1.) {
                return Some(c / (2. * b)).filter(inside).map(|t| (t, extend));
            }
            let root = b * b - a * c;
            if root < 0. {
                return None;
            }
            let root = root.sqrt();
            let (one, two) = ((b + root) / a, (b - root) / a);
            [one.max(two), one.min(two)]
                .into_iter()
                .find(inside)
                .map(|t| (t, extend))
        }
        Brush::SweepGradient {
            c0,
            start_angle,
            end_angle,
            extend,
            ..
        } => {
            // Clockwise in the font's y-up space, from the positive x axis.
            let angle = (-(p.y - c0.y)).atan2(p.x - c0.x).to_degrees();
            let angle = if angle < 0. { angle + 360. } else { angle };
            let sector = end_angle - start_angle;
            if sector == 0. {
                return Some((if angle < start_angle { 0. } else { 1. }, extend));
            }
            Some(((angle - start_angle) / sector, extend))
        }
    }
}

/// The straight-alpha color at `at` on the color line, interpolated like
/// Skia's gradients: unpremultiplied, on sRGB-encoded values.
fn gradient_color(stops: &[(f32, [f32; 4])], at: f32, extend: Extend) -> [f32; 4] {
    let at = match extend {
        Extend::Repeat => at - at.floor(),
        Extend::Reflect => {
            let at = at.rem_euclid(2.);
            if at > 1. { 2. - at } else { at }
        }
        _ => at.clamp(0., 1.),
    };
    let next = stops.partition_point(|(offset, _)| *offset <= at);
    let (Some(&(end, to)), Some(&(start, from))) = (
        stops.get(next),
        next.checked_sub(1).and_then(|index| stops.get(index)),
    ) else {
        // Before the first stop or past the last one.
        return stops[next.min(stops.len() - 1)].1;
    };
    mix(from, to, (at - start) / (end - start))
}

const fn blend_mode(mode: CompositeMode) -> BlendMode {
    match mode {
        CompositeMode::Clear => BlendMode::Clear,
        CompositeMode::Src => BlendMode::Src,
        CompositeMode::Dest => BlendMode::Dst,
        CompositeMode::DestOver => BlendMode::DstOver,
        CompositeMode::SrcIn => BlendMode::SrcIn,
        CompositeMode::DestIn => BlendMode::DstIn,
        CompositeMode::SrcOut => BlendMode::SrcOut,
        CompositeMode::DestOut => BlendMode::DstOut,
        CompositeMode::SrcAtop => BlendMode::SrcAtop,
        CompositeMode::DestAtop => BlendMode::DstAtop,
        CompositeMode::Xor => BlendMode::Xor,
        CompositeMode::Plus => BlendMode::Plus,
        CompositeMode::Screen => BlendMode::Screen,
        CompositeMode::Overlay => BlendMode::Overlay,
        CompositeMode::Darken => BlendMode::Darken,
        CompositeMode::Lighten => BlendMode::Lighten,
        CompositeMode::ColorDodge => BlendMode::ColorDodge,
        CompositeMode::ColorBurn => BlendMode::ColorBurn,
        CompositeMode::HardLight => BlendMode::HardLight,
        CompositeMode::SoftLight => BlendMode::SoftLight,
        CompositeMode::Difference => BlendMode::Difference,
        CompositeMode::Exclusion => BlendMode::Exclusion,
        CompositeMode::Multiply => BlendMode::Multiply,
        CompositeMode::HslHue => BlendMode::Hue,
        CompositeMode::HslSaturation => BlendMode::Saturation,
        CompositeMode::HslColor => BlendMode::Color,
        CompositeMode::HslLuminosity => BlendMode::Luminosity,
        _ => BlendMode::SrcOver,
    }
}

/// An outline in font units being flattened to device-space lines.
struct OutlineLines {
    transform: Matrix,
    lines: Vec<[Point; 2]>,
    start: Point,
    current: Point,
}

impl OutlineLines {
    /// The lines of an outline in font units after `transform`.
    fn flatten(transform: Matrix, elements: &[PathElement]) -> Vec<[Point; 2]> {
        let origin = point(0., 0.);
        let mut outline = Self {
            transform,
            lines: Vec::new(),
            start: origin,
            current: origin,
        };
        for element in elements {
            match *element {
                PathElement::MoveTo { x, y } => outline.move_to(x, y),
                PathElement::LineTo { x, y } => outline.line(transform.apply(x, y)),
                PathElement::QuadTo { cx0, cy0, x, y } => outline.quad_to(cx0, cy0, x, y),
                PathElement::CurveTo {
                    cx0,
                    cy0,
                    cx1,
                    cy1,
                    x,
                    y,
                } => outline.curve_to(cx0, cy0, cx1, cy1, x, y),
                PathElement::Close => outline.close(),
            }
        }
        outline.lines
    }

    fn line(&mut self, to: Point) {
        self.lines.push([self.current, to]);
        self.current = to;
    }

    /// Splits a curve that strays `deviation` device pixels from its chord
    /// into lines within a tenth of a pixel of it.
    fn curve(&mut self, deviation: f32, at: impl Fn(f32) -> Point) {
        let steps = (deviation * 10.).sqrt().ceil().clamp(1., 64.) as usize;
        for step in 1..=steps {
            self.line(at(step as f32 / steps as f32));
        }
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn between(a: Point, b: Point, t: f32) -> Point {
    point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

impl OutlineLines {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.start = self.transform.apply(x, y);
        self.current = self.start;
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (from, control, to) = (
            self.current,
            self.transform.apply(cx, cy),
            self.transform.apply(x, y),
        );
        self.curve(distance(control, between(from, to, 0.5)) / 2., |t| {
            between(between(from, control, t), between(control, to, t), t)
        });
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (from, one, two, to) = (
            self.current,
            self.transform.apply(cx0, cy0),
            self.transform.apply(cx1, cy1),
            self.transform.apply(x, y),
        );
        let bend = distance(one, between(from, to, 1. / 3.))
            .max(distance(two, between(from, to, 2. / 3.)));
        self.curve(bend, |t| {
            let middle = between(one, two, t);
            between(
                between(between(from, one, t), middle, t),
                between(middle, between(two, to, t), t),
                t,
            )
        });
    }

    fn close(&mut self) {
        if self.current != self.start {
            self.line(self.start);
        }
    }
}

/// How much of each pixel of `area` the outline `lines` covers.
fn coverage(lines: &[[Point; 2]], area: Area) -> Vec<f32> {
    let (width, height) = (area.width(), area.height());
    let mut raster = Rasterizer::new(width, height);
    let right = width as f32;
    for [from, to] in lines {
        let local = |p: &Point| point(p.x - area.left as f32, p.y - area.top as f32);
        let (from, to) = (local(from), local(to));
        // The part beside the bitmap still decides what is inside, so it is
        // moved to the edge rather than dropped.
        let mut cuts = [0., 1., 1., 1.];
        let mut count = 1;
        for edge in [0., right] {
            let t = (edge - from.x) / (to.x - from.x);
            if t > 0. && t < 1. {
                cuts[count] = t;
                count += 1;
            }
        }
        if count == 3 && cuts[1] > cuts[2] {
            cuts.swap(1, 2);
        }
        for pair in cuts[..=count].windows(2) {
            let clamp = |p: Point| point(p.x.clamp(0., right), p.y);
            raster.draw_line(
                clamp(between(from, to, pair[0])),
                clamp(between(from, to, pair[1])),
            );
        }
    }
    let mut mask = vec![0.; width * height];
    raster.for_each_pixel(|index, value| mask[index] = value.min(1.));
    mask
}
