//! Upstream Skrifa's vertical hinting keeps the `FlutterTest` square's
//! half-row edges. Each quarter-pixel phase changes which rows are covered.

use std::{collections::HashSet, sync::Arc};

use incular_rendering::GlyphRun;
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{GlyphAtlas, RasterizedGlyph};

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

fn raster(run: &GlyphRun, phase: u8) -> RasterizedGlyph {
    GlyphAtlas::new()
        .lookup_or_rasterize_at(run, run.glyphs[0].id, 1., [0, phase], &HashSet::new())
        .expect("square glyph mask")
}

/// Checks each vertical phase's mask height and its first and last rows'
/// coverage; every row between them is fully covered.
fn assert_phases(run: &GlyphRun, phases: [(u8, u16, u8, u8); 4]) {
    for (phase, height, first, last) in phases {
        let glyph = raster(run, phase);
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
    let run = square_run(path, 42.);
    // Vertical-only hinting runs the font program in backward-compatibility
    // mode, which leaves the edges on half rows.
    assert_phases(
        &run,
        [
            (0, 43, 128, 128),
            (1, 43, 64, 191),
            (2, 42, 255, 255),
            (3, 43, 191, 64),
        ],
    );
}
