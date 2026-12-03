//! UI listener ownership for the decoded bundle cache.

use super::*;
use incular_assets::AssetBundle;

#[derive(Hash, PartialEq, Eq)]
enum SourceKey {
    Bundle {
        identity: usize,
        name: String,
        scale: u64,
    },
    File(FileImage),
    Provider(provider_cache::ProviderKey),
}

#[derive(Hash, PartialEq, Eq)]
struct Key {
    owner: usize,
    source: SourceKey,
    resize: Option<ImageResizeOptions>,
}

impl Key {
    fn new(cache: &BundleImageCache, key: &BundleDecodeKey) -> Self {
        let source = match &key.source {
            DecodeSource::Bundle(asset) => SourceKey::Bundle {
                identity: Arc::as_ptr(asset.bundle.shared()) as *const () as usize,
                name: asset.name.clone(),
                scale: crate::asset_image::comparable_scale(asset.scale),
            },
            DecodeSource::File(file) => SourceKey::File(file.clone()),
            DecodeSource::Provider(key) => SourceKey::Provider(key.clone()),
        };
        Self {
            owner: Arc::as_ptr(&cache.0) as usize,
            source,
            resize: key.resize,
        }
    }
}

struct Entry {
    owner: Weak<Mutex<State>>,
    bundle: Option<Weak<dyn AssetBundle>>,
    stream: crate::stream::WeakImageStream,
    pending: Option<Weak<PendingDecode>>,
}

struct Memo {
    entries: HashMap<Key, Entry>,
    next_sweep: usize,
}

thread_local! {
    static LIVE: RefCell<Memo> = RefCell::new(Memo {
        entries: HashMap::new(),
        next_sweep: 32,
    });
}

pub(super) fn remember(
    cache: &BundleImageCache,
    key: &BundleDecodeKey,
    stream: &ImageStream,
    pending: Option<&Pending>,
) {
    let retired = LIVE.with(|memo| {
        let mut memo = memo.borrow_mut();
        let retired = if memo.entries.len() >= memo.next_sweep {
            let retired = memo
                .entries
                .extract_if(|_, entry| {
                    !(entry.owner.strong_count() != 0
                        && entry
                            .bundle
                            .as_ref()
                            .is_none_or(|bundle| bundle.strong_count() != 0)
                        && (entry.stream.is_live()
                            || entry
                                .pending
                                .as_ref()
                                .is_some_and(|job| job.strong_count() != 0)))
                })
                .collect();
            memo.next_sweep = memo.entries.len().saturating_mul(2).max(32);
            retired
        } else {
            Vec::new()
        };
        memo.entries.insert(
            Key::new(cache, key),
            Entry {
                owner: Arc::downgrade(&cache.0),
                bundle: match &key.source {
                    DecodeSource::Bundle(asset) => Some(Arc::downgrade(asset.bundle.shared())),
                    DecodeSource::File(_) | DecodeSource::Provider(_) => None,
                },
                stream: stream.downgrade(),
                pending: pending.map(Arc::downgrade),
            },
        );
        retired
    });
    drop(retired);
}

pub(super) fn stream(cache: &BundleImageCache, key: &BundleDecodeKey) -> Option<ImageStream> {
    let stream = LIVE.with(|memo| {
        memo.borrow()
            .entries
            .get(&Key::new(cache, key))?
            .stream
            .upgrade()
    })?;
    stream.has_live_image_observers().then_some(stream)
}

pub(super) fn is_live(
    cache: &BundleImageCache,
    key: &BundleDecodeKey,
    pending: Option<&Pending>,
) -> bool {
    LIVE.with(|memo| {
        let memo = memo.borrow();
        let Some(entry) = memo.entries.get(&Key::new(cache, key)) else {
            return false;
        };
        let pending = pending.is_some_and(|job| {
            entry
                .pending
                .as_ref()
                .is_some_and(|old| old.as_ptr() == Arc::as_ptr(job))
        });
        pending
            || entry
                .stream
                .upgrade()
                .is_some_and(|stream| stream.has_live_image_observers())
    })
}

pub(super) fn count(cache: &BundleImageCache, pending: &HashSet<usize>) -> usize {
    let owner = Arc::as_ptr(&cache.0) as usize;
    LIVE.with(|memo| {
        memo.borrow()
            .entries
            .iter()
            .filter(|(key, entry)| {
                key.owner == owner
                    && (entry
                        .pending
                        .as_ref()
                        .is_some_and(|job| pending.contains(&(job.as_ptr() as usize)))
                        || entry
                            .stream
                            .upgrade()
                            .is_some_and(|stream| stream.has_live_image_observers()))
            })
            .count()
    })
}

pub(super) fn remove(cache: &BundleImageCache, key: &BundleDecodeKey) {
    let _ = LIVE.try_with(|memo| {
        memo.borrow_mut()
            .entries
            .remove_entry(&Key::new(cache, key))
    });
}

pub(super) fn clear(cache: &BundleImageCache) {
    let owner = Arc::as_ptr(&cache.0) as usize;
    let _ = LIVE.try_with(|memo| {
        memo.borrow_mut()
            .entries
            .extract_if(|key, _| key.owner == owner)
            .collect::<Vec<_>>()
    });
}
