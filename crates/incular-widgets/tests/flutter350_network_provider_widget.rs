#![cfg(not(target_arch = "wasm32"))]

use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_config::Constraints;
use incular_core::Size;
use incular_image::{ImageError, ImageLoadState};
use incular_rendering::PaintCommand;
use incular_widgets::{
    Image, ImageConfiguration, ImageProvider, NetworkImageHttpClient, NetworkImageJob,
    NetworkImageLoader, NetworkImageRequest, NetworkImageResponse, internal::WidgetTree,
};

const URL: &str = "https://images.example.invalid/3x2.png";
const RED_PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/hashed_asset_1x.png"
);

#[derive(Default)]
struct Client {
    calls: AtomicUsize,
    expected_headers: Option<BTreeMap<String, String>>,
}

impl NetworkImageHttpClient for Client {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        assert_eq!(request.uri(), URL);
        assert_eq!(request.headers(), self.expected_headers.as_ref());
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(NetworkImageResponse::new(
            200,
            Some(RED_PNG.len() as u64),
            RED_PNG.chunks(8).map(|part| Ok(part.to_vec())),
        ))
    }
}

#[test]
fn a_mounted_image_uses_the_pending_network_provider_then_paints_its_decoded_resource() {
    assert_network_image_request(None);
}

#[test]
fn image_provider_passes_custom_headers_from_the_mounted_widget_to_its_transport() {
    assert_network_image_request(Some(BTreeMap::from([("flutter".into(), "flutter".into())])));
}

fn assert_network_image_request(headers: Option<BTreeMap<String, String>>) {
    let client = Arc::new(Client {
        expected_headers: headers.clone(),
        ..Default::default()
    });
    let jobs = Rc::new(RefCell::new(Vec::<NetworkImageJob>::new()));
    let loader = NetworkImageLoader::new(client.clone(), {
        let jobs = jobs.clone();
        move |job| {
            jobs.borrow_mut().push(job);
            Ok(())
        }
    });
    let request = NetworkImageRequest::new(URL);
    let request = if let Some(headers) = headers {
        request.with_headers(headers)
    } else {
        request
    };
    let provider = loader.image(request);
    let frames = Rc::new(RefCell::new(Vec::new()));
    let image = Image::provider(provider.clone()).frame_builder({
        let frames = frames.clone();
        move |_, child, frame, synchronous| {
            frames.borrow_mut().push((frame, synchronous));
            child
        }
    });
    let mut tree = WidgetTree::new();
    let root = tree.mount(image.into()).unwrap();
    let constraints = Constraints::loose(Size::new(100., 100.));
    tree.layout(constraints).unwrap();
    assert_eq!(tree.element_layout_size(root), Some(Size::ZERO));
    assert_eq!(loader.pending_image_count(), 1);
    assert_eq!(client.calls.load(Ordering::Relaxed), 0);
    assert_eq!(*frames.borrow(), [(None, false)]);
    assert!(
        !tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Image { .. }))
    );

    let worker = thread::spawn(jobs.borrow_mut().pop().unwrap());
    let deadline = Instant::now() + Duration::from_secs(3);
    while loader.pending_image_count() != 0 {
        assert!(Instant::now() < deadline);
        if has_ready_scheduled_task() {
            let _ = run_one_scheduled_task();
        } else {
            thread::sleep(Duration::from_millis(1));
        }
    }
    worker.join().unwrap();
    assert!(tree.has_dirty_dependencies());
    tree.layout(constraints).unwrap();

    assert_eq!(*frames.borrow(), [(None, false), (Some(0), false)]);
    assert_eq!(tree.element_layout_size(root), Some(Size::new(3., 2.)));
    let ImageLoadState::Ready(decoded) = provider
        .resolve_cached(&ImageConfiguration::empty(), None)
        .unwrap()
        .state()
    else {
        panic!("loader did not cache the mounted resource");
    };
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command,
                PaintCommand::Image { image, destination, .. } if image.id() == decoded.id()
                    && destination.size == Size::new(3., 2.)
            ))
    );
    assert_eq!(client.calls.load(Ordering::Relaxed), 1);
    assert!(jobs.borrow().is_empty());
}
