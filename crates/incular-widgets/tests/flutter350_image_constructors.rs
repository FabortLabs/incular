//! Real decoding via the image convenience constructors and inherited DPR.
#![cfg(not(target_arch = "wasm32"))]

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_assets::MemoryAssetBundle;
use incular_config::Constraints;
use incular_core::{
    Size,
    standard_message_codec::{MessageValue, StandardMessageCodec},
};
use incular_image::ImageError;
use incular_rendering::PaintCommand;
use incular_widgets::{
    DefaultAssetBundle, Image, MediaQuery, MediaQueryData, NetworkImageHttpClient,
    NetworkImageLoader, NetworkImageRequest, NetworkImageResponse, ProviderImage, Widget,
    internal::WidgetTree,
};

const PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/resize_source_50x50.png"
);
const URL: &str = "https://images.example.invalid/image.png";
const DISPLAY: Size = Size {
    width: 75.,
    height: 60.,
};

fn screen(image: ProviderImage, logical: Option<bool>) -> Widget {
    let image = image
        .width(DISPLAY.width)
        .height(DISPLAY.height)
        .cache_width(12)
        .cache_height(15);
    let image = match logical {
        Some(flag) => image.use_logical_cache_size(flag),
        None => image,
    };
    MediaQuery::new(
        MediaQueryData {
            scale_factor: 2.0,
            ..Default::default()
        },
        image,
    )
    .into()
}

fn capture(tree: &mut WidgetTree, wanted: (u32, u32)) -> (u32, u32) {
    let limits = Constraints::loose(Size::new(250., 250.));
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        while has_ready_scheduled_task() {
            assert!(Instant::now() < deadline, "image worker did not settle");
            let _ = run_one_scheduled_task();
        }
        tree.layout(limits).unwrap();
        let list = tree.paint().expanded();
        let mut images = list.commands().iter().filter_map(|command| match command {
            PaintCommand::Image { image, .. } => {
                let decoded = image.decoded();
                Some((decoded.width(), decoded.height()))
            }
            _ => None,
        });
        if let Some(actual) = images.next() {
            assert!(images.next().is_none());
            assert_eq!(tree.root_layout_size(), Some(DISPLAY));
            return actual;
        }
        assert!(Instant::now() < deadline, "waiting on image at {wanted:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn check_all_flags(make: impl Fn(Option<bool>) -> Widget) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(None)).unwrap();
    for (flag, expected) in [
        (None, (12, 15)),
        (Some(false), (12, 15)),
        (Some(true), (24, 30)),
        (Some(false), (12, 15)),
    ] {
        tree.update(root, make(flag)).unwrap();
        assert_eq!(capture(&mut tree, expected), expected);
    }
}

#[test]
fn memory_constructor_applies_logical_cache_dimensions_to_decoded_pixels() {
    check_all_flags(|logical| screen(Image::memory(PNG), logical));
}

#[test]
fn asset_constructor_applies_logical_cache_dimensions_inside_the_selected_bundle() {
    let manifest = StandardMessageCodec::encode_message(&MessageValue::Map(vec![]))
        .unwrap()
        .unwrap();
    let bundle = Arc::new(
        MemoryAssetBundle::new()
            .with("AssetManifest.bin", manifest)
            .with("image.png", PNG),
    );
    check_all_flags(|logical| {
        DefaultAssetBundle::new(bundle.clone(), screen(Image::asset("image.png"), logical)).into()
    });
}

#[test]
fn native_file_constructor_accepts_a_path_before_decoding_it() {
    let fixture = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-widgets"))
        .join("tests/missing-image-for-construction-probe.png");
    assert!(!fixture.exists());
    let _ = Image::file(fixture);
}

#[test]
fn native_file_constructor_applies_logical_cache_dimensions_to_the_file() {
    let fixture = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-widgets"))
        .join(
            "../../audits/flutter-3.50.0-parity/reference-probes/fixtures/resize_source_50x50.png",
        );
    check_all_flags(|logical| screen(Image::file(&fixture), logical));
}

#[derive(Default)]
struct Client(AtomicUsize);

impl NetworkImageHttpClient for Client {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        assert_eq!(request.uri(), URL);
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(NetworkImageResponse::new(
            200,
            Some(PNG.len() as u64),
            std::iter::once(Ok(PNG.to_vec())),
        ))
    }
}

#[test]
fn network_constructor_applies_logical_cache_dimensions_and_reuses_physical_variants() {
    let client = Arc::new(Client::default());
    let workers = Rc::new(RefCell::new(Vec::new()));
    let loader = NetworkImageLoader::new(client.clone(), {
        let workers = workers.clone();
        move |job| {
            workers.borrow_mut().push(std::thread::spawn(job));
            Ok(())
        }
    });
    check_all_flags(|logical| {
        screen(
            Image::network(&loader, NetworkImageRequest::new(URL)),
            logical,
        )
    });
    for worker in workers.take() {
        worker.join().unwrap();
    }
    assert_eq!(client.0.load(Ordering::Relaxed), 2);
}
