//! Real toolbar paste leaves a correctly sized, unclipped focused cursor.
#[path = "support/flutter350_clipboard_caret.rs"]
mod fixture;

use incular_config::TargetPlatform;
use std::path::PathBuf;

fn check(platform: TargetPlatform, text: &str, height: Option<f32>, radius: f32) {
    let font = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-runtime"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    let _ = fixture::capture_after_paste(platform, text, height, radius, 20., &font);
}

#[test]
fn android_paste_keeps_the_requested_wide_rectangular_caret() {
    check(TargetPlatform::Android, " ", None, 0.);
}

#[test]
fn android_paste_paints_the_requested_radius_on_the_wide_caret() {
    check(TargetPlatform::Android, " ", None, 3.);
}

#[test]
fn apple_paste_keeps_the_wide_caret_at_two_pixels_over_default_line_height() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        check(platform, "Hello world!", None, 0.);
    }
}

#[test]
fn apple_paste_centers_the_explicit_taller_caret_with_its_platform_allowance() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        check(platform, "Hello world!", Some(30.), 0.);
    }
}
