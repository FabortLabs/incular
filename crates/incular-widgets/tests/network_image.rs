//! `Image::network` with a placeholder and an error state.
#![cfg(not(target_arch = "wasm32"))]

use std::{cell::RefCell, rc::Rc, sync::Arc};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_config::Constraints;
use incular_core::Size;
use incular_image::ImageError;
use incular_widgets::{
    Image, NetworkImageHttpClient, NetworkImageJob, NetworkImageLoader, NetworkImageRequest,
    NetworkImageResponse, SizedBox, Widget, internal::WidgetTree,
};

const PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/resize_source_50x50.png"
);
const GOOD: &str = "https://images.example.invalid/good.png";
const GONE: &str = "https://images.example.invalid/gone.png";

struct Client;

impl NetworkImageHttpClient for Client {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        let (status, body) = match request.uri() {
            GOOD => (200, PNG.to_vec()),
            _ => (404, Vec::new()),
        };
        Ok(NetworkImageResponse::new(
            status,
            Some(body.len() as u64),
            std::iter::once(Ok(body)),
        ))
    }
}

/// Mounts the image `build` makes, and returns its size while the picture
/// loads and once it has or has not.
fn sizes(build: impl FnOnce() -> Widget) -> [Option<Size>; 2] {
    let jobs = Rc::new(RefCell::new(Vec::<NetworkImageJob>::new()));
    let queue = jobs.clone();
    NetworkImageLoader::new(Arc::new(Client), move |job| {
        queue.borrow_mut().push(job);
        Ok(())
    })
    .make_shared();
    let mut tree = WidgetTree::new();
    tree.mount(build()).unwrap();
    let constraints = Constraints::loose(Size::new(200., 200.));
    tree.layout(constraints).unwrap();
    let loading = tree.root_layout_size();
    let job = jobs.borrow_mut().pop().expect("one download");
    std::thread::spawn(job).join().unwrap();
    while has_ready_scheduled_task() {
        let _ = run_one_scheduled_task();
    }
    tree.layout(constraints).unwrap();
    [loading, tree.root_layout_size()]
}

fn square(side: f32) -> SizedBox {
    SizedBox::square(side)
}

#[test]
fn a_placeholder_gives_way_to_the_picture() {
    assert_eq!(
        sizes(|| Image::network(GOOD).placeholder(square(10.)).into()),
        [Some(Size::new(10., 10.)), Some(Size::new(50., 50.))]
    );
}

#[test]
fn a_placeholder_fills_the_images_own_box() {
    let sized = Size::new(30., 20.);
    assert_eq!(
        sizes(|| {
            Image::network(GOOD)
                .width(sized.width)
                .height(sized.height)
                .placeholder(square(10.))
                .into()
        }),
        [Some(sized), Some(sized)]
    );
}

#[test]
fn a_failure_shows_the_error_state_instead_of_the_placeholder() {
    let shown = Rc::new(RefCell::new(None));
    let error = shown.clone();
    assert_eq!(
        sizes(move || {
            Image::network(GONE)
                .placeholder(square(10.))
                .error_builder(move |_, failure| {
                    error.replace(Some(failure.clone()));
                    square(12.)
                })
                .into()
        }),
        [Some(Size::new(10., 10.)), Some(Size::new(12., 12.))]
    );
    assert_eq!(
        shown.take(),
        Some(ImageError::NetworkStatus {
            status: 404,
            uri: GONE.into()
        })
    );
}
