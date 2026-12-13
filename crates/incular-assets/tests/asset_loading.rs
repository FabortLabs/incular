use incular_assets::{
    AssetBundle, AssetError, AssetLoadCallback, CachingAssetBundle, FontBytes, MemoryAssetBundle,
    PathOverrideBundle, TypedAsset,
};
use std::{
    sync::{Arc, Mutex},
    task::{Context, Waker},
};

#[test]
fn overrides_preserve_cached_values_and_evict_by_target() {
    let cache = Arc::new(CachingAssetBundle::new(
        MemoryAssetBundle::new()
            .with("file", b"mapped".as_slice())
            .with("other", b"other".as_slice()),
    ));
    let direct = PathOverrideBundle::new(cache.clone());
    let mapped = direct
        .clone()
        .with_override("alias", "file")
        .with_override("file", "other");
    let read = |bundle: &dyn AssetBundle, key: &str| {
        bundle
            .load_cached_structured_binary_data(key, |bytes| Ok::<_, String>(bytes.len()))
            .unwrap()
    };
    let first = read(cache.as_ref(), "file");
    assert!(Arc::ptr_eq(&first, &read(&direct, "file")));
    assert!(Arc::ptr_eq(&first, &read(&mapped, "alias")));
    assert_eq!(&*mapped.load_string("alias", true).unwrap(), "mapped");
    mapped.evict("alias");
    assert!(!Arc::ptr_eq(&first, &read(&direct, "file")));
    let second = read(&mapped, "alias");
    mapped.clear();
    assert!(!Arc::ptr_eq(&second, &read(&direct, "file")));
}

#[test]
fn typed_loads_share_font_bytes_and_report_decode_errors() {
    let bytes: Arc<[u8]> = Arc::from([255, 0]);
    let memory = MemoryAssetBundle::new().with("font", bytes.clone());
    let bundle: &dyn AssetBundle = &memory;
    let font = bundle.load_typed::<FontBytes>("font").unwrap();
    assert_eq!(font.as_ptr(), bytes.as_ptr());
    assert_eq!(
        bundle.load_typed::<Arc<str>>("font"),
        Err(AssetError::InvalidUtf8("font".into()))
    );
    assert_eq!(
        pollster::block_on(bundle.load_typed_async::<Arc<[u8]>>("missing")),
        Err(AssetError::NotFound("missing".into()))
    );
}

#[derive(Default)]
struct Deferred(Mutex<Option<AssetLoadCallback>>);

impl AssetBundle for Deferred {
    fn load(&self, _: &str) -> Result<Arc<[u8]>, AssetError> {
        panic!("unexpected synchronous read")
    }
    fn load_async(&self, key: &str, done: AssetLoadCallback) {
        assert_eq!(key, "target");
        *self.0.lock().unwrap() = Some(done);
    }
}

struct Header(u8);
impl TypedAsset for Header {
    fn decode_asset(key: &str, bytes: Arc<[u8]>) -> Result<Self, AssetError> {
        assert_eq!(key, "logical");
        Ok(Self(bytes[0]))
    }
}

#[test]
fn deferred_transport_uses_physical_path_and_decoder_sees_logical_key() {
    let source = Arc::new(Deferred::default());
    let mapped = PathOverrideBundle::new(source.clone()).with_override("logical", "target");
    let bundle: &dyn AssetBundle = &mapped;
    let mut future = std::pin::pin!(bundle.load_typed_async::<Header>("logical"));
    assert!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    source.0.lock().unwrap().take().unwrap()(Ok(Arc::from([42])));
    assert_eq!(pollster::block_on(future).unwrap().0, 42);
}
