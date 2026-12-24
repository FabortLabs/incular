use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    convert::Infallible,
    rc::Rc,
    sync::{Arc, Mutex},
};

use incular_animation::scheduler::{
    begin_frame, end_frame, has_ready_scheduled_task, run_one_scheduled_task,
};
use incular_assets::{AssetBundle, AssetError, AssetLoadCallback};
use incular_config::Constraints;
use incular_core::{FlutterError, Size, time::Instant};
use incular_image::{
    ImageCacheLimits, ImageError, ImageErrorListener, ImageHandle, ImageStreamListener,
    shared_bundle_image_cache,
};
use incular_widgets::{
    Builder, ExactAssetImage, ImageConfiguration, ImageProvider, ImageStream, SizedBox, UiFuture,
    internal::WidgetTree, precache_image,
};

type Precache = UiFuture<(), Infallible>;

fn build_precache(
    provider: impl ImageProvider + 'static,
    on_error: Option<ImageErrorListener>,
) -> (WidgetTree, Precache) {
    let slot = Rc::new(RefCell::new(None));
    let capture = slot.clone();
    let mut tree = WidgetTree::new();
    tree.mount(
        Builder::new(move |context| {
            let future = precache_image(
                provider.clone(),
                context,
                Some(Size::new(36., 24.)),
                on_error.clone(),
            );
            capture.replace(Some(future));
            SizedBox::new().into()
        })
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .unwrap();
    let future = slot.take().unwrap();
    (tree, future)
}

fn run_tasks() {
    for _ in 0..32 {
        if !has_ready_scheduled_task() {
            return;
        }
        let _ = run_one_scheduled_task();
    }
    panic!("image work should have let the scheduler idle");
}

fn finish_frame() {
    let now = Instant::now();
    begin_frame(now);
    end_frame(now);
    run_tasks();
}

#[derive(Clone, Default)]
struct Bundle(Arc<BundleState>);

#[derive(Default)]
struct BundleState {
    pending: Mutex<VecDeque<AssetLoadCallback>>,
    requests: std::sync::atomic::AtomicUsize,
}

impl AssetBundle for Bundle {
    fn load(&self, _: &str) -> Result<Arc<[u8]>, AssetError> {
        panic!("use the controlled async asset source")
    }

    fn load_async(&self, path: &str, done: AssetLoadCallback) {
        assert_eq!(path, "asset.png");
        self.0
            .requests
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.0.pending.lock().unwrap().push_back(done);
    }
}

impl Bundle {
    fn finish(&self) {
        const PNG: &[u8] = include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_image_transparent.png"
        );
        let next = self.0.pending.lock().unwrap().pop_front().unwrap();
        next(Ok(Arc::from(PNG)));
        run_tasks();
    }

    fn requests(&self) -> usize {
        self.0.requests.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn provider(&self) -> ExactAssetImage {
        ExactAssetImage::new("asset.png").bundle(Arc::new(self.clone()))
    }
}

fn synchronous_resource(stream: &ImageStream) -> incular_image::ImageStreamSubscription {
    let seen = Rc::new(Cell::new(false));
    let delivered = seen.clone();
    let subscription = stream.listen(ImageStreamListener::new(Rc::new(
        move |info, synchronous| {
            assert_eq!(info.logical_size(), (1., 1.));
            assert!(synchronous);
            delivered.set(true);
        },
    )));
    assert!(seen.get(), "a warm decode is delivered in the same call");
    subscription
}

#[test]
fn a_precached_asset_can_be_resolved_synchronously_without_new_work() {
    let bundle = Bundle::default();
    let provider = bundle.provider();
    let (_tree, future) = build_precache(provider.clone(), None);
    assert_eq!(future.outcome(), None);
    assert_eq!(bundle.requests(), 1);
    bundle.finish();
    assert_eq!(future.outcome(), Some(Ok(())));
    let stream = provider.resolve(&ImageConfiguration::empty());
    let listener = synchronous_resource(&stream);
    assert_eq!(stream.live_listener_count(), 2);
    assert_eq!(bundle.requests(), 1);
    finish_frame();
    assert_eq!(stream.live_listener_count(), 1);
    drop(listener);
}

#[test]
fn zero_cache_retention_keeps_the_stream_live_for_only_one_completed_frame() {
    let cache = shared_bundle_image_cache();
    let before = cache.limits();
    cache.set_limits(ImageCacheLimits::new(0, usize::MAX));
    let bundle = Bundle::default();
    let provider = bundle.provider();
    let (_tree, future) = build_precache(provider.clone(), None);
    bundle.finish();
    assert_eq!(future.outcome(), Some(Ok(())));
    let key = provider.obtain_key(&ImageConfiguration::empty());
    let warm = cache.status_for_key(&key);
    assert!(warm.live && !warm.keep_alive && !warm.pending);
    assert!(!cache.contains_key(&key));
    let stream = provider.resolve(&ImageConfiguration::empty());
    assert_eq!(stream.live_listener_count(), 1);
    run_tasks();
    assert!(cache.status_for_key(&key).live);
    finish_frame();
    assert_eq!(stream.live_listener_count(), 0);
    assert_eq!(cache.status_for_key(&key), Default::default());
    let listener = synchronous_resource(&stream);
    assert_eq!(bundle.requests(), 1);
    drop(listener);
    cache.set_limits(before);
}

#[test]
fn an_external_observer_can_take_over_the_precache_live_interest() {
    let cache = shared_bundle_image_cache();
    let bundle = Bundle::default();
    let provider = bundle.provider();
    let (_tree, future) = build_precache(provider.clone(), None);
    bundle.finish();
    assert_eq!(future.outcome(), Some(Ok(())));
    let configuration = ImageConfiguration::empty();
    let key = provider.obtain_key(&configuration);
    let stream = provider.resolve(&configuration);
    let observer = synchronous_resource(&stream);
    assert_eq!(stream.live_listener_count(), 2);
    finish_frame();
    assert_eq!(stream.live_listener_count(), 1);
    assert!(cache.status_for_key(&key).live);
    drop(observer);
    let after = cache.status_for_key(&key);
    assert!(!after.live && after.keep_alive && !after.pending);
    assert_eq!(bundle.requests(), 1);
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Provided(ImageStream);

impl ImageProvider for Provided {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        panic!("resolve the controlled image stream")
    }

    fn resolve(&self, configuration: &ImageConfiguration) -> ImageStream {
        assert_eq!(configuration.size, Some(Size::new(36., 24.)));
        self.0.clone()
    }
}

#[test]
fn repeat_frames_do_not_complete_or_release_the_precache_more_than_once() {
    let (stream, publish) = ImageStream::frame_sequence();
    let (_tree, future) = build_precache(Provided(stream.clone()), None);
    assert_eq!(stream.live_listener_count(), 1);
    for byte in [4, 90, 128] {
        assert!(publish.publish_frame(ImageHandle::from_rgba8(1, 1, vec![byte; 4]).unwrap()));
    }
    assert_eq!(future.outcome(), Some(Ok(())));
    assert_eq!(stream.live_listener_count(), 1);
    finish_frame();
    assert_eq!(stream.live_listener_count(), 0);
    finish_frame();
    assert_eq!(stream.live_listener_count(), 0);
}

#[test]
fn precache_resolves_even_on_error_and_calls_the_handler_after_detaching() {
    FlutterError::with_error_handler(
        |error| panic!("unexpected framework error: {error}"),
        || {
            let (stream, completer) = ImageStream::loading();
            let seen = Rc::new(RefCell::new(Vec::new()));
            let listener = Rc::new({
                let seen = seen.clone();
                let stream = stream.clone();
                move |error, stack| {
                    assert_eq!(stream.live_listener_count(), 0);
                    seen.borrow_mut().push((error, stack));
                }
            });
            let (_tree, future) = build_precache(Provided(stream.clone()), Some(listener));
            let error = ImageError::Io("cannot resolve host".into());
            assert_eq!(stream.live_listener_count(), 1);
            let stack: Rc<str> = std::backtrace::Backtrace::force_capture()
                .to_string()
                .into();
            assert!(completer.fail_with_stack(error.clone(), stack.clone()));
            assert_eq!(future.outcome(), Some(Ok(())));
            assert_eq!(*seen.borrow(), [(error, Some(stack))]);
            assert_eq!(stream.live_listener_count(), 0);
            run_tasks();
        },
    );
}

#[test]
fn evicting_a_pending_precache_can_start_a_fresh_resolution_and_both_settle() {
    let cache = shared_bundle_image_cache();
    let bundle = Bundle::default();
    let provider = bundle.provider();
    let key = provider.obtain_key(&ImageConfiguration::empty());
    let (_first_tree, first) = build_precache(provider.clone(), None);
    assert!(cache.status_for_key(&key).pending);
    assert!(cache.evict(&key));
    assert_eq!(cache.status_for_key(&key), Default::default());
    let (_second_tree, second) = build_precache(provider.clone(), None);
    assert_eq!(bundle.requests(), 2);
    bundle.finish();
    assert_eq!(first.outcome(), Some(Ok(())));
    assert!(!second.is_completed());
    bundle.finish();
    assert_eq!(second.outcome(), Some(Ok(())));
    let completed = cache.status_for_key(&key);
    assert!(completed.live && completed.keep_alive && !completed.pending);
    finish_frame();
    let after = cache.status_for_key(&key);
    assert!(!after.live && after.keep_alive && !after.pending);
}

#[test]
fn an_already_failed_precache_reports_once_without_installing_a_listener() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let capture = seen.clone();
    FlutterError::with_error_handler(
        move |details| capture.borrow_mut().push(details.to_string()),
        || {
            let stream = ImageStream::failed(ImageError::Io("missing image".into()));
            let (_tree, future) = build_precache(Provided(stream.clone()), None);
            assert_eq!(future.outcome(), Some(Ok(())));
            assert_eq!(stream.live_listener_count(), 0);
            run_tasks();
            finish_frame();
        },
    );
    let reports = seen.borrow();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].contains("missing image"));
}
