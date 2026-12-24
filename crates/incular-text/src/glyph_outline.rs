//! Outlines for explicitly painted glyphs. Ordinary solid text uses the atlas.
use std::ops::Range;

use incular_core::Offset;
use incular_rendering::{GlyphRun, Path, PathBuilder};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, pen::PathElement};
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// Adds the outline of one glyph to `builder`, with its origin at `origin`.
fn append_outline(builder: &mut PathBuilder, elements: &[PathElement], origin: Offset) {
    let at = |x: f32, y: f32| origin + Offset::new(x, -y);
    for element in elements {
        match *element {
            PathElement::MoveTo { x, y } => builder.move_to(at(x, y)),
            PathElement::LineTo { x, y } => builder.line_to(at(x, y)),
            PathElement::QuadTo { cx0, cy0, x, y } => builder.quadratic_to(at(cx0, cy0), at(x, y)),
            PathElement::CurveTo {
                cx0,
                cy0,
                cx1,
                cy1,
                x,
                y,
            } => builder.cubic_to(at(cx0, cy0), at(cx1, cy1), at(x, y)),
            PathElement::Close => builder.close(),
        };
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
    let mut elements = Vec::<PathElement>::new();
    for glyph in glyphs {
        let Some(outline) = outlines.get(GlyphId::new(u32::from(glyph.id))) else {
            continue;
        };
        let settings =
            DrawSettings::unhinted(Size::new(run.font_size), LocationRef::new(&coordinates));
        // Every caller in the workspace draws into this pen: skrifa compiles
        // its outline code, about 40 KB, once for each type of pen.
        elements.clear();
        outline.draw(settings, &mut elements).ok()?;
        let origin = run.origin + Offset::new(glyph.offset.x, -glyph.offset.y);
        append_outline(&mut builder, &elements, origin);
    }
    let path = builder.build();
    path.bounds()?;
    Some(path)
}
