//! Outlines for explicitly painted glyphs. Ordinary solid text uses the atlas.
use std::ops::Range;

use incular_core::Offset;
use incular_rendering::{GlyphRun, Path, PathBuilder};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

struct PositionedPen<'a> {
    builder: &'a mut PathBuilder,
    origin: Offset,
}

impl PositionedPen<'_> {
    fn point(&self, x: f32, y: f32) -> Offset {
        self.origin + Offset::new(x, -y)
    }
}

impl OutlinePen for PositionedPen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.builder.move_to(self.point(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.builder.line_to(self.point(x, y));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.builder
            .quadratic_to(self.point(cx, cy), self.point(x, y));
    }

    fn curve_to(&mut self, c0x: f32, c0y: f32, c1x: f32, c1y: f32, x: f32, y: f32) {
        self.builder
            .cubic_to(self.point(c0x, c0y), self.point(c1x, c1y), self.point(x, y));
    }

    fn close(&mut self) {
        self.builder.close();
    }
}

/// Builds a path in the paragraph's coordinates so a brush remains continuous
/// over the whole styled run. Bitmap-only glyphs contribute no outlines.
#[must_use]
pub fn glyph_outline(run: &GlyphRun, glyphs: Range<usize>) -> Option<Path> {
    let glyphs = run.glyphs.get(glyphs)?;
    let face = FontRef::from_index(run.font.bytes(), run.font.face_index()).ok()?;
    let coordinates: smallvec::SmallVec<[NormalizedCoord; 8]> = run
        .font
        .location()
        .coordinates()
        .iter()
        .copied()
        .map(NormalizedCoord::from_bits)
        .collect();
    let outlines = face.outline_glyphs();
    let mut builder = Path::builder();
    for glyph in glyphs {
        let Some(outline) = outlines.get(GlyphId::new(u32::from(glyph.id))) else {
            continue;
        };
        let mut pen = PositionedPen {
            builder: &mut builder,
            origin: run.origin + Offset::new(glyph.offset.x, -glyph.offset.y),
        };
        let settings =
            DrawSettings::unhinted(Size::new(run.font_size), LocationRef::new(&coordinates));
        outline.draw(settings, &mut pen).ok()?;
    }
    let path = builder.build();
    path.bounds()?;
    Some(path)
}
