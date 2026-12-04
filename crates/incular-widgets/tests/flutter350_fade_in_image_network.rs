//! Mounted FadeInImage provider constructors with decoded cache geometry.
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

use incular_animation::{
    Curve,
    scheduler::{has_ready_scheduled_task, run_one_scheduled_task},
};
use incular_assets::MemoryAssetBundle;
use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{
    Rect, Size,
    standard_message_codec::{MessageValue, StandardMessageCodec},
};
use incular_image::{ImageError, ImageId};
use incular_rendering::PaintCommand;
use incular_widgets::{
    BoxFit, DefaultAssetBundle, FadeInImage, FadeInImageTransition, MediaQuery,
    NetworkImageHttpClient, NetworkImageJob, NetworkImageLoader, NetworkImageRequest,
    NetworkImageResponse, Widget, internal::WidgetTree,
};

const PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/resize_source_50x50.png"
);
const URL: &str = "https://images.example.invalid/target.png";
const DISPLAY: Size = Size {
    width: 75.,
    height: 60.,
};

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

fn build_network() -> (
    NetworkImageLoader,
    Arc<Client>,
    Rc<RefCell<Vec<NetworkImageJob>>>,
) {
    let client = Arc::new(Client::default());
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let queue = jobs.clone();
    let loader = NetworkImageLoader::new(client.clone(), move |job| {
        queue.borrow_mut().push(job);
        Ok(())
    });
    (loader, client, jobs)
}

fn make_fade(loader: &NetworkImageLoader, asset: bool) -> FadeInImage {
    let request = NetworkImageRequest::new(URL);
    if asset {
        FadeInImage::asset_network(loader, request, "image.png")
    } else {
        FadeInImage::memory_network(loader, request, PNG)
    }
}

fn screen(image: FadeInImage, asset: bool) -> Widget {
    let image = image
        .width(DISPLAY.width)
        .height(DISPLAY.height)
        .fit(BoxFit::Fill)
        .fade_out_duration(Duration::ZERO)
        .fade_in_duration(Duration::ZERO);
    let root: Widget = MediaQuery::new(
        RuntimeEnvironment {
            scale_factor: 2.,
            ..Default::default()
        },
        image,
    )
    .into();
    if !asset {
        return root;
    }
    let manifest = StandardMessageCodec::encode_message(&MessageValue::Map(vec![]))
        .unwrap()
        .unwrap();
    let bundle = Arc::new(
        MemoryAssetBundle::new()
            .with("AssetManifest.bin", manifest)
            .with("image.png", PNG),
    );
    DefaultAssetBundle::new(bundle, root).into()
}

#[derive(Debug, PartialEq)]
struct ImagePaint {
    id: ImageId,
    pixels: (u32, u32),
    destination: Rect,
}

fn images(tree: &mut WidgetTree) -> Vec<ImagePaint> {
    tree.layout(Constraints::loose(Size::new(280., 220.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| {
            let PaintCommand::Image {
                image, destination, ..
            } = command
            else {
                return None;
            };
            let decoded = image.decoded();
            Some(ImagePaint {
                id: image.id(),
                pixels: (decoded.width(), decoded.height()),
                destination: *destination,
            })
        })
        .collect()
}

fn wait_for_image(
    tree: &mut WidgetTree,
    expected: (u32, u32),
    previous: Option<ImageId>,
) -> ImagePaint {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        while has_ready_scheduled_task() {
            assert!(Instant::now() < deadline);
            let _ = run_one_scheduled_task();
        }
        if let [image] = images(tree).as_slice()
            && image.pixels == expected
            && previous != Some(image.id)
        {
            assert_eq!(tree.root_layout_size(), Some(DISPLAY));
            assert_eq!(image.destination.size, DISPLAY);
            return ImagePaint {
                id: image.id,
                pixels: image.pixels,
                destination: image.destination,
            };
        }
        assert!(
            Instant::now() < deadline,
            "waiting for {expected:?}; got {:?}",
            images(tree)
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn load_controls(
    asset: bool,
    configure: impl FnOnce(FadeInImage) -> FadeInImage,
    placeholder: (u32, u32),
    target: (u32, u32),
) {
    let (loader, client, jobs) = build_network();
    let mut tree = WidgetTree::new();
    tree.mount(screen(configure(make_fade(&loader, asset)), asset))
        .unwrap();
    let placeholder = wait_for_image(&mut tree, placeholder, None);
    assert_eq!(
        client.0.load(Ordering::Relaxed),
        0,
        "target is actually still loading"
    );
    assert_eq!(loader.pending_image_count(), 1);
    let worker = std::thread::spawn(jobs.borrow_mut().pop().unwrap());
    wait_for_image(&mut tree, target, Some(placeholder.id));
    worker.join().unwrap();
    assert!(jobs.borrow().is_empty());
    assert_eq!(client.0.load(Ordering::Relaxed), 1);
}

#[test]
fn memory_placeholder_and_target_use_their_own_physical_cache_dimensions() {
    load_controls(
        false,
        |image| {
            image
                .placeholder_cache_size(Some(20), Some(30))
                .image_cache_size(Some(40), Some(50))
        },
        (20, 30),
        (40, 50),
    );
}

#[test]
fn missing_cache_dimensions_leave_both_original_decodes_unresized() {
    // The same payload is served by distinct memory and network providers.
    // The request count additionally proves we did not substitute the placeholder.
    load_controls(
        false,
        |image| image.use_logical_cache_size(true),
        (50, 50),
        (50, 50),
    );
}

#[test]
fn logical_cache_size_applies_to_both_memory_or_asset_and_network() {
    for asset in [false, true] {
        for logical in [false, true] {
            let scale = if logical { 2 } else { 1 };
            load_controls(
                asset,
                |image| {
                    image
                        .placeholder_cache_size(Some(10), Some(9))
                        .image_cache_size(Some(12), Some(8))
                        .use_logical_cache_size(logical)
                },
                (10 * scale, 9 * scale),
                (12 * scale, 8 * scale),
            );
        }
    }
}

#[cfg(debug_assertions)]
#[test]
fn both_network_constructors_reject_either_fade_out_override_in_overlap_mode() {
    for asset in [false, true] {
        let (loader, client, _jobs) = build_network();
        let make = || make_fade(&loader, asset).transition(FadeInImageTransition::FadeInOver);
        for invalid in [
            make().fade_out_duration(Duration::from_millis(25)),
            make().fade_out_curve(Curve::Linear),
        ] {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Widget::from(invalid)));
            let error = result
                .err()
                .expect("explicit fade-out setting must be rejected");
            let message = error
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| error.downcast_ref::<String>().map(String::as_str))
                .unwrap();
            assert!(message.contains("fadeOutDuration and fadeOutCurve must be omitted"));
        }
        assert_eq!(client.0.load(Ordering::Relaxed), 0);
    }
}
