#![cfg(not(target_arch = "wasm32"))]

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_image::{
    ImageCacheLimits, ImageConfiguration, ImageError, ImageLoadState, ImageProvider, ImageStream,
    ImageStreamListener, NetworkImageHttpClient, NetworkImageJob, NetworkImageLoader,
    NetworkImageRequest, NetworkImageResponse, ResizeImage,
};

const URL: &str = "https://images.example.invalid/rgba.png";
const PNG: &[u8] = include_bytes!("fixtures/network_progress_transparent.png");

fn success() -> NetworkImageResponse {
    NetworkImageResponse::new(
        200,
        Some(PNG.len() as u64),
        PNG.chunks(8).map(|part| Ok(part.to_vec())),
    )
}

struct Client {
    responses: Mutex<VecDeque<Result<NetworkImageResponse, ImageError>>>,
    calls: AtomicUsize,
}

impl Client {
    fn new(
        responses: impl IntoIterator<Item = Result<NetworkImageResponse, ImageError>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into_iter().collect()),
            calls: AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
}

impl NetworkImageHttpClient for Client {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        assert!(request.uri().starts_with("https://images.example.invalid/"));
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("an unexpected HTTP request")
    }
}

#[derive(Clone, Default)]
struct Executor(Rc<RefCell<Vec<JoinHandle<()>>>>);

impl Executor {
    fn loader(&self, client: Arc<Client>) -> NetworkImageLoader {
        let queue = self.0.clone();
        NetworkImageLoader::new(client, move |job| {
            queue.borrow_mut().push(thread::spawn(job));
            Ok(())
        })
    }

    fn join(&self) {
        for worker in self.0.take() {
            worker.join().unwrap();
        }
    }
}

fn finish(stream: &ImageStream) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !stream.is_completed() {
        assert!(Instant::now() < deadline);
        if has_ready_scheduled_task() {
            let _ = run_one_scheduled_task();
        } else {
            thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn non_200_drains_and_evicts_raw_and_resized_pending_requests_before_delivery() {
    for resized in [false, true] {
        let drained = Arc::new(AtomicUsize::new(0));
        let body = (0..3).map({
            let drained = drained.clone();
            move |i| {
                drained.fetch_add(1, Ordering::Relaxed);
                Ok(vec![i; 8])
            }
        });
        let client = Client::new([
            Ok(NetworkImageResponse::new(404, Some(24), body)),
            Ok(success()),
        ]);
        let owner = Executor::default();
        let loader = owner.loader(client.clone());
        let request = NetworkImageRequest::new(URL);
        let provider = loader.image(request.clone());
        let config = ImageConfiguration::empty();
        let resized_provider = ResizeImage::new(provider.clone(), Some(5), Some(5));
        let resolve = || {
            if resized {
                resized_provider.resolve(&config)
            } else {
                provider.resolve(&config)
            }
        };
        let cached = || {
            if resized {
                resized_provider.resolve_cached(&config, None)
            } else {
                provider.resolve_cached(&config, None)
            }
        };
        assert!(!loader.contains_request(&request));
        assert!(cached().is_none());
        let stream = resolve();
        assert_eq!(loader.pending_image_count(), 1);
        assert_eq!(cached(), Some(stream.clone()));
        if !resized {
            assert!(loader.contains_request(&request));
        }
        let errors = Rc::new(Cell::new(0));
        let _listener = stream.listen(
            ImageStreamListener::new(Rc::new(|_, _| panic!("404 was decoded"))).on_error(Rc::new(
                {
                    let errors = errors.clone();
                    let loader = loader.clone();
                    let drained = drained.clone();
                    move |error, _| {
                        assert_eq!(
                            error,
                            ImageError::NetworkStatus {
                                status: 404,
                                uri: URL.into()
                            }
                        );
                        assert_eq!(drained.load(Ordering::Relaxed), 3);
                        assert_eq!(loader.pending_image_count(), 0);
                        errors.set(errors.get() + 1);
                    }
                },
            )),
        );
        finish(&stream);
        assert_eq!(errors.get(), 1);
        assert!(!loader.contains_request(&request));
        assert!(
            cached().is_none(),
            "the exact provider variant must be untracked"
        );
        assert_eq!(loader.retained(), (0, 0));
        let retry = resolve();
        let duplicate = resolve();
        assert_eq!(retry, duplicate);
        assert_eq!(cached(), Some(retry.clone()));
        let frames = Rc::new(RefCell::new(Vec::new()));
        let _subscribers = [&retry, &duplicate].map(|stream| {
            let frames = frames.clone();
            stream.listen(ImageStreamListener::new(Rc::new(
                move |info, synchronous| {
                    assert!(!synchronous);
                    let decoded = info.image().decoded();
                    assert_eq!((decoded.width(), decoded.height()), (1, 1));
                    frames.borrow_mut().push(info.image().id());
                },
            )))
        });
        finish(&retry);
        assert!(matches!(retry.state(), ImageLoadState::Ready(_)));
        assert_eq!(client.calls(), 2);
        assert_eq!(frames.borrow().len(), 2);
        assert_eq!(frames.borrow()[0], frames.borrow()[1]);
        assert_eq!(cached(), Some(retry));
        owner.join();
    }
}

#[test]
fn a_socket_failure_is_untracked_at_delivery_and_the_next_resolution_retries() {
    let transport = ImageError::Io("socket closed".into());
    let client = Client::new([Err(transport.clone()), Ok(success())]);
    let owner = Executor::default();
    let loader = owner.loader(client.clone());
    let request = NetworkImageRequest::new(URL);
    let provider = loader.image(request.clone());
    let configuration = ImageConfiguration::empty();
    let stream = provider.resolve(&configuration);
    assert!(loader.contains_request(&request));
    assert_eq!(loader.pending_image_count(), 1);
    let errors = Rc::new(RefCell::new(Vec::new()));
    let _listener = stream.listen(
        ImageStreamListener::new(Rc::new(|_, _| panic!("socket failed"))).on_error(Rc::new({
            let errors = errors.clone();
            let loader = loader.clone();
            let request = request.clone();
            move |error, _| {
                assert!(!loader.contains_request(&request));
                errors.borrow_mut().push(error);
            }
        })),
    );
    finish(&stream);
    assert_eq!(errors.borrow().as_slice(), std::slice::from_ref(&transport));
    assert_eq!(stream.state(), ImageLoadState::Failed(transport));
    assert_eq!(loader.pending_image_count(), 0);
    let retry = provider.resolve(&configuration);
    finish(&retry);
    assert!(matches!(retry.state(), ImageLoadState::Ready(_)));
    assert_eq!(client.calls(), 2);
    owner.join();
}

#[test]
fn equal_provider_arguments_reuse_pending_and_ready_work_but_headers_are_significant() {
    let client = Client::new([Ok(success()), Ok(success())]);
    let owner = Executor::default();
    let loader = owner.loader(client.clone());
    let config = ImageConfiguration::empty();
    let request = |value: &str| {
        NetworkImageRequest::new(URL).with_headers(BTreeMap::from([("key".into(), value.into())]))
    };
    let first = loader.image(request("value"));
    let same = loader.image(request("value"));
    assert_eq!(first, same);
    assert_eq!(loader.live_image_count(), 0);
    assert!(same.resolve_cached(&config, None).is_none());
    let pending = first.resolve(&config);
    assert_eq!(same.resolve(&config), pending);
    assert_eq!(loader.pending_image_count(), 1);
    let _live = pending.listen(ImageStreamListener::new(Rc::new(|_, _| {})));
    finish(&pending);
    assert_eq!(loader.retained(), (1, 4));
    assert_eq!(loader.live_image_count(), 1);
    assert_eq!(same.resolve(&config), pending);
    assert_eq!(client.calls(), 1);
    assert_eq!(loader.live_image_count(), 1);

    let distinct = loader.image(request("different")).resolve(&config);
    finish(&distinct);
    assert_ne!(distinct, pending);
    assert_eq!(client.calls(), 2);
    assert_eq!(loader.retained(), (2, 8));
    owner.join();
}

#[test]
fn clearing_pending_work_prevents_late_admission_and_budget_preserves_returned_frames() {
    let client = Client::new([Ok(success()), Ok(success()), Ok(success())]);
    let jobs = Rc::new(RefCell::new(Vec::<NetworkImageJob>::new()));
    let loader = NetworkImageLoader::with_limits(
        client.clone(),
        {
            let jobs = jobs.clone();
            move |job| {
                jobs.borrow_mut().push(job);
                Ok(())
            }
        },
        ImageCacheLimits::new(1, 4),
    );
    let config = ImageConfiguration::empty();
    let request = NetworkImageRequest::new(URL);
    let descriptor = loader.image(request.clone());
    let stale = descriptor.resolve(&config);
    loader.clear();
    assert_eq!(loader.pending_image_count(), 0);
    let active = descriptor.resolve(&config);
    let current = thread::spawn(jobs.borrow_mut().pop().unwrap());
    finish(&active);
    current.join().unwrap();
    let old = thread::spawn(jobs.borrow_mut().pop().unwrap());
    finish(&stale);
    old.join().unwrap();
    assert_eq!(descriptor.resolve(&config), active);
    assert_ne!(stale, active);
    let live = active.listen(ImageStreamListener::new(Rc::new(|_, _| {})));

    let another = loader.image(NetworkImageRequest::new(
        "https://images.example.invalid/second.png",
    ));
    let last = another.resolve(&config);
    let worker = thread::spawn(jobs.borrow_mut().pop().unwrap());
    finish(&last);
    worker.join().unwrap();
    assert!(!loader.contains_request(&request));
    assert!(matches!(active.state(), ImageLoadState::Ready(_)));
    assert_eq!(loader.retained(), (1, 4));
    assert_eq!(loader.live_image_count(), 1);
    assert_eq!(
        descriptor.resolve_cached(&config, None),
        Some(active.clone())
    );
    drop(live);
    assert_eq!(loader.live_image_count(), 0);
    assert!(descriptor.resolve_cached(&config, None).is_none());
}

#[test]
fn identical_requests_use_only_their_selected_client_and_its_own_cache() {
    let error1 = ImageError::Io("client1".into());
    let error2 = ImageError::Io("client2".into());
    let client1 = Client::new([Err(error1.clone()), Ok(success())]);
    let client2 = Client::new([Err(error2.clone()), Ok(success())]);
    let executor = Executor::default();
    let loader1 = executor.loader(client1.clone());
    let loader2 = executor.loader(client2.clone());
    let request = NetworkImageRequest::new(URL);
    let first = loader1.image(request.clone());
    let second = loader2.image(request);
    assert_ne!(first, second);
    let configuration = ImageConfiguration::empty();
    for (descriptor, error) in [(&first, error1), (&second, error2)] {
        let stream = descriptor.resolve(&configuration);
        let observed = Rc::new(RefCell::new(Vec::new()));
        stream.set_unhandled_error_reporter(|error, _| {
            panic!("the active listener should prevent a fallback report: {error}")
        });
        let _listener = stream.listen(
            ImageStreamListener::new(Rc::new(|_, _| panic!("the selected client failed")))
                .on_error(Rc::new({
                    let observed = observed.clone();
                    move |error, _| observed.borrow_mut().push(error)
                })),
        );
        finish(&stream);
        assert_eq!(observed.borrow().as_slice(), std::slice::from_ref(&error));
    }
    let ready1 = first.resolve(&configuration);
    finish(&ready1);
    assert!(second.resolve_cached(&configuration, None).is_none());
    let ready2 = second.resolve(&configuration);
    finish(&ready2);
    assert_ne!(ready1, ready2);
    assert_eq!(client1.calls(), 2);
    assert_eq!(client2.calls(), 2);
    executor.join();
}

#[cfg(debug_assertions)]
#[test]
fn a_debug_scope_selects_the_other_client_without_reusing_the_original_cache() {
    let error1 = ImageError::Io("client1".into());
    let error2 = ImageError::Io("client2".into());
    let client1 = Client::new([Err(error1.clone()), Ok(success())]);
    let client2 = Client::new([Err(error2.clone()), Ok(success())]);
    let executor = Executor::default();
    let starting = executor.loader(client1.clone());
    let replacement = executor.loader(client2.clone());
    let provider = starting.image(NetworkImageRequest::new(URL));
    let config = ImageConfiguration::empty();
    let errors = Rc::new(RefCell::new(Vec::new()));
    for resolve in [false, true] {
        let stream = if resolve {
            starting.with_debug_loader(&replacement, || provider.resolve(&config))
        } else {
            provider.resolve(&config)
        };
        let errors = errors.clone();
        let _listener = stream.listen(
            ImageStreamListener::new(Rc::new(|_, _| panic!("the selected client failed")))
                .on_error(Rc::new(move |error, _| errors.borrow_mut().push(error))),
        );
        finish(&stream);
    }
    assert_eq!(*errors.borrow(), [error1, error2]);

    let default = provider.resolve(&config);
    finish(&default);
    let override_stream = starting.with_debug_loader(&replacement, || {
        assert!(provider.resolve_cached(&config, None).is_none());
        let stream = provider.resolve(&config);
        assert_ne!(stream, default);
        assert_eq!(provider.resolve(&config), stream);
        stream
    });
    assert_eq!(provider.resolve(&config), default);
    finish(&override_stream);
    starting.with_debug_loader(&replacement, || {
        assert_eq!(
            provider.resolve_cached(&config, None),
            Some(override_stream)
        );
    });
    assert_eq!(provider.resolve_cached(&config, None), Some(default));
    assert_eq!((client1.calls(), client2.calls()), (2, 2));
    executor.join();
}

#[cfg(debug_assertions)]
#[test]
fn nested_debug_scopes_restore_the_original_pending_job_after_an_unwind() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let clients = [
        Client::new([Ok(success())]),
        Client::new([Ok(success())]),
        Client::new([Ok(success())]),
    ];
    let executor = Executor::default();
    let starting = executor.loader(clients[0].clone());
    let outer = executor.loader(clients[1].clone());
    let inner = executor.loader(clients[2].clone());
    let provider = starting.image(NetworkImageRequest::new(URL));
    let config = ImageConfiguration::empty();
    let pending_default = provider.resolve(&config);
    let pending_outer = starting.with_debug_loader(&outer, || {
        let pending = provider.resolve(&config);
        assert_ne!(pending, pending_default);
        let issue = catch_unwind(AssertUnwindSafe(|| {
            starting.with_debug_loader(&inner, || {
                let stream = provider.resolve(&config);
                assert_ne!(stream, pending);
                assert_ne!(stream, pending_default);
                finish(&stream);
                panic!("leave the inner debug scope");
            })
        }));
        assert!(issue.is_err());
        assert_eq!(provider.resolve(&config), pending);
        pending
    });
    assert_eq!(provider.resolve(&config), pending_default);
    finish(&pending_outer);
    finish(&pending_default);
    executor.join();
    assert_eq!(clients.each_ref().map(|client| client.calls()), [1, 1, 1]);
    assert_eq!(starting.retained(), (1, 4));
    assert_eq!(outer.retained(), (1, 4));
    assert_eq!(inner.retained(), (1, 4));
}

#[test]
fn network_thumbnail_decodes_on_worker_and_shares_its_own_cache_key() {
    use super::thumbnail::{check_mean, stripes};
    let response = || {
        let jpeg = stripes(256, 128);
        Ok(NetworkImageResponse::new(
            200,
            Some(jpeg.len() as u64),
            [Ok(jpeg)].into_iter(),
        ))
    };
    let client = Client::new([response(), response()]);
    let owner = Executor::default();
    let loader = owner.loader(client.clone());
    let request = NetworkImageRequest::new(URL);
    let provider = loader.image(request.clone());
    let cfg = ImageConfiguration::empty();
    let variant = ResizeImage::new(provider, Some(32), None);
    check_mean(&variant.load().unwrap());
    let stream = variant.resolve(&cfg);
    assert_eq!(stream, variant.resolve(&cfg));
    finish(&stream);
    owner.join();
    let ImageLoadState::Ready(image) = stream.state() else {
        panic!("expected network thumbnail")
    };
    check_mean(&image);
    assert_eq!(
        image.source(),
        &incular_image::ImageSource::Network(URL.into())
    );
    assert_eq!(variant.resolve_cached(&cfg, None), Some(stream));
    assert!(!loader.contains_request(&request));
    assert_eq!(client.calls(), 2);
}

#[test]
fn streamed_png_joins_pending_work_and_only_admits_the_finished_variant() {
    let png = super::thumbnail::patterned_png(image::ExtendedColorType::Rgba8, 97, 63);
    let raw = incular_image::ImageHandle::from_bytes(&png).unwrap();
    let cfg = ImageConfiguration::empty();
    let expected = incular_image::ImageResizeOptions {
        width: Some(12),
        ..Default::default()
    }
    .resize(raw, &cfg)
    .unwrap();
    let client = Client::new([Ok(NetworkImageResponse::new(
        200,
        Some(png.len() as u64),
        png.chunks(73)
            .map(|chunk| Ok(chunk.to_vec()))
            .collect::<Vec<_>>()
            .into_iter(),
    ))]);
    let executor = Executor::default();
    let loader = executor.loader(client.clone());
    let request = NetworkImageRequest::new(URL);
    let variant = ResizeImage::new(loader.image(request.clone()), Some(12), None);
    let stream = variant.resolve(&cfg);
    assert_eq!(stream, variant.resolve(&cfg));
    finish(&stream);
    executor.join();
    let ImageLoadState::Ready(image) = stream.state() else {
        panic!("PNG variant not delivered")
    };
    assert_eq!(image.decoded(), expected.decoded());
    assert_eq!(variant.resolve_cached(&cfg, None), Some(stream));
    assert!(!loader.contains_request(&request));
    assert_eq!(client.calls(), 1);
}
