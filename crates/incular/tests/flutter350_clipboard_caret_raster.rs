//! Exact pinned clipboard caret scenes, rendered through the native wgpu path.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

#[path = "../../incular-runtime/tests/support/flutter350_clipboard_caret.rs"]
mod fixture;

use incular_config::TargetPlatform;
use incular_image::{ImageProvider, MemoryImage};
use incular_wgpu::WgpuRenderer;
use std::path::PathBuf;

#[test]
fn paste_retains_focus_and_paints_the_original_caret_bounds() {
    let require_exact = std::env::var_os("INCULAR_CARET_REQUIRE_EXACT").is_some();
    let required = std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_some() || require_exact;
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if !required => {
            eprintln!("No wgpu renderer for clipboard caret: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };
    const REFERENCE_DIR: &str = concat!(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../incular"),
        "/../../audits/flutter-3.50.0-parity/reference-probes/fixtures/clipboard_caret_raster/"
    );
    let fixtures = [
        (TargetPlatform::Android, " ", None, 0., "original-0.png"),
        (TargetPlatform::Android, " ", None, 3., "original-1.png"),
        (
            TargetPlatform::Ios,
            "Hello world!",
            None,
            0.,
            "original-2.png",
        ),
        (
            TargetPlatform::MacOs,
            "Hello world!",
            None,
            0.,
            "original-2.png",
        ),
        (
            TargetPlatform::Ios,
            "Hello world!",
            Some(30.),
            0.,
            "original-3.png",
        ),
        (
            TargetPlatform::MacOs,
            "Hello world!",
            Some(30.),
            0.,
            "original-3.png",
        ),
    ];

    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular"))
                .join("../../.tmp/FlutterTest.ttf")
        });
    let mut failures = Vec::new();
    for (platform, text, height, radius, file) in fixtures {
        let Some(scene) = fixture::capture_after_paste(platform, text, height, radius, 14., &font)
        else {
            assert!(!required, "missing pinned FlutterTest fixture");
            return;
        };
        let native = renderer.capture_layer_image(&scene).unwrap();
        let reference = MemoryImage::new(std::fs::read(format!("{REFERENCE_DIR}{file}")).unwrap())
            .load()
            .unwrap();
        let reference = reference.decoded();
        assert_eq!((native.width, native.height), (800, 600));
        assert_eq!(
            (native.width, native.height),
            (reference.width(), reference.height())
        );
        let expected = reference.pixels();
        assert_eq!(native.rgba8.len(), expected.len());

        let mut differs = 0;
        let mut unexpected = 0;
        let mut first_unexpected = None;
        let mut first_difference = None;
        for (i, (a, e)) in native
            .rgba8
            .chunks_exact(4)
            .zip(expected.chunks_exact(4))
            .enumerate()
        {
            if a == e || (a[3] == 0 && e[3] == 0) {
                continue;
            }
            let (x, y) = (i % 800, i / 800);
            differs += 1;
            first_difference.get_or_insert((x, y, a, e));
            let alpha_delta = a[3].abs_diff(e[3]);
            let same_blue = a[..3]
                .iter()
                .zip([33u8, 150, 243])
                .all(|(&actual, expected)| {
                    // Compare premultiplied ink. Straight RGB at alpha 2 has
                    // only three representable values after unpremultiplying.
                    let premultiply = |v| (u16::from(v) * u16::from(a[3]) + 127) / 255;
                    premultiply(actual).abs_diff(premultiply(expected)) <= 1
                });
            // The pinned rounded caret has exactly 20 fractional pixels.
            // Straight edges, opaque interior and transparent exterior
            // remain byte-for-byte checks.
            let rounded_fringe =
                radius != 0. && (1..255).contains(&e[3]) && alpha_delta <= 24 && same_blue;
            // At 14 ppem the glyph mask, not the caret, differs on precisely
            // the two horizontal edges of the painted FlutterTest rectangles.
            // Do not permit any difference over the caret or in the gap
            // for the space between words.
            let bottom_glyph_alpha = expected[(23 * 800 + x) * 4 + 3];
            let glyph_fringe = matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs)
                && (y == 10 || y == 24)
                && x < 168
                && bottom_glyph_alpha == 221
                && a[..3] == [0, 0, 0]
                && alpha_delta <= if y == 10 { 142 } else { 79 };
            if !rounded_fringe && !glyph_fringe {
                unexpected += 1;
                first_unexpected.get_or_insert((x, y, a, e));
            }
        }
        if unexpected > 0 || (require_exact && differs > 0) {
            failures.push(format!(
                "{platform:?} {file}: {differs} pixels differ, {unexpected} outside known fringes; first outside {first_unexpected:?}, first total {first_difference:?}",
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
