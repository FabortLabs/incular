//! Draws the colour glyphs of a run, such as emoji, as images.
use super::slots::{self, SlotReach};
use super::*;
use crate::color_glyphs::ColorGlyph;

/// Buffers for one run, reused between runs.
#[derive(Default)]
pub(crate) struct ColorGlyphRun {
    /// Whether each glyph was drawn here. The others are ordinary outlines.
    drawn: Vec<bool>,
    commands: Vec<PaintCommand>,
}

impl ColorGlyphRun {
    pub(super) fn drew(&self, index: usize) -> bool {
        self.drawn[index]
    }
}

impl WgpuRenderer {
    /// Lowers the glyphs of `run` that have a colour version. The caller
    /// draws the others and gives the buffers back.
    pub(super) fn lower_color_glyphs(
        &mut self,
        run: &GlyphRun,
        color: Color,
        surface: GlyphSurface,
        clip: ClipState,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<ColorGlyphRun, RendererError> {
        let mut buffers = std::mem::take(&mut self.color_glyph_run);
        buffers.drawn.clear();
        buffers.commands.clear();
        let (transform, scale) = (surface.transform, surface.scale);
        let request = crate::GlyphRasterRequest::new(run.font_size, f64::from(scale));
        if !request.supported {
            buffers.drawn.resize(run.glyphs.len(), false);
            return Ok(buffers);
        }
        {
            let shared = self.shared.clone();
            let mut resources = shared.inner.resources.lock().expect("shared resource lock");
            for glyph in run.glyphs.iter() {
                let origin = glyph_device_origin(run, glyph.offset, surface);
                let rasterized = resources.color_glyphs.get(
                    &run.font,
                    glyph.id,
                    request.ppem(),
                    glyph_phase(origin),
                    color,
                );
                buffers.drawn.push(rasterized.is_some());
                let Some(ColorGlyph { image, left, top }) = rasterized else {
                    continue;
                };
                let (width, height) = (
                    image.decoded().width() as f32,
                    image.decoded().height() as f32,
                );
                let bearing = Offset::new(left as f32 / scale, top as f32 / scale);
                // Upright text puts texels on device pixels, like the masks of
                // other glyphs, so nothing filters them a second time.
                let (pen, sampling) = match origin {
                    Some(origin) => {
                        let moved = transform.translation_offset();
                        (
                            Offset::new(
                                origin.x.floor() / scale - moved.x,
                                origin.y.floor() / scale - moved.y,
                            ),
                            ImageSampling::Nearest,
                        )
                    }
                    None => (
                        Offset::new(run.origin.x + glyph.offset.x, run.origin.y - glyph.offset.y),
                        ImageSampling::Linear,
                    ),
                };
                buffers.commands.push(PaintCommand::Image {
                    image,
                    source: Rect::from_origin_size(Offset::ZERO, Size::new(width, height)),
                    destination: Rect::from_origin_size(
                        pen + bearing,
                        Size::new(width / scale, height / scale),
                    ),
                    sampling,
                    is_anti_alias: false,
                    opacity: f32::from(color.alpha) / 255.,
                });
            }
        }
        if !buffers.commands.is_empty() {
            // The bitmaps hold the pen's subpixel phase, as masks do.
            self.placed_draw(
                if transform.is_translation() {
                    SlotReach::SNAPPED
                } else {
                    SlotReach::MOVES
                },
                transform,
                slots::Guards {
                    pixel_phase: true,
                    ..Default::default()
                },
            );
            self.lower_commands_into(&buffers.commands, scale, transform, clip, batches)?;
            // The glyph cache decides how long the bitmaps live.
            buffers.commands.clear();
        }
        Ok(buffers)
    }
}
