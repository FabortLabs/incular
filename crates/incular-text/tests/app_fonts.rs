//! The fonts that `[fonts]` in the app's `Incular.toml` lists.

use incular_assets::{AppFiles, app_fonts, set_app_asset_bundle};
use incular_text::{TextAlign, TextEngine, TextStyle};

const INTER: &[u8] = include_bytes!("../../../harness/flutter/fonts/Inter-Regular.ttf");

/// The app's files are chosen once a process, so nextest runs this alone.
#[test]
fn every_engine_starts_with_the_fonts_of_the_app() {
    // The trailer, which TrueType ignores, tells this file from an installed
    // Inter.
    let mut bytes = INTER.to_vec();
    bytes.extend_from_slice(b"the app's own font");
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("brand.ttf"), &bytes).unwrap();
    let config = "[fonts]\n\"Brand Sans\" = \"brand.ttf\"\n";
    std::fs::write(app.path().join("Incular.toml"), config).unwrap();
    let files = AppFiles::read(app.path()).unwrap().unwrap();
    assert!(set_app_asset_bundle(files.into_bundle()));

    let shaped = || {
        let style = TextStyle::new().font_family("Brand Sans");
        let layout = TextEngine::new().layout("Hello", &style, None, TextAlign::Start);
        layout.lines[0].runs[0].font.bytes().clone()
    };
    let here = shaped();
    assert_eq!(here.as_ref(), bytes);
    // All engines, on any thread, share the one copy.
    let elsewhere = std::thread::spawn(move || shaped()).join().unwrap();
    for font in [&here, &elsewhere] {
        assert_eq!(font.as_ref().as_ptr(), app_fonts()[0].bytes.as_ptr());
    }
}
