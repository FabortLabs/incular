//! How the `FlutterTest` square lands on pixel rows with each platform's
//! hinting, and which rows each quarter-pixel phase covers.

use std::{collections::HashSet, sync::Arc};

use incular_rendering::GlyphRun;
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{GlyphAtlas, GlyphHinting, RasterizedGlyph};

fn square_run(font: Vec<u8>, font_size: f32) -> Arc<GlyphRun> {
    let mut text = TextEngine::new();
    assert!(text.register_font_bytes_as("FlutterTest", font));
    let layout = text.layout(
        "a",
        &TextStyle::new()
            .font_family("FlutterTest")
            .font_size(font_size),
        None,
        TextAlign::Start,
    );
    layout.lines[0].runs[0].clone()
}

fn raster(run: &GlyphRun, hinting: GlyphHinting, phase: u8) -> RasterizedGlyph {
    GlyphAtlas::new()
        .with_hinting(hinting)
        .lookup_or_rasterize_at(run, run.glyphs[0].id, 1., [0, phase], &HashSet::new())
        .expect("square glyph mask")
}

/// Checks each vertical phase's mask height and its first and last rows'
/// coverage; every row between them is fully covered.
fn assert_phases(run: &GlyphRun, hinting: GlyphHinting, phases: [(u8, u16, u8, u8); 4]) {
    for (phase, height, first, last) in phases {
        let glyph = raster(run, hinting, phase);
        let mask = glyph.bitmap.expect("fresh mask");
        assert_eq!(
            (glyph.entry.width, glyph.entry.height),
            (42, height),
            "phase {phase}"
        );
        let height = usize::from(height);
        assert!(
            mask[..42].iter().all(|&coverage| coverage == first),
            "phase {phase} top"
        );
        assert!(
            mask[42..42 * (height - 1)]
                .iter()
                .all(|&coverage| coverage == 255),
            "phase {phase} interior"
        );
        assert!(
            mask[42 * (height - 1)..]
                .iter()
                .all(|&coverage| coverage == last),
            "phase {phase} bottom"
        );
    }
}

#[test]
fn embedded_flutter_test_square_device_phase_control() {
    let run = square_run(incular_tests::fonts::flutter_test(), 42.);
    // The font's program leaves the edges on half rows when it may only move
    // points vertically, where they are without hinting too.
    for hinting in [GlyphHinting::None, GlyphHinting::Instructed] {
        assert_phases(
            &run,
            hinting,
            [
                (0, 43, 128, 128),
                (1, 43, 64, 191),
                (2, 42, 255, 255),
                (3, 43, 191, 64),
            ],
        );
    }
}

/// `DirectWrite` smooths no edges between pixel rows at small sizes of fonts
/// made for older Windows versions, so both half rows are full: 15 rows for
/// a 14 px square, as in Flutter on Windows.
#[test]
fn small_instructed_text_keeps_its_rows_hard() {
    let run = square_run(incular_tests::fonts::flutter_test(), 14.);
    let hard = raster(&run, GlyphHinting::Instructed, 0);
    assert_eq!((hard.entry.width, hard.entry.height), (14, 15));
    assert!(hard.bitmap.unwrap().iter().all(|&coverage| coverage == 255));
    let smooth = raster(&run, GlyphHinting::None, 0).bitmap.unwrap();
    assert_eq!((smooth[0], smooth[14 * 14]), (128, 128));
}

/// Light hinting stands an "x" on whole rows and keeps its width.
#[test]
fn light_hinting_fits_heights_to_whole_rows() {
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("Inter", incular_tests::fonts::inter()));
    let style = TextStyle::default().font_family("Inter").font_size(12.);
    let layout = engine.layout("x", &style, None, TextAlign::Start);
    let run = &layout.lines[0].runs[0];
    let rows = |hinting| {
        let glyph = raster(run, hinting, 0);
        let width = usize::from(glyph.entry.width);
        let rows = glyph.bitmap.unwrap();
        let ink = |row: &[u8]| row.iter().map(|&coverage| u32::from(coverage)).sum::<u32>();
        (width, ink(&rows[..width]), ink(&rows[rows.len() - width..]))
    };
    let (natural_width, natural_top, _) = rows(GlyphHinting::None);
    let (width, top, bottom) = rows(GlyphHinting::Light);
    assert_eq!(width, natural_width);
    assert!(natural_top < bottom * 2 / 3, "{natural_top} of {bottom}");
    assert!(top.abs_diff(bottom) <= bottom / 16, "{top} and {bottom}");
}
