#![allow(dead_code)]

#[path = "../main.rs"]
mod example;
#[test]
fn scenario_contract_is_valid() {
    example::example_support::assert_scenario(example::simulations::SCENARIO);
}

/// `cargo incular` packages what `Incular.toml` lists, and the window's pixel
/// ratio picks the picture.
#[test]
fn the_files_ship_with_the_app() {
    use incular::{assets::AppFiles, prelude::*};
    use std::{path::Path, sync::Arc};

    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/images");
    let files = AppFiles::read(&app).unwrap().expect("an Incular.toml");
    let (family, fonts) = files.fonts().next().expect("a font");
    assert_eq!(
        (family, fonts),
        ("Poster", &["assets/fonts/Inter-Bold.ttf".to_owned()][..])
    );
    let balloon = AssetImage::new("assets/balloon.png").bundle(Arc::new(files.into_bundle()));
    for (ratio, size) in [(1.0, 96), (2.0, 192), (3.0, 288)] {
        let configuration = ImageConfiguration::new().device_pixel_ratio(ratio);
        let image = balloon.load_with(&configuration).unwrap();
        let decoded = image.decoded();
        assert_eq!((decoded.width(), decoded.height()), (size, size));
    }
}
