//! The fonts that `[fonts]` in the app's `Incular.toml` lists.

use incular_assets::{AppFiles, AppFont, app_fonts, set_app_asset_bundle};
use incular_text::{
    FontWeight, TextAlign, TextEngine, TextStyle, register_app_font, register_application_font_as,
    register_default_font,
};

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

/// A page starts with the default font when the app's own is slow.
#[test]
fn a_late_font_of_the_app_takes_the_place_of_the_default_one() {
    const DEFAULT: &[u8] = include_bytes!("../../incular-assets/fonts/Inter.ttc");

    let mut engine = TextEngine::with_system_fonts(false);
    let mut fonts = |family: &str| {
        // The default font has both weights, and the app's only one.
        [FontWeight::NORMAL, FontWeight::BOLD].map(|weight| {
            let style = TextStyle::new()
                .font_family(family.to_owned())
                .font_weight(weight);
            let layout = engine.layout("Hello", &style, None, TextAlign::Start);
            layout.lines[0].runs[0].font.bytes().clone()
        })
    };
    register_default_font("Inter", DEFAULT);
    register_application_font_as("Icons", INTER);
    for font in fonts("Inter").iter().chain(&fonts("sans-serif")) {
        assert_eq!(font.as_ref(), DEFAULT);
    }

    // One that can't be read replaces nothing.
    register_application_font_as("Inter", &INTER[..64]);
    assert_eq!(fonts("Inter")[0].as_ref(), DEFAULT);

    let mut own = INTER.to_vec();
    own.extend_from_slice(b"the app's own font");
    register_app_font(AppFont {
        family: "Inter".into(),
        bytes: own.clone().into(),
    });
    for font in fonts("Inter").iter().chain(&fonts("sans-serif")) {
        assert_eq!(font.as_ref(), own);
    }
    assert_eq!(fonts("Icons")[0].as_ref(), INTER);
}
