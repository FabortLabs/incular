use std::sync::Arc;

use incular_assets::{AssetBundle, MemoryAssetBundle};
use incular_config::Constraints;
use incular_core::{
    Size,
    standard_message_codec::{MessageValue, StandardMessageCodec},
};
use incular_rendering::PaintCommand;
use incular_widgets::{
    AssetImage, DefaultAssetBundle, ExactAssetImage, Image, ImageAssetOptions, MediaQuery,
    MediaQueryData, ProviderImage, internal::WidgetTree,
};

const FILE: &str = "assets/image.png";
const PACKAGE: &str = "test_package";
const KEY: &str = "packages/test_package/assets/image.png";
const VARIANT: &str = "packages/test_package/assets/2.0x/image.png";
const RED: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/hashed_asset_1x.png"
);
const BLUE: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/hashed_asset_2x.png"
);

/// image_package_asset_test.dart:9
#[test]
fn the_resolution_aware_provider_prefixes_the_bundle_key() {
    assert_eq!(
        AssetImage::new(FILE).package(PACKAGE).key_name().unwrap(),
        KEY
    );
    assert_eq!(AssetImage::new(FILE).key_name().unwrap(), FILE);
}

/// image_package_asset_test.dart:14
#[test]
fn the_exact_provider_prefixes_the_bundle_key_independently_of_scale() {
    let image = ExactAssetImage::new(FILE).package(PACKAGE).scale(1.5);
    assert_eq!(image.key_name(), KEY);
    assert_eq!(
        image
            .obtain_key(&incular_image::ImageConfiguration::empty())
            .scale,
        1.5
    );
}

fn bundle_with_variants() -> Arc<dyn AssetBundle> {
    use MessageValue::{Float, List, Map, String as Text};
    let manifest = StandardMessageCodec::encode_message(&Map(vec![(
        Text(KEY.into()),
        List(vec![
            Map(vec![(Text("asset".into()), Text(KEY.into()))]),
            Map(vec![
                (Text("asset".into()), Text(VARIANT.into())),
                (Text("dpr".into()), Float(2.)),
            ]),
        ]),
    )]))
    .unwrap()
    .unwrap();
    Arc::new(
        MemoryAssetBundle::new()
            .with("AssetManifest.bin", manifest)
            .with(KEY, RED)
            .with(VARIANT, BLUE),
    )
}

fn painted(image: ProviderImage, ambient: Arc<dyn AssetBundle>) -> ([u8; 4], f64, Size) {
    let mut tree = WidgetTree::new();
    tree.mount(
        DefaultAssetBundle::new(
            ambient,
            MediaQuery::new(
                MediaQueryData {
                    scale_factor: 2.0,
                    ..Default::default()
                },
                image,
            ),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .unwrap();
    let list = tree.paint().expanded();
    let mut images = list.commands().iter().filter_map(|command| match command {
        PaintCommand::Image {
            image, destination, ..
        } => Some((
            image.decoded().pixels()[..4].try_into().unwrap(),
            image.scale(),
            destination.size,
        )),
        _ => None,
    });
    let found = images.next().expect("the bundle produced a painted image");
    assert!(images.next().is_none());
    found
}

/// image_package_asset_test.dart:19
#[test]
fn the_widget_selects_a_package_variant_when_no_scale_is_given() {
    let image = Image::asset_with_options(FILE, ImageAssetOptions::default().package(PACKAGE));
    let provider = image
        .image_provider()
        .unwrap()
        .downcast_ref::<AssetImage>()
        .unwrap();
    assert_eq!(provider.key_name().unwrap(), KEY);
    assert_eq!(
        painted(image, bundle_with_variants()),
        ([0, 0, 255, 255], 2., Size::new(3., 2.))
    );
}

/// image_package_asset_test.dart:26
#[test]
fn the_widget_uses_the_exact_package_asset_when_scale_is_explicit() {
    let options = ImageAssetOptions::default().package(PACKAGE).scale(1.5);
    let image = Image::asset_with_options(FILE, options);
    let provider = image
        .image_provider()
        .unwrap()
        .downcast_ref::<ExactAssetImage>()
        .unwrap();
    assert_eq!(provider.key_name(), KEY);
    let (pixel, scale, size) = painted(image, bundle_with_variants());
    assert_eq!(pixel, [255, 0, 0, 255]);
    assert_eq!(scale, 1.5);
    assert_eq!(size, Size::new(2., 2. / 1.5));

    // Exact loads never need the manifest. An explicit bundle also wins
    // over the inherited one, even though both contain this logical key.
    let explicit = Arc::new(MemoryAssetBundle::new().with(KEY, BLUE));
    let image = Image::asset_with_options(
        FILE,
        ImageAssetOptions::default()
            .package(PACKAGE)
            .scale(1.5)
            .bundle(explicit),
    );
    assert_eq!(painted(image, bundle_with_variants()).0, [0, 0, 255, 255]);
}
