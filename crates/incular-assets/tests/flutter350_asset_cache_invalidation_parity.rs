//! Text-cache behavior from Flutter 3.50.0 services/asset_bundle_test.dart.
//! Structured binary parsing has no public Incular counterpart.

use std::{
    convert::Infallible,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use incular_assets::{AssetBundle, AssetError, CachingAssetBundle};

const MANIFEST: &str = "AssetManifest.json";

struct StructuredEvictionAssets(Arc<AtomicUsize>);

impl AssetBundle for StructuredEvictionAssets {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        if key != "test" {
            return Err(AssetError::NotFound(key.to_owned()));
        }
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(Arc::from(&[0u8; 5][..]))
    }
}

#[test]
fn flutter350_service_evict_drops_parsed_data_without_loading_the_asset() {
    let loads = Arc::new(AtomicUsize::new(0));
    let bundle = CachingAssetBundle::new(StructuredEvictionAssets(Arc::clone(&loads)));
    let parses = AtomicUsize::new(0);
    let load = |result| {
        bundle
            .load_structured_data("test", |data| {
                assert_eq!(data.as_bytes(), &[0; 5]);
                parses.fetch_add(1, Ordering::Relaxed);
                Ok::<_, Infallible>(result)
            })
            .unwrap()
    };
    let counts = || {
        (
            loads.load(Ordering::Relaxed),
            parses.load(Ordering::Relaxed),
        )
    };
    assert!(load(true));
    assert_eq!(counts(), (1, 1));
    assert!(load(false), "cache returns the original parsed result");
    assert_eq!(counts(), (1, 1));
    bundle.evict("test");
    assert_eq!(counts(), (1, 1), "eviction must not preload or parse");
    assert!(!load(false));
    assert_eq!(counts(), (2, 2));
}

#[derive(Default)]
struct TestAssets {
    counter: AtomicUsize,
}

impl AssetBundle for TestAssets {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        match key {
            "counter" => {
                let count = self.counter.fetch_add(1, Ordering::Relaxed) + 1;
                Ok(count.to_string().into_bytes().into())
            }
            MANIFEST => Ok(Arc::from(&br#"{"one":["one"]}"#[..])),
            _ => Err(AssetError::NotFound(key.to_owned())),
        }
    }
}

fn counter(bundle: &CachingAssetBundle<TestAssets>) -> Arc<str> {
    bundle.load_string("counter", true).unwrap()
}

fn parsed(bundle: &CachingAssetBundle<TestAssets>, value: &'static str) -> &'static str {
    bundle
        .load_structured_data(MANIFEST, |_| Ok::<_, Infallible>(value))
        .unwrap()
}

// Upstream :116, text and structured-text portions. The caches are both
// populated before a single clear; both sources must be evaluated again.
#[test]
fn clear_invalidates_cached_strings_and_parsed_text() {
    let bundle = CachingAssetBundle::new(TestAssets::default());
    assert_eq!(&*counter(&bundle), "1");
    assert_eq!(parsed(&bundle, "one"), "one");
    assert_eq!(&*counter(&bundle), "1");
    assert_eq!(parsed(&bundle, "ignored"), "one");

    bundle.clear();

    assert_eq!(&*counter(&bundle), "2");
    assert_eq!(parsed(&bundle, "two"), "two");
}

// Upstream :147, text and structured-text portions. Each eviction has an
// explicit unaffected-key control.
#[test]
fn evict_reloads_only_the_named_string_or_parsed_text_key() {
    let bundle = CachingAssetBundle::new(TestAssets::default());
    assert_eq!(&*counter(&bundle), "1");
    assert_eq!(parsed(&bundle, "one"), "one");

    bundle.evict("counter");
    assert_eq!(&*counter(&bundle), "2");
    assert_eq!(parsed(&bundle, "ignored"), "one");

    bundle.evict(MANIFEST);
    assert_eq!(&*counter(&bundle), "2");
    assert_eq!(parsed(&bundle, "two"), "two");
}
