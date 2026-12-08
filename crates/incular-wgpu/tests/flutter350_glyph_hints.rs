//! The embedded `FlutterTest` square glyph rasterizes onto exact device rows
//! under FreeType's v35 hinting, as in Flutter's Linux goldens, with the
//! quarter-pixel phase moving coverage between its edge rows. Vertical-only
//! hinting (Windows) keeps the font's half-row edges.
//!
//! Every case needs the pinned face (`INCULAR_FLUTTER_TEST_FONT_PATH`); the
//! golden-shape case is required only when
//! `INCULAR_TEST_REQUIRE_FLUTTER_FONT_HINTS` is set.

use std::{collections::HashSet, sync::Arc};

use incular_rendering::GlyphRun;
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{GlyphAtlas, GlyphHinting, RasterizedGlyph};

fn square_run(path: std::ffi::OsString, font_size: f32) -> Arc<GlyphRun> {
    let bytes = std::fs::read(path).expect("read the embedded FlutterTest face");
    let mut text = TextEngine::new();
    assert!(text.register_font_bytes_as("FlutterTest", bytes));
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
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let run = square_run(path.clone(), 42.);
    // FreeType's v35 interpreter grid-fits both edges onto whole rows, so
    // each quarter-pixel phase splits one row's coverage between the ends.
    assert_phases(
        &run,
        GlyphHinting::FreeTypeV35,
        [
            (0, 42, 255, 255),
            (1, 43, 191, 64),
            (2, 43, 128, 128),
            (3, 43, 64, 191),
        ],
    );
    // Vertical-only hinting runs the font program in backward-compatibility
    // mode, which leaves the edges on half rows.
    assert_phases(
        &run,
        GlyphHinting::Vertical,
        [
            (0, 43, 128, 128),
            (1, 43, 64, 191),
            (2, 42, 255, 255),
            (3, 43, 191, 64),
        ],
    );
    let glyph = raster(&square_run(path, 28.), GlyphHinting::FreeTypeV35, 0);
    assert_eq!((glyph.entry.width, glyph.entry.height), (28, 28));
    assert!(
        glyph
            .bitmap
            .unwrap()
            .iter()
            .all(|&coverage| coverage == 255)
    );
}

#[test]
fn embedded_flutter_test_square_fills_exact_device_rows() {
    if std::env::var_os("INCULAR_TEST_REQUIRE_FLUTTER_FONT_HINTS").is_none() {
        return;
    }
    let path = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .expect("provide the pinned embedded FlutterTest face");
    let glyph = raster(&square_run(path, 42.), GlyphHinting::FreeTypeV35, 0);
    // The reference's 14px font at device ratio 3 covers 42 full rows,
    // not 41 full rows bracketed by two half-coverage rows.
    assert_eq!((glyph.entry.width, glyph.entry.height), (42, 42));
    assert_eq!((glyph.entry.bearing_x, glyph.entry.bearing_y), (0, -10));
    assert!(
        glyph
            .bitmap
            .unwrap()
            .iter()
            .all(|&coverage| coverage == 255)
    );
}
