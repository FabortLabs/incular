use incular_rendering::GlyphRun;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::{FontRef, MetadataProvider};

/// Decoration geometry supplied by the exact shaped face and variation axes.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct TextDecorationFontMetrics {
    pub ascent: f32,
    pub x_height: Option<f32>,
    /// Positive screen displacement from the baseline, and stroke thickness.
    pub underline: Option<(f32, f32)>,
    pub strikeout: Option<(f32, f32)>,
}

impl TextDecorationFontMetrics {
    #[must_use]
    pub fn read(run: &GlyphRun) -> Option<Self> {
        let face = FontRef::from_index(run.font.bytes(), run.font.face_index()).ok()?;
        let normalized: smallvec::SmallVec<[NormalizedCoord; 8]> = run
            .font
            .location()
            .coordinates()
            .iter()
            .copied()
            .map(NormalizedCoord::from_bits)
            .collect();
        let metrics = face.metrics(Size::new(run.font_size), LocationRef::new(&normalized));
        let displacement =
            |decoration: skrifa::metrics::Decoration| (-decoration.offset, decoration.thickness);
        Some(Self {
            ascent: metrics.ascent,
            x_height: metrics.x_height,
            underline: metrics.underline.map(displacement),
            strikeout: metrics.strikeout.map(displacement),
        })
    }
}
