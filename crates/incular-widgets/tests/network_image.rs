//! `Image::network` with a placeholder and an error state.
#![cfg(not(target_arch = "wasm32"))]

use std::{cell::RefCell, rc::Rc, sync::Arc};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_config::Constraints;
use incular_core::Size;
use incular_image::{ImageError, ImagePlayback};
use incular_semantics::SemanticRole;
use incular_widgets::{
    Column, FadeInImage, Image, NetworkImageHttpClient, NetworkImageJob, NetworkImageLoader,
    NetworkImageRequest, NetworkImageResponse, ProviderImage, Semantics, SizedBox, Widget,
    internal::WidgetTree,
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

fn room() -> Constraints {
    Constraints::loose(Size::new(200., 200.))
}

/// Lets this thread's `Image::network` use a client without a network.
/// Returns its loader and the downloads that wait to run.
fn offline() -> (NetworkImageLoader, Rc<RefCell<Vec<NetworkImageJob>>>) {
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let queue = jobs.clone();
    let loader = NetworkImageLoader::new(Arc::new(Client), move |job| {
        queue.borrow_mut().push(job);
        Ok(())
    });
    loader.clone().make_shared();
    (loader, jobs)
}

fn pump() {
    while has_ready_scheduled_task() {
        let _ = run_one_scheduled_task();
    }
}

/// Mounts the image `build` makes, and returns its size while the picture
/// loads and the tree once it has or has not.
fn loaded(build: impl FnOnce() -> Widget) -> (Option<Size>, WidgetTree) {
    let (_, jobs) = offline();
    let mut tree = WidgetTree::new();
    tree.mount(build()).unwrap();
    tree.layout(room()).unwrap();
    let loading = tree.root_layout_size();
    let job = jobs.borrow_mut().pop().expect("one download");
    std::thread::spawn(job).join().unwrap();
    pump();
    tree.layout(room()).unwrap();
    (loading, tree)
}

fn sizes(build: impl FnOnce() -> Widget) -> [Option<Size>; 2] {
    let (loading, tree) = loaded(build);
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

#[test]
fn a_failed_picture_keeps_its_description() {
    let (_, mut tree) = loaded(|| {
        Image::network(GONE)
            .semantic_label("Ann, smiling")
            .error_builder(|_, _| square(12.))
            .into()
    });
    assert!(reads(&mut tree, SemanticRole::Image, "Ann, smiling"));
}

#[test]
fn a_failed_animation_keeps_its_description() {
    let playback = ImagePlayback::new(|| {});
    playback.attach_error(ImageError::InvalidDimensions);
    let mut tree = WidgetTree::new();
    tree.mount(
        ProviderImage::from_playback(playback)
            .semantic_label("Ann, waving")
            .error_builder(|_, _| square(12.))
            .into(),
    )
    .unwrap();
    tree.layout(room()).unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::new(12., 12.)));
    assert!(reads(&mut tree, SemanticRole::Image, "Ann, waving"));
}

#[test]
fn a_screen_reader_reaches_a_button_that_tries_again() {
    let retry = || {
        Semantics::new(square(12.))
            .label("Try again")
            .button(true)
            .on_tap(|| {})
    };
    let views: [fn(Semantics) -> Widget; 4] = [
        |retry| {
            FadeInImage::memory_network(PNG, GONE)
                .image_error_builder(move |_, _| retry.clone())
                .image_semantic_label("Ann, smiling")
                .into()
        },
        |retry| {
            FadeInImage::memory_network(PNG, GONE)
                .image_error_builder(move |_, _| retry.clone())
                .exclude_from_semantics(true)
                .into()
        },
        |retry| {
            Image::network(GONE)
                .error_builder(move |_, _| retry.clone())
                .semantic_label("Ann, smiling")
                .into()
        },
        |retry| {
            Image::network(GONE)
                .error_builder(move |_, _| retry.clone())
                .exclude_from_semantics(true)
                .into()
        },
    ];
    for (index, view) in views.into_iter().enumerate() {
        let (_, mut tree) = loaded(|| view(retry()));
        assert!(
            reads(&mut tree, SemanticRole::Button, "Try again"),
            "view {index}"
        );
    }
}

fn reads(tree: &mut WidgetTree, role: SemanticRole, label: &str) -> bool {
    tree.update_semantics();
    tree.semantics()
        .iter()
        .any(|(_, node)| node.role == role && node.label.as_deref() == Some(label))
}

#[test]
fn a_download_ends_when_its_last_widget_goes() {
    let (loader, _jobs) = offline();
    let pair = |second: bool| -> Widget {
        let image = || Widget::from(Image::network(GOOD));
        let other = if second { image() } else { square(1.).into() };
        Column::new([image(), other]).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(pair(true)).unwrap();
    tree.layout(room()).unwrap();
    assert_eq!(loader.pending_image_count(), 1);
    tree.update(root, pair(false)).unwrap();
    tree.layout(room()).unwrap();
    pump();
    assert_eq!(loader.pending_image_count(), 1);
    tree.mount(square(1.).into()).unwrap();
    tree.layout(room()).unwrap();
    pump();
    assert_eq!(loader.pending_image_count(), 0);
}
