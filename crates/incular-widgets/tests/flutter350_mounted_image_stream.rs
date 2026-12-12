use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::{Arc, Mutex},
};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_assets::{AssetBundle, AssetError, AssetLoadCallback};
use incular_config::Constraints;
use incular_core::Size;
use incular_image::{ImageCacheLimits, ImageError, ImageHandle, shared_bundle_image_cache};
use incular_rendering::PaintCommand;
use incular_widgets::{
    ExactAssetImage, Image, ImageConfiguration, ImageProvider, ImageStream, MediaQuery,
    MediaQueryData, SizedBox, Stack, TickerMode, Widget, internal::WidgetTree,
};

type Frames = Rc<RefCell<Vec<(Option<u32>, bool)>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Provided(ImageStream, Rc<Cell<usize>>);

impl ImageProvider for Provided {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        panic!("the stream is the image source")
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        self.1.set(self.1.get() + 1);
        self.0.clone()
    }
}

fn paint(tree: &mut WidgetTree) -> Vec<(u64, u8)> {
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .unwrap();
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Image { image, .. } => Some((image.id().0, image.decoded().pixels()[0])),
            _ => None,
        })
        .collect()
}

fn frame(value: u8) -> ImageHandle {
    ImageHandle::from_rgba8(1, 1, vec![value, 0, 0, 255]).unwrap()
}

#[derive(Clone, Copy)]
enum AnimationScope {
    TickerMode,
    ReducedMotion,
}

fn mounted_view(source: Provided, paused: bool, scope: AnimationScope, frames: &Frames) -> Widget {
    let recording = frames.clone();
    let image = Image::provider(source).frame_builder(move |_, child, frame, synchronous| {
        recording.borrow_mut().push((frame, synchronous));
        child
    });
    match scope {
        AnimationScope::TickerMode => TickerMode::new(!paused, image).into(),
        AnimationScope::ReducedMotion => MediaQuery::new(
            MediaQueryData {
                reduced_motion: paused,
                ..Default::default()
            },
            image,
        )
        .into(),
    }
}

fn check_pause(scope: AnimationScope) {
    let (stream, publisher) = ImageStream::frame_sequence();
    let resolutions = Rc::new(Cell::new(0));
    let source = Provided(stream.clone(), resolutions.clone());
    let frames = Frames::default();
    let build = |paused| mounted_view(source.clone(), paused, scope, &frames);
    let mut tree = WidgetTree::new();
    assert_eq!(stream.live_listener_count(), 0);
    let root = tree.mount(build(false)).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(stream.live_listener_count(), 1);
    tree.update(root, build(true)).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(stream.live_listener_count(), 1);
    let first = frame(20);
    assert!(publisher.publish_frame(first.clone()));
    assert_eq!(paint(&mut tree), [(first.id().0, 20)]);
    assert_eq!(stream.live_listener_count(), 0);
    assert_eq!(frames.borrow().last(), Some(&(Some(0), false)));

    assert!(publisher.publish_frame(frame(40)));
    let latest = frame(60);
    assert!(publisher.publish_frame(latest.clone()));
    assert!(
        !tree.has_dirty_dependencies(),
        "a paused widget is no longer a subscriber"
    );
    assert_eq!(paint(&mut tree), [(first.id().0, 20)]);

    tree.update(root, build(false)).unwrap();
    assert_eq!(paint(&mut tree), [(latest.id().0, 60)]);
    assert_eq!(frames.borrow().last(), Some(&(Some(1), true)));
    assert_eq!(stream.live_listener_count(), 1);
    assert_eq!(
        resolutions.get(),
        1,
        "resume must not resolve a different stream"
    );
    tree.mount(SizedBox::new().into()).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(stream.live_listener_count(), 0);
}

#[test]
fn ticker_mode_listens_until_first_frame_then_pauses_without_restarting() {
    check_pause(AnimationScope::TickerMode);
}

#[test]
fn media_query_reduced_motion_listens_until_first_frame_then_pauses_without_restarting() {
    check_pause(AnimationScope::ReducedMotion);
}

#[test]
fn mounted_widget_releases_its_live_source_when_removed_even_if_descriptor_survives() {
    let (stream, publisher) = ImageStream::frame_sequence();
    let descriptor: Widget = Image::provider(Provided(stream.clone(), Rc::default())).into();
    let mut tree = WidgetTree::new();
    tree.mount(descriptor.clone()).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(stream.live_listener_count(), 1);
    let image = frame(10);
    assert!(publisher.publish_frame(image.clone()));
    assert_eq!(paint(&mut tree), [(image.id().0, 10)]);
    assert_eq!(stream.live_listener_count(), 1);
    tree.mount(SizedBox::new().into()).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(stream.live_listener_count(), 0);
    assert!(publisher.publish_frame(frame(30)));
    assert!(!tree.has_dirty_dependencies());
    assert!(paint(&mut tree).is_empty());
    drop(descriptor);
}

const PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decode_cache_8x8.png"
);
#[derive(Default)]
struct Bundle {
    requests: Mutex<Vec<String>>,
    completions: Mutex<BTreeMap<String, AssetLoadCallback>>,
}

impl AssetBundle for Bundle {
    fn load(&self, _: &str) -> Result<Arc<[u8]>, AssetError> {
        panic!("the widget must use the async bundle")
    }

    fn load_async(&self, path: &str, done: AssetLoadCallback) {
        self.requests.lock().unwrap().push(path.to_owned());
        assert!(
            self.completions
                .lock()
                .unwrap()
                .insert(path.to_owned(), done)
                .is_none()
        );
    }
}

fn check_shared_sources_without_retention(keyed: bool) {
    let cache = shared_bundle_image_cache();
    let limits_before = cache.limits();
    cache.set_limits(ImageCacheLimits::new(0, usize::MAX));
    struct Restore(incular_image::BundleImageCache, ImageCacheLimits);
    impl Drop for Restore {
        fn drop(&mut self) {
            self.0.set_limits(self.1);
        }
    }
    let _restore = Restore(cache.clone(), limits_before);
    let bundle = Arc::new(Bundle::default());
    let a = ExactAssetImage::new("a.png").bundle(bundle.clone());
    let b = ExactAssetImage::new("b.png").bundle(bundle.clone());
    let a_widget: Widget = Image::provider(a.clone()).into();
    let b_widget: Widget = Image::provider(b.clone()).into();
    let survivor = if keyed {
        b_widget.clone().with_key("survivor")
    } else {
        b_widget.clone()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Stack::new([
                a_widget.clone(),
                survivor.clone(),
                a_widget.clone(),
                a_widget.clone(),
                b_widget.clone(),
            ])
            .into(),
        )
        .unwrap();
    assert!(paint(&mut tree).is_empty());
    let config = ImageConfiguration::empty();
    assert_eq!(cache.live_image_count(), 2);
    for provider in [&a, &b] {
        let state = provider.obtain_cache_status(&config);
        assert!(state.live);
        assert!(!state.pending);
        assert!(!state.keep_alive);
    }
    assert_eq!(
        bundle.requests.lock().unwrap().as_slice(),
        ["a.png", "b.png"]
    );

    for (_, complete) in std::mem::take(&mut *bundle.completions.lock().unwrap()) {
        complete(Ok(Arc::from(PNG)));
    }
    while has_ready_scheduled_task() {
        let _ = run_one_scheduled_task();
    }
    let decoded = paint(&mut tree);
    assert_eq!(decoded.len(), 5);
    assert_eq!(decoded[0], decoded[2]);
    assert_eq!(decoded[0], decoded[3]);
    assert_eq!(decoded[1], decoded[4]);
    assert_ne!(decoded[0].0, decoded[1].0);
    assert_eq!(cache.retained(), (0, 0));
    assert_eq!(cache.live_image_count(), 2);

    tree.update(root, Stack::new([survivor]).into()).unwrap();
    assert_eq!(paint(&mut tree), [decoded[1]]);
    assert_eq!(a.obtain_cache_status(&config), Default::default());
    let kept = b.obtain_cache_status(&config);
    assert!(kept.live && !kept.pending && !kept.keep_alive);
    assert_eq!(cache.live_image_count(), 1);
    tree.mount(SizedBox::new().into()).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(cache.live_image_count(), 0);
    assert_eq!(b.obtain_cache_status(&config), Default::default());
    assert_eq!(
        bundle.requests.lock().unwrap().as_slice(),
        ["a.png", "b.png"]
    );
}

#[test]
fn two_sources_share_five_widgets_and_a_keyed_survivor_without_cache_retention() {
    check_shared_sources_without_retention(true);
}

#[test]
fn unkeyed_replacement_reuses_the_outgoing_live_stream_in_the_same_frame() {
    check_shared_sources_without_retention(false);
}

#[test]
fn ticker_mode_and_reduced_motion_keep_an_uncached_completed_stream_on_resume() {
    for scope in [AnimationScope::TickerMode, AnimationScope::ReducedMotion] {
        let image = frame(33);
        let stream = ImageStream::ready(image.clone());
        let resolutions = Rc::new(Cell::new(0));
        let source = Provided(stream.clone(), resolutions.clone());
        let frames = Frames::default();
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(mounted_view(source.clone(), false, scope, &frames))
            .unwrap();
        for (paused, active) in [(false, 1), (true, 0), (false, 1)] {
            tree.update(root, mounted_view(source.clone(), paused, scope, &frames))
                .unwrap();
            assert_eq!(paint(&mut tree), [(image.id().0, 33)]);
            assert_eq!(stream.live_listener_count(), active);
        }
        assert_eq!(resolutions.get(), 1);
        tree.mount(SizedBox::new().into()).unwrap();
        assert!(paint(&mut tree).is_empty());
        assert_eq!(stream.live_listener_count(), 0);
    }
}

#[test]
fn a_remount_after_an_empty_frame_does_not_reuse_a_retired_live_only_stream() {
    let cache = shared_bundle_image_cache();
    let limits_before = cache.limits();
    cache.set_limits(ImageCacheLimits::new(0, usize::MAX));
    let source = Arc::new(Bundle::default());
    let provider = ExactAssetImage::new("a.png").bundle(source.clone());
    let image = || Image::provider(provider.clone()).into();
    let key = provider.obtain_key(&ImageConfiguration::empty());
    let mut tree = WidgetTree::new();
    tree.mount(Stack::new([image(), image()]).into()).unwrap();
    assert!(paint(&mut tree).is_empty());
    let complete = || {
        let done = source.completions.lock().unwrap().remove("a.png").unwrap();
        done(Ok(Arc::from(PNG)));
        while has_ready_scheduled_task() {
            let _ = run_one_scheduled_task();
        }
    };
    complete();
    let first_frame = paint(&mut tree);
    assert_eq!(first_frame.len(), 2);
    assert_eq!(first_frame[0], first_frame[1]);

    // Replace the whole root, not just a keyed child of an existing parent.
    tree.mount(image()).unwrap();
    assert_eq!(paint(&mut tree), [first_frame[0]]);
    assert_eq!(source.requests.lock().unwrap().len(), 1);
    assert!(cache.status_for_key(&key).live);

    tree.mount(SizedBox::new().into()).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(cache.status_for_key(&key), Default::default());

    tree.mount(image()).unwrap();
    assert!(paint(&mut tree).is_empty());
    assert_eq!(source.requests.lock().unwrap().len(), 2);
    complete();
    let later_frame = paint(&mut tree);
    assert_eq!(later_frame.len(), 1);
    assert_ne!(later_frame[0].0, first_frame[0].0);
    assert_eq!(later_frame[0].1, first_frame[0].1);
    cache.set_limits(limits_before);
}
