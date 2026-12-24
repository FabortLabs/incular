//! Parse font tables once; decode outlines only for requested atlas glyphs.
//!
//! Outlines are fitted to the pixel grid as [`GlyphHinting`] says, always
//! with linear horizontal metrics. Coverage is sampled on a 4-by-4 grid per
//! pixel, and the text shader applies Skia's mask gamma.
use std::sync::{Arc, Mutex, OnceLock};

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use incular_assets::{FontBytes, FontLocation};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{
    DrawSettings, Engine, GlyphStyles, HintingInstance, HintingOptions, OutlineGlyph,
    OutlineGlyphCollection, OutlineGlyphFormat, OutlinePen, SmoothMode, Target,
};
use skrifa::raw::{TableProvider, tables::gasp::GaspRangeBehavior};
use skrifa::{FontRef, GlyphId, MetadataProvider};

self_cell::self_cell! {
    struct SharedFont {
        owner: FontBytes,
        #[covariant]
        dependent: FontRef,
    }
}

/// How glyph outlines are fitted to the pixel grid, by default as Flutter's
/// text looks on the platform.
///
/// Flutter asks each platform's font engine for slight hinting, which they
/// take differently. Another platform's look is useful to compare with its
/// screenshots; see [`GlyphAtlas::with_hinting`](crate::GlyphAtlas::with_hinting).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlyphHinting {
    /// Outlines as the font draws them: Core Text on macOS and iOS.
    None,
    /// The font's own instructions, vertically only: `DirectWrite` on Windows.
    /// Small sizes of many fonts, among them the system's, also keep the
    /// edges between pixel rows hard.
    Instructed,
    /// Edges and heights found in the outlines, vertically only: `FreeType`'s
    /// light auto-hinter on Linux, Android and the web. `PostScript` outlines
    /// keep their own hints.
    Light,
}

impl GlyphHinting {
    /// What Flutter's text gets on the platform this is built for.
    #[must_use]
    pub const fn native() -> Self {
        if cfg!(target_vendor = "apple") {
            Self::None
        } else if cfg!(windows) {
            Self::Instructed
        } else {
            Self::Light
        }
    }
}

impl Default for GlyphHinting {
    fn default() -> Self {
        Self::native()
    }
}

pub(crate) struct RasterFont {
    font: SharedFont,
    hinting: GlyphHinting,
    /// The options for [`GlyphHinting::Light`]. Finding the glyphs' scripts
    /// reads the whole character map, so it is done once.
    light: OnceLock<HintingOptions>,
    /// Bounded hinting state by device size and normalized location.
    hinters: Mutex<Vec<RetainedHinter>>,
    /// Outline segment buffer reused across glyph rasterizations.
    scratch: Mutex<Vec<Segment>>,
}

struct RetainedHinter {
    ppem_bits: u32,
    location: FontLocation,
    instance: Option<Arc<HintingInstance>>,
    smooth_rows: bool,
}

/// Whether `DirectWrite` smooths `font`'s edges vertically at this size as
/// Skia asks it to: as the font's `gasp` table says, or without a modern one,
/// unless the font was hinted for older Windows versions.
fn smooths_rows(font: &FontRef<'_>, ppem: f32) -> bool {
    if let Ok(gasp) = font.gasp()
        && gasp.version() >= 1
    {
        let size = ppem.round().max(1.) as u16;
        let range = gasp
            .gasp_ranges()
            .iter()
            .find(|range| range.range_max_ppem() >= size);
        if let Some(range) = range {
            return range
                .range_gasp_behavior()
                .contains(GaspRangeBehavior::GASP_SYMMETRIC_SMOOTHING);
        }
    }
    let instructed = font
        .maxp()
        .is_ok_and(|maxp| maxp.max_size_of_instructions().unwrap_or(0) != 0);
    ppem > 20. || !instructed
}

/// How `FreeType` hints a font when asked for `FT_LOAD_TARGET_LIGHT`.
fn light_hinting(outlines: &OutlineGlyphCollection<'_>) -> HintingOptions {
    let light = Target::Smooth {
        mode: SmoothMode::Light,
        symmetric_rendering: true,
        preserve_linear_metrics: true,
    };
    // A few fonts only take shape through their instructions. They run in
    // full, sideways too.
    let (engine, target) = if outlines.require_interpreter() {
        (Engine::Interpreter, Target::Mono)
    } else if outlines.format() == Some(OutlineGlyphFormat::Glyf) {
        (Engine::Auto(Some(GlyphStyles::new(outlines))), light)
    } else {
        (Engine::Interpreter, light)
    };
    HintingOptions { engine, target }
}

fn normalized_coords(location: &FontLocation) -> Vec<NormalizedCoord> {
    location
        .coordinates()
        .iter()
        .copied()
        .map(NormalizedCoord::from_bits)
        .collect()
}

/// Point samples per pixel along each axis for grayscale glyph coverage.
const SAMPLES: usize = 4;
/// Samples across a pixel when edges between rows stay hard.
const HARD_COLUMNS: usize = 8;
/// Rows per pixel when edges between rows stay hard. Only the middle one
/// counts, thin enough to stand for a line through the pixel's centre.
const HARD_ROWS: usize = 5;
/// Retained hinting instances; each holds the font program's state for one
/// size.
const MAX_HINTERS: usize = 16;

#[derive(Default)]
pub(crate) struct RasterMetrics {
    pub width: usize,
    pub height: usize,
    pub xmin: i32,
    pub ymin: i32,
}

/// Collects outline segments in device pixels, y down, offset by the
/// subpixel phase.
struct SegmentPen {
    dx: f32,
    dy: f32,
    segments: Vec<Segment>,
    start: Point,
    current: Point,
}

#[derive(Clone, Copy)]
enum Segment {
    Line(Point, Point),
    Quad(Point, Point, Point),
    Cubic(Point, Point, Point, Point),
}

impl SegmentPen {
    fn at(&self, x: f32, y: f32) -> Point {
        point(x + self.dx, self.dy - y)
    }
}

impl OutlinePen for SegmentPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.at(x, y);
        self.current = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let next = self.at(x, y);
        self.segments.push(Segment::Line(self.current, next));
        self.current = next;
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let next = self.at(x, y);
        self.segments
            .push(Segment::Quad(self.current, self.at(cx0, cy0), next));
        self.current = next;
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let next = self.at(x, y);
        self.segments.push(Segment::Cubic(
            self.current,
            self.at(cx0, cy0),
            self.at(cx1, cy1),
            next,
        ));
        self.current = next;
    }
    fn close(&mut self) {
        if self.current != self.start {
            self.segments.push(Segment::Line(self.current, self.start));
        }
        self.current = self.start;
    }
}

fn draw_unhinted(
    outline: &OutlineGlyph<'_>,
    ppem: f32,
    location: &FontLocation,
    pen: &mut SegmentPen,
) -> Option<()> {
    let coordinates = normalized_coords(location);
    let settings = DrawSettings::unhinted(Size::new(ppem), LocationRef::new(&coordinates));
    outline.draw(settings, pen).ok().map(|_| ())
}

impl RasterFont {
    pub fn new(bytes: FontBytes, face_index: u32, hinting: GlyphHinting) -> Option<Self> {
        // Keep the parsed tables tied to the original immutable allocation.
        // The cell moves safely and drops the parser before its shared owner.
        SharedFont::try_new(bytes, |bytes| FontRef::from_index(bytes, face_index))
            .ok()
            .map(|font| Self {
                font,
                hinting,
                light: OnceLock::new(),
                hinters: Mutex::new(Vec::new()),
                scratch: Mutex::new(Vec::new()),
            })
    }

    fn take_scratch(&self) -> Vec<Segment> {
        let mut segments = std::mem::take(
            &mut *self
                .scratch
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        segments.clear();
        segments
    }

    fn put_scratch(&self, segments: Vec<Segment>) {
        *self
            .scratch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = segments;
    }

    /// Draws the fitted outline into `pen`; returns whether edges between
    /// pixel rows are smoothed.
    fn outline(
        &self,
        glyph: u16,
        ppem: f32,
        location: &FontLocation,
        pen: &mut SegmentPen,
    ) -> Option<bool> {
        let font = self.font.borrow_dependent();
        let outlines = font.outline_glyphs();
        let outline = outlines.get(GlyphId::new(u32::from(glyph)))?;
        if self.hinting == GlyphHinting::None {
            return draw_unhinted(&outline, ppem, location, pen).map(|()| true);
        }
        let mut hinters = self
            .hinters
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let ppem_bits = ppem.to_bits();
        let index = match hinters
            .iter()
            .position(|hinter| hinter.ppem_bits == ppem_bits && &hinter.location == location)
        {
            Some(index) => index,
            None => {
                if hinters.len() >= MAX_HINTERS {
                    hinters.remove(0);
                }
                let smooth_rows =
                    self.hinting != GlyphHinting::Instructed || smooths_rows(font, ppem);
                let options = if self.hinting == GlyphHinting::Light {
                    self.light.get_or_init(|| light_hinting(&outlines)).clone()
                } else {
                    HintingOptions {
                        engine: Engine::Interpreter,
                        target: Target::Smooth {
                            mode: SmoothMode::Normal,
                            symmetric_rendering: smooth_rows,
                            preserve_linear_metrics: true,
                        },
                    }
                };
                let coordinates = normalized_coords(location);
                let instance = HintingInstance::new(
                    &outlines,
                    Size::new(ppem),
                    LocationRef::new(&coordinates),
                    options,
                )
                .ok()
                .map(Arc::new);
                hinters.push(RetainedHinter {
                    ppem_bits,
                    location: location.clone(),
                    instance,
                    smooth_rows,
                });
                hinters.len() - 1
            }
        };
        let entry = hinters.remove(index);
        // The cache lock protects LRU order, not immutable hinting data.
        // Holding it through the interpreter serializes every cold outline.
        let instance = entry.instance.clone();
        let smooth_rows = entry.smooth_rows;
        hinters.push(entry);
        drop(hinters);
        let drawn = match &instance {
            Some(instance) => outline
                .draw(DrawSettings::hinted(instance, false), pen)
                .is_ok(),
            None => false,
        };
        if !drawn {
            pen.segments.clear();
            draw_unhinted(&outline, ppem, location, pen)?;
        }
        Some(smooth_rows)
    }

    pub fn rasterize_indexed(
        &self,
        glyph: u16,
        ppem: f32,
        phase: [u8; 2],
        location: &FontLocation,
        max_pixels: usize,
    ) -> Option<(RasterMetrics, Vec<u8>)> {
        let mut pen = SegmentPen {
            dx: f32::from(phase[0]) / 4.,
            dy: f32::from(phase[1]) / 4.,
            segments: self.take_scratch(),
            start: point(0., 0.),
            current: point(0., 0.),
        };
        let rasterized = self
            .outline(glyph, ppem, location, &mut pen)
            .and_then(|smooth_rows| {
                Self::rasterize_segments(&pen.segments, smooth_rows, max_pixels)
            });
        self.put_scratch(pen.segments);
        rasterized
    }

    /// Coverage bitmap for one glyph's device-pixel outline segments.
    fn rasterize_segments(
        segments: &[Segment],
        smooth_rows: bool,
        max_pixels: usize,
    ) -> Option<(RasterMetrics, Vec<u8>)> {
        if segments.is_empty() {
            return Some((RasterMetrics::default(), Vec::new()));
        }
        // Rasterize at a multiple of the size; a sub-pixel counts as inside
        // when its centre is, which an area coverage of one half matches.
        let (columns, rows) = if smooth_rows {
            (SAMPLES, SAMPLES)
        } else {
            (HARD_COLUMNS, HARD_ROWS)
        };
        let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
        let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut grow = |p: Point| {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        };
        for segment in segments {
            match *segment {
                Segment::Line(a, b) => [a, b].into_iter().for_each(&mut grow),
                Segment::Quad(a, b, c) => [a, b, c].into_iter().for_each(&mut grow),
                Segment::Cubic(a, b, c, d) => [a, b, c, d].into_iter().for_each(&mut grow),
            }
        }
        if !(min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()) {
            return Some((RasterMetrics::default(), Vec::new()));
        }
        let left = min_x.floor() as i32;
        let top = min_y.floor() as i32;
        let right = max_x.ceil() as i32;
        let bottom = max_y.ceil() as i32;
        let metrics = RasterMetrics {
            width: (right - left).max(0) as usize,
            height: (bottom - top).max(0) as usize,
            xmin: left,
            // Atlas placement uses a bottom bearing in upward-positive font
            // coordinates; outline bounds use downward-positive screen space.
            ymin: -bottom,
        };
        let len = metrics.width.checked_mul(metrics.height)?;
        if len == 0 {
            return Some((RasterMetrics::default(), Vec::new()));
        }
        if len > max_pixels {
            return None;
        }
        let fine = |p: Point| {
            point(
                (p.x - left as f32) * columns as f32,
                (p.y - top as f32) * rows as f32,
            )
        };
        let mut raster = Rasterizer::new(metrics.width * columns, metrics.height * rows);
        for segment in segments {
            match *segment {
                Segment::Line(a, b) => raster.draw_line(fine(a), fine(b)),
                Segment::Quad(a, b, c) => raster.draw_quad(fine(a), fine(b), fine(c)),
                Segment::Cubic(a, b, c, d) => {
                    raster.draw_cubic(fine(a), fine(b), fine(c), fine(d));
                }
            }
        }
        let mut counts = vec![0u8; len];
        raster.for_each_pixel_2d(|x, y, coverage| {
            let row = y as usize % rows;
            if coverage >= 0.5 && (smooth_rows || row == HARD_ROWS / 2) {
                let index = (y as usize / rows) * metrics.width + x as usize / columns;
                counts[index] += 1;
            }
        });
        let levels = (columns * if smooth_rows { rows } else { 1 }) as f32;
        let bitmap = counts
            .into_iter()
            .map(|count| (f32::from(count) * 255. / levels).round() as u8)
            .collect();
        Some((metrics, bitmap))
    }
}
