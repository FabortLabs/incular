//! Cache behavior from Flutter 3.50.0 services and Foundation.

use std::{
    convert::Infallible,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use incular_assets::{
    AssetBundle, AssetError, CachingAssetBundle, replace_root_asset_bundle, root_asset_bundle,
};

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

#[test]
fn root_bundle_evicts_the_shared_structured_value_by_key() {
    struct RestoreRoot(Option<Arc<dyn AssetBundle>>);

    impl Drop for RestoreRoot {
        fn drop(&mut self) {
            replace_root_asset_bundle(self.0.take());
        }
    }

    let loads = Arc::new(AtomicUsize::new(0));
    let bundle = Arc::new(CachingAssetBundle::new(StructuredEvictionAssets(
        loads.clone(),
    )));
    let _restore = RestoreRoot(replace_root_asset_bundle(Some(bundle)));
    let root = root_asset_bundle();
    let parse_once = |text: &str| {
        assert_eq!(text.as_bytes(), &[0; 5]);
        Ok::<_, Infallible>(true)
    };
    let first = root
        .load_cached_structured_data("test", parse_once)
        .unwrap();
    assert!(*first);
    let hit = root_asset_bundle()
        .load_cached_structured_data("test", |_| -> Result<bool, Infallible> {
            panic!("the already parsed root value must be reused");
        })
        .unwrap();
    assert!(Arc::ptr_eq(&first, &hit));
    assert_eq!(loads.load(Ordering::Relaxed), 1);

    root_asset_bundle().evict("test");
    assert_eq!(
        loads.load(Ordering::Relaxed),
        1,
        "the evict operation is lazy"
    );
    let reloaded = root
        .load_cached_structured_data("test", |text| {
            assert_eq!(text.as_bytes(), &[0; 5]);
            Ok::<_, Infallible>(false)
        })
        .unwrap();
    assert!(!*reloaded);
    assert!(*first, "eviction does not invalidate an outstanding asset");
    assert_eq!(loads.load(Ordering::Relaxed), 2);
}

#[test]
fn an_erased_bundle_and_its_typed_handle_use_the_same_per_kind_cache() {
    struct NonClone(usize);

    let loads = Arc::new(AtomicUsize::new(0));
    let concrete = CachingAssetBundle::new(StructuredEvictionAssets(loads.clone()));
    let erased: &dyn AssetBundle = &concrete;
    assert_eq!(
        concrete.load_structured_data("test", |text| Ok::<_, Infallible>(text.len())),
        Ok(5)
    );
    assert_eq!(
        *erased
            .load_cached_structured_data("test", |_| Ok::<_, Infallible>(0_usize))
            .unwrap(),
        5
    );
    assert_eq!(
        erased.load_cached_structured_data("test", |_| Ok::<_, Infallible>(false)),
        Err(AssetError::TypeMismatch { key: "test".into() })
    );
    assert_eq!(loads.load(Ordering::Relaxed), 1);

    let bytes = || {
        erased
            .load_cached_structured_binary_data("test", |bytes| {
                assert_eq!(bytes, &[0; 5]);
                Ok::<_, Infallible>(NonClone(bytes.len()))
            })
            .unwrap()
    };
    let first = bytes();
    assert_eq!(first.0, 5);
    assert!(Arc::ptr_eq(&first, &bytes()));
    assert_eq!(loads.load(Ordering::Relaxed), 2);
    erased.evict("test");
    assert!(!Arc::ptr_eq(&first, &bytes()));
    assert_eq!(loads.load(Ordering::Relaxed), 3);
    assert_eq!(
        *erased
            .load_cached_structured_data("test", |_| Ok::<_, Infallible>(7_usize))
            .unwrap(),
        7
    );
    assert_eq!(loads.load(Ordering::Relaxed), 4);
    assert_eq!(
        erased.load_structured_data("test", |_| Ok::<_, Infallible>(8_usize)),
        Ok(8),
        "the existing uncached parser still reads independently",
    );
    assert_eq!(
        *erased
            .load_cached_structured_data("test", |_| Ok::<_, Infallible>(9_usize))
            .unwrap(),
        7
    );
    assert_eq!(loads.load(Ordering::Relaxed), 5);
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
