//! Original :291 custom provider failure, plus stale-job and key controls.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fmt,
    hash::{Hash, Hasher},
    rc::Rc,
};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_image::{
    BundleImageCacheStatus, ImageCacheLimits, ImageConfiguration, ImageError, ImageHandle,
    ImageLoadCallback, ImageLoadState, ImageProvider, ImageStream, ImageStreamListener,
    ProviderImageCache,
};

fn image(red: u8) -> ImageHandle {
    ImageHandle::from_rgba8(8, 8, [red, 0, 0, 255].repeat(64)).unwrap()
}

fn flush_image_tasks() {
    for _ in 0..12 {
        if !has_ready_scheduled_task() {
            return;
        }
        let _ = run_one_scheduled_task();
    }
    panic!("image tasks did not settle");
}

type Queue = Rc<RefCell<VecDeque<ImageLoadCallback>>>;

#[derive(Clone)]
struct DeferredProvider {
    key: u64,
    cache: ProviderImageCache<u64>,
    replies: Queue,
}

impl fmt::Debug for DeferredProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeferredProvider")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl PartialEq for DeferredProvider {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && Rc::ptr_eq(&self.replies, &other.replies)
    }
}

impl Eq for DeferredProvider {}

impl ImageProvider for DeferredProvider {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        panic!("an async provider does not block")
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        self.cache
            .resolve(self.key, |done| self.replies.borrow_mut().push_back(done))
    }
}

#[test]
fn a_custom_provider_listener_evicts_its_failed_pending_key_and_can_retry() {
    let cache = ProviderImageCache::default();
    let replies = Queue::default();
    let provider = DeferredProvider {
        key: 1,
        cache: cache.clone(),
        replies: replies.clone(),
    };
    let config = ImageConfiguration::empty();
    let stream = provider.resolve(&config);
    assert_eq!(provider.resolve(&config), stream);
    assert_eq!(replies.borrow().len(), 1);
    assert!(cache.status(&1).pending);

    let failure = ImageError::Provider("custom decoder failed".to_owned());
    let calls = Rc::new(Cell::new(0));
    let subscription = stream.listen(
        ImageStreamListener::new(Rc::new(|_, _| {
            panic!("the failed provider produced an image")
        }))
        .on_error({
            let cache = cache.clone();
            let failure = failure.clone();
            let calls = calls.clone();
            Rc::new(move |error, _| {
                assert_eq!(error, failure);
                assert!(cache.status(&1).pending);
                assert!(!cache.status(&1).keep_alive);
                assert!(cache.evict(&1));
                assert!(!cache.evict(&1));
                assert_eq!(cache.status(&1), BundleImageCacheStatus::default());
                calls.set(calls.get() + 1);
            })
        }),
    );
    flush_image_tasks();
    let reject = replies.borrow_mut().pop_front().unwrap();
    let reported = failure.clone();
    std::thread::spawn(move || reject(Err(reported)))
        .join()
        .unwrap();
    flush_image_tasks();
    assert_eq!(calls.get(), 1);
    assert_eq!(stream.state(), ImageLoadState::Failed(failure));
    assert_eq!(cache.retained(), (0, 0));

    let retry = provider.resolve(&config);
    assert_ne!(retry, stream);
    assert_eq!(provider.resolve(&config), retry);
    let complete = replies.borrow_mut().pop_front().unwrap();
    let recovered = image(23);
    complete(Ok(recovered.clone()));
    flush_image_tasks();
    assert_eq!(retry.state(), ImageLoadState::Ready(recovered));
    assert_eq!(cache.retained(), (1, 256));
    assert!(!cache.status(&1).pending);
    assert!(cache.status(&1).keep_alive);
    drop(subscription);
}

#[test]
fn reentrant_eviction_keeps_the_new_job_even_if_the_old_loader_completes_inline() {
    let cache = ProviderImageCache::default();
    let old_image = image(7);
    let new_image = image(11);
    let next_job = RefCell::new(None);
    let next_stream = RefCell::new(None);
    let initial = cache.resolve(1, |old| {
        assert!(cache.evict(&1));
        let current = cache.resolve(1, |done| {
            next_job.borrow_mut().replace(done);
        });
        next_stream.borrow_mut().replace(current);
        old(Ok(old_image.clone()));
    });
    let current = next_stream.into_inner().unwrap();
    assert_ne!(initial, current);
    assert_eq!(initial.state(), ImageLoadState::Ready(old_image));
    assert_eq!(
        cache.resolve(1, |_| panic!("the replacement is already pending")),
        current
    );
    assert!(cache.status(&1).pending);
    next_job.into_inner().unwrap()(Ok(new_image.clone()));
    flush_image_tasks();
    assert_eq!(current.state(), ImageLoadState::Ready(new_image.clone()));
    assert_eq!(
        cache
            .resolve(1, |_| panic!("the replacement is retained"))
            .state(),
        ImageLoadState::Ready(new_image)
    );
    assert_eq!(cache.retained(), (1, 256));
}

#[test]
fn colliding_provider_keys_remain_independent_and_inline_errors_do_not_admit_pixels() {
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Key(u8);
    impl Hash for Key {
        fn hash<H: Hasher>(&self, state: &mut H) {
            7.hash(state);
        }
    }
    let cache = ProviderImageCache::with_limits(ImageCacheLimits::new(1, 256));
    let failure = ImageError::Provider("sync failure".into());
    assert_eq!(
        cache
            .resolve(Key(1), |done| done(Err(failure.clone())))
            .state(),
        ImageLoadState::Failed(failure)
    );
    assert!(!cache.status(&Key(1)).pending);
    let a = cache.resolve(Key(1), |done| done(Ok(image(5))));
    let b = cache.resolve(Key(2), |done| done(Ok(image(9))));
    assert_ne!(a.state(), b.state());
    assert!(!cache.status(&Key(1)).keep_alive);
    assert!(cache.status(&Key(2)).keep_alive);
    assert_eq!(cache.retained(), (1, 256));
    cache.set_limits(ImageCacheLimits::new(0, 0));
    assert_eq!(cache.retained(), (0, 0));
}

#[test]
fn a_live_oversized_custom_image_can_be_reused_without_consuming_the_byte_budget() {
    let cache = ProviderImageCache::with_limits(ImageCacheLimits::new(1, 4));
    let oversized = image(23);
    let stream = cache.resolve(1, |done| done(Ok(oversized.clone())));
    assert_eq!(cache.retained(), (0, 0));
    let listener = stream.listen(ImageStreamListener::new(Rc::new(|_, _| {})));
    assert!(cache.status(&1).live);
    assert_eq!(
        cache.resolve(1, |_| panic!("an active observer can share the image")),
        stream
    );
    assert_eq!(cache.retained(), (0, 0));
    drop(listener);
    let replacement = cache.resolve(1, |done| done(Ok(image(24))));
    assert_ne!(replacement, stream);
    assert_eq!(stream.state(), ImageLoadState::Ready(oversized));
}

#[test]
fn dropping_a_loader_completion_reports_failure_instead_of_stranding_waiters() {
    let cache = ProviderImageCache::default();
    let error = ImageError::Provider("custom image loader abandoned its completion".into());
    assert_eq!(
        cache.resolve(1, drop).state(),
        ImageLoadState::Failed(error.clone())
    );
    assert!(!cache.status(&1).pending);
    let held = RefCell::new(None);
    let stream = cache.resolve(1, |done| {
        held.borrow_mut().replace(done);
    });
    assert!(cache.status(&1).pending);
    flush_image_tasks();
    drop(held.into_inner().unwrap());
    flush_image_tasks();
    assert_eq!(stream.state(), ImageLoadState::Failed(error));
    assert!(cache.status(&1).pending);
    assert!(cache.evict(&1));
    assert_eq!(cache.status(&1), BundleImageCacheStatus::default());
}

#[test]
fn a_cache_only_query_reports_a_key_failure_and_does_not_touch_eviction_order() {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    let cache = ProviderImageCache::<u64>::with_limits(ImageCacheLimits::new(2, 512));
    let errors = RefCell::new(Vec::new());
    let (key, ready) = futures_channel::oneshot::channel();
    let mut status = pin!(cache.obtain_status_on_error(
        async { ready.await.expect("the key lookup completes") },
        |error| errors.borrow_mut().push(error),
    ));
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(status.as_mut().poll(&mut cx), Poll::Pending);
    assert!(errors.borrow().is_empty());
    let failure = ImageError::Provider("failed to obtain application image key".into());
    key.send(Err(failure.clone())).unwrap();
    assert_eq!(status.as_mut().poll(&mut cx), Poll::Ready(None));
    assert_eq!(errors.borrow().as_slice(), &[failure]);
    assert_eq!(cache.retained(), (0, 0));

    let _first = cache.resolve(1, |done| done(Ok(image(1))));
    let _second = cache.resolve(2, |done| done(Ok(image(2))));
    let mut warm = pin!(
        cache.obtain_status_on_error(std::future::ready(Ok(1)), |_| {
            panic!("a valid provider key cannot report a key error");
        })
    );
    assert_eq!(
        warm.as_mut().poll(&mut cx),
        Poll::Ready(Some(BundleImageCacheStatus {
            keep_alive: true,
            ..BundleImageCacheStatus::default()
        }))
    );
    let _third = cache.resolve(3, |done| done(Ok(image(3))));
    assert!(!cache.status(&1).keep_alive);
    assert!(cache.status(&2).keep_alive);
    assert!(cache.status(&3).keep_alive);
}
