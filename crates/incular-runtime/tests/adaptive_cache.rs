use incular_assets::{AssetBundle, AssetError, AssetLoadCallback, MemoryAssetBundle};
use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_image::{
    ExactAssetImage, ImageConfiguration, ImageProvider, shared_bundle_image_cache,
};
use incular_runtime::Application;
use incular_widgets::Text;
use std::sync::{Arc, Mutex};

const PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decode_cache_8x8.png"
);
fn app() -> Application {
    Application::new(|_| {
        Text::new("cache me")
            .text_direction(incular_config::TextDirection::Ltr)
            .into()
    })
    .unwrap()
}
fn frame(a: &mut Application) {
    a.run_window_frame_at(
        a.primary_window(),
        Constraints::tight(Size::new(120., 80.)),
        Instant::now(),
    )
    .unwrap()
    .unwrap();
}

#[test]
fn thread_shares_provider_cost_and_all_windows_recover_after_pressure() {
    let mut a = app();
    let mut b = app();
    let image =
        ExactAssetImage::new("icon").bundle(Arc::new(MemoryAssetBundle::new().with("icon", PNG)));
    a.set_ui_cache_budget(65536);
    frame(&mut a);
    frame(&mut b);
    let start = a.ui_cache_usage();
    assert_eq!(start.windows, 2);
    assert!(start.text_bytes > 0);
    let live = image.load().unwrap();
    for _ in 0..64 {
        assert_eq!(image.load().unwrap().id(), live.id());
        frame(&mut a);
    }
    let warm = b.ui_cache_usage();
    assert!(warm.provider_grants[0] > start.provider_grants[0]);
    assert!(warm.provider_grants.iter().sum::<u64>() + warm.text_grant <= warm.available);
    assert_eq!(warm.provider_bytes[0], 256);
    b.handle_memory_pressure();
    let cold = a.ui_cache_usage();
    eprintln!("start {start:?} hot {warm:?} pressure {cold:?}");
    assert_eq!(cold.available, 16384);
    assert_eq!(cold.provider_bytes, [0, 0]);
    assert_eq!(cold.text_bytes, 0);
    assert_eq!(live.decoded().pixels()[..4], [28, 94, 193, 255]);
    for _ in 0..127 {
        frame(&mut a);
    }
    assert_eq!(a.ui_cache_usage().available, 16384);
    frame(&mut a);
    assert_eq!(a.ui_cache_usage().available, 32768);
    for _ in 0..256 {
        frame(&mut a);
    }
    assert_eq!(a.ui_cache_usage().available, 65536);
    drop(b);
    assert_eq!(a.ui_cache_usage().windows, 1);
    a.set_ui_cache_budget(128);
    let _ = image.load().unwrap();
    assert_eq!(shared_bundle_image_cache().retained(), (0, 0));
    drop(a);
    assert_eq!(live.decoded().pixels().len(), 256);
}

#[derive(Default)]
struct Deferred(Mutex<Vec<AssetLoadCallback>>);
impl AssetBundle for Deferred {
    fn load(&self, _: &str) -> Result<Arc<[u8]>, AssetError> {
        panic!("synchronous fallback")
    }
    fn load_async(&self, _: &str, done: AssetLoadCallback) {
        self.0.lock().unwrap().push(done);
    }
}

#[test]
fn pressure_does_not_detach_a_pending_decode_or_fork_its_loader() {
    let a = app();
    let source = Arc::new(Deferred::default());
    let image = ExactAssetImage::new("icon").bundle(source.clone());
    let key = image.obtain_key(&ImageConfiguration::empty());
    let cache = shared_bundle_image_cache();
    let first = cache.resolve_stream(key.clone());
    a.set_ui_cache_budget(0);
    a.handle_memory_pressure();
    let second = cache.resolve_stream(key);
    assert_eq!(cache.pending_image_count(), 1);
    let mut jobs = std::mem::take(&mut *source.0.lock().unwrap());
    assert_eq!(jobs.len(), 1);
    jobs.pop().unwrap()(Ok(Arc::from(PNG)));
    for _ in 0..12 {
        if !incular_animation::scheduler::has_ready_scheduled_task() {
            break;
        }
        let _ = incular_animation::scheduler::run_one_scheduled_task();
    }
    assert_eq!(first.state(), second.state());
    assert!(matches!(
        first.state(),
        incular_image::ImageLoadState::Ready(_)
    ));
    assert_eq!(cache.pending_image_count(), 0);
    assert_eq!(cache.retained(), (0, 0));
}

#[test]
fn grants_respect_zero_caps_and_redistribute_even_at_integer_limits() {
    use incular_core::cache_budget::grants;
    assert_eq!(
        grants(12, &[(0, 8), (8, 0), (1, 10), (10, 1), (10, 1)]),
        [0, 0, 1, 5, 5]
    );
    assert_eq!(
        grants(u64::MAX, &[(u64::MAX, u64::MAX), (u64::MAX, u64::MAX)]),
        [u64::MAX / 2; 2]
    );
    for n in 1..=17u64 {
        let claims: Vec<_> = (0..n).map(|i| (i * i, i % 7)).collect();
        for bytes in 0..512 {
            let allocations = grants(bytes, &claims);
            assert!(allocations.iter().sum::<u64>() <= bytes);
            for (value, &(max, weight)) in allocations.iter().zip(&claims) {
                assert!(*value <= max && (weight != 0 || *value == 0));
            }
            let reversed: Vec<_> = claims.iter().rev().copied().collect();
            assert!(grants(bytes, &reversed).iter().rev().eq(&allocations));
        }
    }
}
