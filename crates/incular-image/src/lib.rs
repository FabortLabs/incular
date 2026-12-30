//! Renderer-neutral raster image resources and loading.
//!
//! This crate owns CPU image bytes and their stable identities. GPU upload,
//! sampling, display-list commands, and widget layout belong to their own
//! crates, preserving a one-way dependency from those consumers to images.

mod asset_image;
mod bundled_cache;
#[cfg(not(all(feature = "gif", feature = "webp")))]
mod disabled_formats;
mod encoded_reader;
mod file_worker;
#[cfg(feature = "gif")]
mod gif_animation;
mod info;
mod listener;
#[cfg(all(feature = "network", not(target_arch = "wasm32")))]
mod network_client;
#[cfg(all(feature = "network", target_arch = "wasm32"))]
mod network_fetch;
mod network_image;
mod network_provider;
mod playback;
mod resize;
mod stream;
mod thumbnail;
#[cfg(feature = "webp")]
mod webp_animation;

pub use asset_image::{
    AssetBundleImageKey, AssetImage, AssetImageKeyCallback, ExactAssetImage, ImageAssetBundle,
};

pub use bundled_cache::{
    BundleImageCache, BundleImageCacheStatus, ProviderImageCache, clear_shared_bundle_image_cache,
    clear_shared_bundle_live_images, shared_bundle_image_cache,
};

#[cfg(not(feature = "gif"))]
pub use disabled_formats::AnimatedGifDecoder;
#[cfg(not(feature = "webp"))]
pub use disabled_formats::AnimatedWebpDecoder;
#[doc(hidden)]
pub use file_worker::{FileImageWorker, FileImageWorkerScope};
#[cfg(feature = "gif")]
pub use gif_animation::AnimatedGifDecoder;
pub use info::ImageInfo;
pub use listener::{
    ImageChunkListener, ImageErrorListener, ImageListener, ImageStreamListener,
    ImageStreamSubscription,
};
pub use network_image::{
    MAX_NETWORK_IMAGE_ENCODED_BYTES, NetworkImageHttpClient, NetworkImageJob, NetworkImageRequest,
    NetworkImageResponse,
};
pub use network_provider::{NetworkImage, NetworkImageLoader, NetworkImageOptions};
pub use playback::{
    DecodedImageFrame, ImageDecodeCompletion, ImageFrameCodec, ImageFrameDemand, ImagePlayback,
    ImagePlaybackIdleSubscription, ImagePlaybackKeepAlive, ImagePlaybackSubscription,
    WeakImagePlayback,
};
pub use resize::{ImageResizeOptions, ResizeImage, ResizeImageKey, ResizeImagePolicy};
#[doc(hidden)]
pub use stream::ImageStreamLiveUse;
#[cfg(feature = "webp")]
pub use webp_animation::AnimatedWebpDecoder;

#[doc(hidden)]
pub fn has_gif_signature(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

pub use stream::{
    AnyImageProvider, ImageChunkEvent, ImageChunkSubscription, ImageFramePublisher,
    ImageFrameSubscription, ImageLoadState, ImageStream, ImageStreamCompleter,
};

use encoded_reader::EncodedReader;
use incular_core::finite_non_negative;
use smart_default::SmartDefault;
use std::{
    cell::{OnceCell, RefCell},
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use image::{ImageDecoder, metadata::Orientation};
use incular_config::{Locale, TextDirection};
use incular_core::{IdGenerator, Size};
use lru::LruCache;

static NEXT_IMAGE_ID: IdGenerator = IdGenerator::new();
static LIVE_IMAGES: AtomicU64 = AtomicU64::new(0);
static LIVE_IMAGE_BYTES: AtomicU64 = AtomicU64::new(0);

fn next_image_id() -> ImageId {
    ImageId(NEXT_IMAGE_ID.next())
}

fn fmt_provider_scale(scale: f64, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let magnitude = scale.abs();
    // A binary64 number can lie exactly on a half-tenth at .25 or .75.
    // Rust rounds ties to even; Dart rounds them away from zero. At .75
    // both choose .8, so only fix .25 without double-rounding neighboring values.
    if magnitude.fract() == 0.25 {
        let sign = if scale.is_sign_negative() { "-" } else { "" };
        write!(f, "{sign}{:.0}.3", magnitude.trunc())
    } else if magnitude >= 1e21 && magnitude.is_finite() {
        let scientific = format!("{scale:e}");
        let (mantissa, exponent) = scientific.split_once('e').expect("scientific notation");
        write!(f, "{mantissa}e+{exponent}")
    } else if scale.is_finite() {
        write!(f, "{:.1}", if scale == 0.0 { 0.0 } else { scale })
    } else {
        f.write_str(if scale.is_nan() {
            "NaN"
        } else if scale.is_sign_negative() {
            "-Infinity"
        } else {
            "Infinity"
        })
    }
}

struct ProviderScale(f64);

impl fmt::Display for ProviderScale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_provider_scale(self.0, f)
    }
}

fn finite_positive_or_one(value: f64) -> f64 {
    if value.is_finite() && value > 0. {
        value
    } else {
        1.0
    }
}

/// Configuration used when resolving an image provider.
///
/// This is an immutable description of the target widget environment. The
/// provider may use it to choose a density variant, while the default
/// [`ImageProvider::load_with`] implementation preserves existing providers
/// that only have one source asset.
#[derive(Clone, Debug, PartialEq, SmartDefault)]
pub struct ImageConfiguration {
    pub size: Option<Size>,
    #[default(1.0)]
    pub device_pixel_ratio: f64,
    /// Whether the target density participates in variant selection.
    #[default(true)]
    pub has_device_pixel_ratio: bool,
    pub bundle: Option<ImageAssetBundle>,
    pub text_direction: Option<TextDirection>,
    pub locale: Option<Locale>,
}

impl fmt::Display for ImageConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut fields = Vec::new();
        if let Some(bundle) = &self.bundle {
            fields.push(format!("bundle: {bundle:?}"));
        }
        if let Some(scale) = self.target_device_pixel_ratio() {
            fields.push(format!("devicePixelRatio: {scale:.1}"));
        }
        if let Some(locale) = &self.locale {
            fields.push(format!(
                "locale: {}",
                locale.id.to_string().replace('-', "_")
            ));
        }
        if let Some(direction) = self.text_direction {
            let direction = match direction {
                TextDirection::Ltr => "ltr",
                TextDirection::Rtl => "rtl",
            };
            fields.push(format!("textDirection: TextDirection.{direction}"));
        }
        if let Some(size) = self.size {
            fields.push(format!("size: Size({:.1}, {:.1})", size.width, size.height));
        }
        write!(formatter, "ImageConfiguration({})", fields.join(", "))
    }
}

impl ImageConfiguration {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Flutter's empty configuration: no bundle, size or target density.
    #[must_use]
    pub fn empty() -> Self {
        Self::new().without_device_pixel_ratio()
    }

    #[must_use]
    pub fn without_device_pixel_ratio(mut self) -> Self {
        self.has_device_pixel_ratio = false;
        self
    }

    #[must_use]
    pub fn target_device_pixel_ratio(&self) -> Option<f64> {
        self.has_device_pixel_ratio
            .then(|| finite_positive_or_one(self.device_pixel_ratio))
    }

    #[must_use]
    pub fn bundle(mut self, bundle: Arc<dyn incular_assets::AssetBundle>) -> Self {
        self.bundle = Some(ImageAssetBundle::new(bundle));
        self
    }

    #[must_use]
    pub fn size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }

    #[must_use]
    pub fn device_pixel_ratio(mut self, ratio: f64) -> Self {
        self.device_pixel_ratio = finite_positive_or_one(ratio);
        self.has_device_pixel_ratio = true;
        self
    }

    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    #[must_use]
    pub fn locale(mut self, locale: Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.device_pixel_ratio = finite_positive_or_one(self.device_pixel_ratio);
        self.size = self.size.map(|size| {
            Size::new(
                finite_non_negative(size.width),
                finite_non_negative(size.height),
            )
        });
        self
    }
}

/// Stable renderer-neutral identity for an immutable raster image resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageId(pub u64);

/// Origin metadata for a decoded image. It is diagnostic only and does not
/// affect image equality or renderer cache keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageSource {
    Embedded,
    Memory,
    FileSystem(PathBuf),
    Asset(String),
    Network(String),
    Generated,
}

/// The one-shot outcome of asynchronous image loading. The callback may
/// run on the originating thread or a worker.
pub type ImageLoadCallback = Box<dyn FnOnce(Result<ImageHandle, ImageError>) + Send>;

type DecodeImageBytes = dyn Fn(&[u8]) -> Result<ImageHandle, ImageError> + Send + Sync;

/// An explicitly scoped decoder for encoded image bytes. The default uses
/// Incular's checked native decoder; custom decoders do not replace it in
/// other applications or caches.
#[derive(Clone, Default)]
pub struct EncodedImageDecoder(Option<Arc<DecodeImageBytes>>);

impl EncodedImageDecoder {
    #[must_use]
    pub fn new(
        decode: impl Fn(&[u8]) -> Result<ImageHandle, ImageError> + Send + Sync + 'static,
    ) -> Self {
        Self(Some(Arc::new(decode)))
    }

    /// Decodes one image without consulting or mutating a cache.
    pub fn decode_image_from_list(&self, bytes: &[u8]) -> Result<ImageHandle, ImageError> {
        self.decode_with_source(bytes, ImageSource::Memory)
    }

    fn decode_with_source(
        &self,
        bytes: &[u8],
        source: ImageSource,
    ) -> Result<ImageHandle, ImageError> {
        match &self.0 {
            Some(decode) => decode(bytes),
            None => ImageHandle::decode(bytes, source),
        }
    }
}

/// Decodes one image with Incular's default encoded-image decoder.
pub fn decode_image_from_list(bytes: &[u8]) -> Result<ImageHandle, ImageError> {
    EncodedImageDecoder::default().decode_image_from_list(bytes)
}

/// A Rust-native image provider. Providers are cheap descriptions;
/// constructing one does not read or decode the image. Consumers load or
/// resolve it explicitly, reusing a cache where the provider supports it.
pub trait ImageProvider: Clone + fmt::Debug + PartialEq + Eq {
    fn load(&self) -> Result<ImageHandle, ImageError>;

    /// Supplies equality-compatible data for hashing an erased provider.
    /// Providers with opaque equality can keep the default type-only hash.
    /// Equal values of this provider type must write the same hash data.
    fn hash_identity(&self, _state: &mut impl std::hash::Hasher) {}

    /// Whether two environment configurations select the same source key.
    /// Override this when resolution ignores some fields. An image widget
    /// can then keep the same stream instead of reacquiring the source.
    /// The default preserves provider behavior for all environment fields.
    /// The relation must be stable and symmetric for equal providers.
    fn configuration_key_eq(
        &self,
        first: &ImageConfiguration,
        second: &ImageConfiguration,
    ) -> bool {
        first == second
    }

    /// Resolves this provider for a target environment. Providers with
    /// density- or locale-specific sources can override this; the common
    /// single-source case remains a zero-cost compatibility default.
    fn load_with(&self, _configuration: &ImageConfiguration) -> Result<ImageHandle, ImageError> {
        self.load()
    }

    /// Returns shared pending or decoded work without loading a cold source.
    /// Scroll-aware widgets use this even when deferred loading is active.
    fn resolve_cached(
        &self,
        _configuration: &ImageConfiguration,
        _resize: Option<ImageResizeOptions>,
    ) -> Option<ImageStream> {
        None
    }

    /// Refreshes the cache for a frame already decoded for this provider
    /// and configuration. This must not perform I/O or replace other work
    /// already serving the same key. Providers without a cache do nothing.
    fn retain_resolved_frame(&self, _configuration: &ImageConfiguration, _image: &ImageHandle) {}

    /// Loads a resized frame immediately. Built-in asset providers use
    /// the selected asset and effective resize parameters as a cache key.
    fn load_resized(
        &self,
        configuration: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> Result<ImageHandle, ImageError> {
        options.resize(self.load_with(configuration)?, configuration)
    }

    /// Resolves a resized stream, preserving any underlying delayed
    /// delivery. Custom providers may override for native decoder scaling.
    fn resolve_resized(
        &self,
        configuration: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> ImageStream {
        let options = options.physical(configuration);
        self.resolve(configuration)
            .map_image(move |frame| options.resize(frame, &ImageConfiguration::empty()))
    }

    /// Flutter `ImageProvider.resolve`: the loading state of this provider
    /// for `configuration`. The default loads synchronously through
    /// [`Self::load_with`] and returns a completed stream. A provider that
    /// loads asynchronously returns [`ImageStream::loading`] and completes
    /// the stream from a UI-thread callback when its work finishes.
    fn resolve(&self, configuration: &ImageConfiguration) -> ImageStream {
        ImageStream::from_result(self.load_with(configuration))
    }
}

type MemoryVariants = DecodedLru<(Arc<[u8]>, Option<ImageResizeOptions>)>;

thread_local! {
    static MEMORY_PROVIDER_CACHE: OnceCell<RefCell<MemoryVariants>> = const { OnceCell::new() };
}

fn with_memory_provider_cache<T>(access: impl FnOnce(&mut MemoryVariants) -> T) -> T {
    MEMORY_PROVIDER_CACHE.with(|slot| {
        let cache =
            slot.get_or_init(|| RefCell::new(MemoryVariants::new(ImageCacheLimits::default())));
        access(&mut cache.borrow_mut())
    })
}

/// Releases retained in-memory provider images on this UI thread. Existing
/// stream and rendering handles remain valid.
pub fn clear_shared_memory_image_cache() {
    MEMORY_PROVIDER_CACHE.with(|slot| {
        if let Some(cache) = slot.get() {
            cache.borrow_mut().clear();
        }
    });
}

/// Loads an image from encoded in-memory bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MemoryImage {
    bytes: Arc<[u8]>,
    scale_bits: u64,
}

impl fmt::Display for MemoryImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MemoryImage(Uint8List#{:05x}, scale: {})",
            self.byte_identity_label(),
            ProviderScale(self.image_scale()),
        )
    }
}

impl MemoryImage {
    #[must_use]
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> Self {
        Self {
            bytes: bytes.into(),
            scale_bits: 1.0_f64.to_bits(),
        }
    }

    #[must_use]
    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    /// Source pixels per logical pixel. Changing scale does not decode twice.
    #[must_use]
    pub fn scale(mut self, scale: f64) -> Self {
        self.scale_bits = finite_positive_or_one(scale).to_bits();
        self
    }

    #[must_use]
    pub const fn image_scale(&self) -> f64 {
        f64::from_bits(self.scale_bits)
    }

    /// Resolves through an explicitly supplied decoded-image cache without
    /// changing the shared provider cache.
    #[must_use]
    pub fn resolve_in_cache(&self, cache: &mut ImageCache) -> ImageStream {
        ImageStream::from_result(
            cache
                .load_with_key(&self.bytes, || self.bytes.clone())
                .map(|image| image.with_scale(self.image_scale())),
        )
        .with_debug_label(self.source_label())
    }

    // Density is metadata on the returned handle, not a pixel cache key.
    fn publish(
        &self,
        result: Result<ImageHandle, ImageError>,
        resize: Option<ImageResizeOptions>,
    ) -> ImageStream {
        ImageStream::from_result(result.map(|image| {
            with_memory_provider_cache(|cache| {
                cache.admit(
                    self.bytes.len(),
                    || (self.bytes.clone(), resize),
                    image.clone(),
                );
            });
            image.with_scale(self.image_scale())
        }))
        .with_debug_label(self.source_label())
    }

    fn source_label(&self) -> String {
        format!("MemoryImage(Uint8List#{:05x})", self.byte_identity_label())
    }

    fn byte_identity_label(&self) -> u64 {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        BuildHasherDefault::<DefaultHasher>::default()
            .hash_one(Arc::as_ptr(&self.bytes).cast::<u8>())
            & 0xfffff
    }

    /// Drops this image from the current UI thread's shared provider cache.
    pub fn evict(&self) -> bool {
        MEMORY_PROVIDER_CACHE.with(|slot| {
            let Some(cache) = slot.get() else {
                return false;
            };
            let mut cache = cache.borrow_mut();
            let before = cache.images.len();
            let DecodedLru {
                images,
                resident_bytes,
                ..
            } = &mut *cache;
            images.retain(|(bytes, _), (_, charge)| {
                if *bytes != self.bytes {
                    return true;
                }
                *resident_bytes -= *charge;
                false
            });
            images.len() != before
        })
    }

    /// Drops this image from just the supplied cache. Other caches and
    /// already delivered image handles are unaffected.
    pub fn evict_from(&self, cache: &mut ImageCache) -> bool {
        cache.evict_bytes(&self.bytes)
    }
}

impl ImageProvider for MemoryImage {
    fn configuration_key_eq(&self, _: &ImageConfiguration, _: &ImageConfiguration) -> bool {
        true
    }

    fn hash_identity(&self, state: &mut impl std::hash::Hasher) {
        std::hash::Hash::hash(self, state);
    }

    fn load(&self) -> Result<ImageHandle, ImageError> {
        ImageHandle::from_bytes(&*self.bytes).map(|image| image.with_scale(self.image_scale()))
    }

    fn load_resized(
        &self,
        config: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> Result<ImageHandle, ImageError> {
        ImageHandle::decode_variant(
            &self.bytes,
            ImageSource::Memory,
            Some(options.physical(config)),
        )
        .map(|image| image.with_scale(self.image_scale()))
    }

    fn resolve_resized(
        &self,
        config: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> ImageStream {
        let options = options.physical(config);
        if let Some(stream) = self.resolve_cached(config, Some(options)) {
            return stream;
        }
        // A warm full-size source already has the exact pixels needed for
        // ordinary filtering. JPEG's reduced IDCT deliberately differs.
        if let Some(raw) = self.resolve_cached(config, None)
            && let ImageLoadState::Ready(image) = raw.state()
        {
            if let Some(result) = thumbnail::jpeg(&self.bytes, &ImageSource::Memory, options) {
                return self.publish(result, Some(options));
            }
            let result = options.resize(image.clone(), &ImageConfiguration::empty());
            if result
                .as_ref()
                .is_ok_and(|resized| resized.id() == image.id())
            {
                return raw;
            }
            return self.publish(result, Some(options));
        }
        self.publish(
            ImageHandle::decode_variant(&self.bytes, ImageSource::Memory, Some(options)),
            Some(options),
        )
    }

    fn resolve(&self, config: &ImageConfiguration) -> ImageStream {
        self.resolve_cached(config, None)
            .unwrap_or_else(|| self.publish(ImageHandle::from_bytes(&self.bytes), None))
    }

    fn resolve_cached(
        &self,
        config: &ImageConfiguration,
        resize: Option<ImageResizeOptions>,
    ) -> Option<ImageStream> {
        MEMORY_PROVIDER_CACHE.with(|slot| {
            let key = (
                self.bytes.clone(),
                resize.map(|options| options.physical(config)),
            );
            let mut store = slot.get()?.borrow_mut();
            let image = store.images.get(&key)?.0.clone();
            store.hits += 1;
            Some(
                ImageStream::ready(image.with_scale(self.image_scale()))
                    .with_debug_label(self.source_label()),
            )
        })
    }
}

/// Loads an image from a filesystem path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileImage {
    path: PathBuf,
    scale_bits: u64,
}

impl FileImage {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            scale_bits: 1.0_f64.to_bits(),
        }
    }

    /// Source pixels per logical pixel.
    #[must_use]
    pub fn scale(mut self, scale: f64) -> Self {
        self.scale_bits = finite_positive_or_one(scale).to_bits();
        self
    }

    #[must_use]
    pub const fn image_scale(&self) -> f64 {
        f64::from_bits(self.scale_bits)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reports the pending, retained and active-listener state of this
    /// path and scale in the current host's image cache.
    #[must_use]
    pub fn cache_status(&self) -> BundleImageCacheStatus {
        shared_bundle_image_cache().file_status(self)
    }

    /// Evicts the cached path and scale so the next resolve can reread it.
    pub fn evict(&self) -> bool {
        shared_bundle_image_cache().evict_file(self)
    }

    /// Reads this file and decodes its buffer using a caller-supplied decoder,
    /// without reading or populating the shared provider cache. An empty file
    /// invalidates its cached key and fails before invoking the decoder.
    /// The file's scale and diagnostic label are applied to the result;
    /// custom decoders retain their image identity.
    ///
    /// A hosted provider starts work on the file worker and delivers the result
    /// on the UI scheduler. Without a host, resolution is synchronous.
    #[must_use]
    pub fn resolve_with_decoder(&self, decoder: EncodedImageDecoder) -> ImageStream {
        let file = self.clone();
        let (send, receive) = futures_channel::oneshot::channel();
        FileImageWorker::submit(
            move || {
                let bytes = read_nonempty_image_file(&file.path)?;
                let scale = file.image_scale();
                decoder
                    .decode_with_source(&bytes, ImageSource::FileSystem(file.path))
                    .map(|image| image.with_scale(scale))
            },
            Box::new(move |result| {
                let _ = send.send(result);
            }),
        );
        let file = self.clone();
        ImageStream::from_load_receiver_with_failure(
            receive,
            Some(Box::new(move |error| {
                if matches!(error, ImageError::EmptyFile { path } if path == file.path()) {
                    file.evict();
                }
            })),
        )
        .with_debug_label(self.path.to_string_lossy().into_owned())
    }

    fn load_variant(&self, resize: Option<ImageResizeOptions>) -> Result<ImageHandle, ImageError> {
        ImageHandle::file_variant(&self.path, resize)
            .map(|image| image.with_scale(self.image_scale()))
            .map_err(|error| match error {
                ImageError::Decode(reason) => {
                    ImageError::Decode(format!("Invalid image data: {reason}"))
                }
                other => other,
            })
    }

    fn resolve_with_size(&self, resize: Option<ImageResizeOptions>) -> ImageStream {
        let stream = if FileImageWorker::available() {
            shared_bundle_image_cache().resolve_file(self, resize)
        } else {
            // Preserve the immediacy of the explicit headless provider.
            ImageStream::from_result(self.load_variant(resize))
        };
        stream.with_debug_label(self.path.to_string_lossy().into_owned())
    }
}

impl ImageProvider for FileImage {
    fn configuration_key_eq(&self, _: &ImageConfiguration, _: &ImageConfiguration) -> bool {
        true
    }

    fn hash_identity(&self, state: &mut impl std::hash::Hasher) {
        std::hash::Hash::hash(self, state);
    }

    fn load(&self) -> Result<ImageHandle, ImageError> {
        self.load_variant(None)
    }

    fn load_resized(
        &self,
        config: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> Result<ImageHandle, ImageError> {
        self.load_variant(Some(options.physical(config)))
    }

    fn resolve(&self, _configuration: &ImageConfiguration) -> ImageStream {
        self.resolve_with_size(None)
    }

    fn resolve_cached(
        &self,
        configuration: &ImageConfiguration,
        resize: Option<ImageResizeOptions>,
    ) -> Option<ImageStream> {
        shared_bundle_image_cache()
            .resolve_cached_file(self, resize.map(|options| options.physical(configuration)))
            .map(|stream| stream.with_debug_label(self.path.to_string_lossy().into_owned()))
    }

    fn resolve_resized(
        &self,
        configuration: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> ImageStream {
        self.resolve_with_size(Some(options.physical(configuration)))
    }
}

/// Decoded 8-bit sRGB source pixels in straight-alpha RGBA order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedImage {
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
}
impl DecodedImage {
    pub fn from_rgba8(
        width: u32,
        height: u32,
        pixels: impl Into<Arc<[u8]>>,
    ) -> Result<Self, ImageError> {
        let pixels = pixels.into();
        let expected = width
            .checked_mul(height)
            .and_then(|value| value.checked_mul(4))
            .ok_or(ImageError::InvalidDimensions)? as usize;
        if pixels.len() != expected {
            return Err(ImageError::InvalidRgbaLength {
                expected,
                actual: pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }
    #[must_use]
    pub fn pixels(&self) -> &Arc<[u8]> {
        &self.pixels
    }
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.pixels.len()
    }
}

/// Practical CPU decode-policy bound on image dimensions, each side. Images
/// wider or taller are rejected by [`ImageError::DecodeTooLarge`] before any
/// pixel buffer is requested. This is a policy choice, not a device query:
/// it sits at the top end of common GPU texture limits so accepted images
/// stay sampleable in practice, but it promises nothing about any single
/// device's capabilities.
pub const MAX_DECODE_IMAGE_DIMENSION: u32 = 16_384;

/// Practical CPU decode-policy bound on RGBA8 output bytes per decode
/// (256 MiB, e.g. an 8192 x 8192 image). Checked with overflow-safe
/// arithmetic against both the container header dimensions and the actual
/// decoded dimensions, so the conversion to RGBA8 — which can expand
/// sub-byte and luminance sources up to fourfold — is covered by the same
/// bound.
///
/// This bounds the conversion output only, not peak memory. During a decode
/// the native decoded storage (bounded separately by the allocation
/// reservation below), the RGBA8 conversion output (bounded here), and
/// decoder-internal scratch (best-effort cooperation only) can coexist.
/// Native RGBA8 decodes directly into shared storage, and native RGB8 widens
/// into it from its native buffer. Other formats can also hold the
/// conversion output during the final copy into that storage.
pub const MAX_DECODE_OUTPUT_BYTES: u64 = 256 * 1024 * 1024;

/// Image loading and decoding failure.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImageError {
    /// An application-defined provider failure. The message is delivered
    /// unchanged to a widget's error builder or framework reporter.
    #[error("{0}")]
    Provider(String),
    #[error("image I/O error: {0}")]
    Io(String),
    #[error(transparent)]
    Asset(#[from] incular_assets::AssetError),
    /// The source was readable but did not contain any bytes. This is
    /// distinct from invalid image data and may succeed after a writer fills it.
    #[error("{path} is empty and cannot be loaded as an image.")]
    EmptyFile { path: PathBuf },
    #[error("HTTP request failed, statusCode: {status}, {uri}")]
    NetworkStatus { status: u16, uri: String },
    #[error("NetworkImage is an empty file: {uri}")]
    EmptyNetworkImage { uri: String },
    #[error("network image response exceeds its {limit}-byte encoded body limit")]
    NetworkBodyTooLarge { limit: u64 },
    /// The picture has more pixels than its loader's
    /// [`max_decoded_bytes`](NetworkImageOptions::max_decoded_bytes) allows.
    /// Nothing of it was decoded.
    #[error("{uri} would take {bytes} bytes decoded, more than the {limit} its loader allows")]
    NetworkImageTooLarge { uri: String, bytes: u64, limit: u64 },
    #[error("could not reserve {bytes} bytes for the network image response")]
    NetworkBodyAllocation { bytes: u64 },
    #[error("image decode error: {0}")]
    Decode(String),
    #[error("invalid image dimensions")]
    InvalidDimensions,
    #[error("invalid RGBA8 byte length: expected {expected}, got {actual}")]
    InvalidRgbaLength { expected: usize, actual: usize },
    /// Rejected by the bounded decode policy ([`MAX_DECODE_IMAGE_DIMENSION`],
    /// [`MAX_DECODE_OUTPUT_BYTES`]) before the output pixel buffer is
    /// requested. `width`/`height` are the offending dimensions: the
    /// container header dimensions when the header parsed, the actual
    /// decoded dimensions when a decoder-internal allocation check fired
    /// first, and zero when the header itself was limit-rejected before
    /// dimensions were reportable through any decoder API. Nothing is
    /// admitted to any cache on this path, so a rejection never evicts the
    /// working set.
    #[error(
        "image {width}x{height} exceeds the decode policy ({}px per side, {} output bytes)",
        MAX_DECODE_IMAGE_DIMENSION,
        MAX_DECODE_OUTPUT_BYTES
    )]
    DecodeTooLarge { width: u32, height: u32 },
}

/// Cheap `Send + Sync` strong handle. Cloning never reads or copies pixels.
#[derive(Clone)]
pub struct ImageHandle(Arc<ImageResource>, f64);
#[derive(Debug)]
struct ImageResource {
    id: ImageId,
    source: ImageSource,
    image: DecodedImage,
    #[cfg(debug_assertions)]
    _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}
impl Drop for ImageResource {
    fn drop(&mut self) {
        LIVE_IMAGES.fetch_sub(1, Ordering::Relaxed);
        LIVE_IMAGE_BYTES.fetch_sub(self.image.byte_len() as u64, Ordering::Relaxed);
    }
}

/// Decoded images alive in this process, for memory diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveImageStats {
    /// Images with at least one [`ImageHandle`] still alive.
    pub images: u64,
    /// Their decoded RGBA8 pixel bytes on the process heap. These stay
    /// resident for as long as a handle exists, whether or not the image is
    /// on screen or already uploaded to the GPU.
    pub pixel_bytes: u64,
}

/// Decoded images currently kept alive by handles anywhere in the process:
/// application caches, widgets and renderer queues alike.
#[must_use]
pub fn live_image_stats() -> LiveImageStats {
    LiveImageStats {
        images: LIVE_IMAGES.load(Ordering::Relaxed),
        pixel_bytes: LIVE_IMAGE_BYTES.load(Ordering::Relaxed),
    }
}
fn read_nonempty_image_file(path: &Path) -> Result<Vec<u8>, ImageError> {
    let bytes = std::fs::read(path).map_err(|error| ImageError::Io(error.to_string()))?;
    if bytes.is_empty() {
        return Err(ImageError::EmptyFile {
            path: path.to_owned(),
        });
    }
    Ok(bytes)
}

impl ImageHandle {
    pub fn from_bytes(bytes: impl AsRef<[u8]>) -> Result<Self, ImageError> {
        Self::decode(bytes.as_ref(), ImageSource::Memory)
    }
    pub fn embedded(bytes: impl AsRef<[u8]>) -> Result<Self, ImageError> {
        Self::decode(bytes.as_ref(), ImageSource::Embedded)
    }
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, ImageError> {
        Self::file_variant(path.as_ref(), None)
    }

    fn file_variant(path: &Path, resize: Option<ImageResizeOptions>) -> Result<Self, ImageError> {
        let bytes = read_nonempty_image_file(path)?;
        Self::decode_variant(&bytes, ImageSource::FileSystem(path.to_owned()), resize)
    }
    pub fn from_rgba8(
        width: u32,
        height: u32,
        pixels: impl Into<Arc<[u8]>>,
    ) -> Result<Self, ImageError> {
        Self::ready(
            ImageSource::Generated,
            DecodedImage::from_rgba8(width, height, pixels)?,
        )
    }
    /// Decoder limits expressing the [`MAX_DECODE_IMAGE_DIMENSION`] /
    /// [`MAX_DECODE_OUTPUT_BYTES`] policy through the decoder's own
    /// facilities: strict per-side dimensions plus a native-allocation
    /// budget. Strict dimensions fail fast at header-construction time on
    /// decoders that read them eagerly (PNG); the explicit gate below covers
    /// every format unconditionally. The RGBA dimension gate alone does not
    /// establish the native output bound — a 16-bit source can need twice
    /// the RGBA8 bytes natively — so the reservation in [`Self::decode`]
    /// checks `total_bytes()` separately. `max_alloc` cooperation is
    /// best-effort per decoder and is not presented as a strict bound.
    /// Known decoder-internal gaps this policy does not close: PNG internal
    /// buffers are not constrainable after construction, and header parsing
    /// itself (chunk buffers, text/metadata) draws on `max_alloc`
    /// cooperation rather than on the dimension gate.
    fn decode_policy_limits() -> image::Limits {
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_DECODE_IMAGE_DIMENSION);
        limits.max_image_height = Some(MAX_DECODE_IMAGE_DIMENSION);
        limits.max_alloc = Some(MAX_DECODE_OUTPUT_BYTES);
        limits
    }

    /// Rejects dimensions outside the decode policy with the offending size
    /// attached: the checked RGBA output size. A passing result means the
    /// conversion output fits the policy; it says nothing about native
    /// storage, which the separate `total_bytes()` reservation covers.
    /// Decoder construction (`into_decoder`) already enforces the strict
    /// dimensions for every cooperating format, so the dimension half of
    /// this gate is a backstop; the output-bytes half is live wherever
    /// construction succeeds.
    fn check_decode_policy(width: u32, height: u32) -> Result<(), ImageError> {
        let fits_dimensions =
            width <= MAX_DECODE_IMAGE_DIMENSION && height <= MAX_DECODE_IMAGE_DIMENSION;
        let fits_bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .is_some_and(|bytes| bytes <= MAX_DECODE_OUTPUT_BYTES);
        if fits_dimensions && fits_bytes {
            Ok(())
        } else {
            Err(ImageError::DecodeTooLarge { width, height })
        }
    }

    /// Maps a full-decode failure, preserving decoder limit rejections as
    /// [`ImageError::DecodeTooLarge`] with the known dimensions instead of
    /// folding them into an opaque decode string.
    fn map_decode_error(error: image::ImageError, width: u32, height: u32) -> ImageError {
        match error {
            image::ImageError::Limits(_) => ImageError::DecodeTooLarge { width, height },
            other => ImageError::Decode(other.to_string()),
        }
    }

    fn from_rgb(
        source: ImageSource,
        width: u32,
        height: u32,
        rgb: Vec<u8>,
    ) -> Result<Self, ImageError> {
        Self::from_native(source, width, height, rgb, |[r, g, b]| [r, g, b, u8::MAX])
    }

    /// Widens pixels of `N` bytes each to RGBA in the storage they are
    /// published in.
    fn from_native<const N: usize>(
        source: ImageSource,
        width: u32,
        height: u32,
        native: Vec<u8>,
        widen: impl Fn([u8; N]) -> [u8; 4],
    ) -> Result<Self, ImageError> {
        let rgba_len = (native.len() / N)
            .checked_mul(4)
            .ok_or(ImageError::DecodeTooLarge { width, height })?;
        let mut pixels: Arc<[u8]> = std::iter::repeat_n(0, rgba_len).collect();
        for (out, &pixel) in Arc::get_mut(&mut pixels)
            .expect("new pixel buffer is unique")
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(native.as_chunks::<N>().0)
        {
            *out = widen(pixel);
        }
        drop(native);
        Self::ready(source, DecodedImage::from_rgba8(width, height, pixels)?)
    }

    fn decode(bytes: &[u8], source: ImageSource) -> Result<Self, ImageError> {
        Self::decode_native(bytes, source, None)
    }

    fn decode_native(
        bytes: &[u8],
        source: ImageSource,
        resize: Option<ImageResizeOptions>,
    ) -> Result<Self, ImageError> {
        // One bounded decoder for the whole decode. Finite policy limits
        // apply from the first construction: dimensions are read from that
        // same instance, the RGBA output gate runs on them, and the pixel
        // decode runs through the instance. `load_from_memory` cannot
        // express this — it decodes under the decoder defaults with no
        // strict dimensions — so the reader is configured directly instead.
        // Limit rejections are preserved with the known dimensions; nothing
        // is ever retried under weaker settings.
        let mut reader = image::ImageReader::new(EncodedReader::new(bytes))
            .with_guessed_format()
            .map_err(|error| ImageError::Decode(error.to_string()))?;
        reader.limits(Self::decode_policy_limits());
        let mut decoder = reader.into_decoder().map_err(|error| match error {
            // The limit fired during header construction, before dimensions
            // were available through any decoder API.
            image::ImageError::Limits(_) => ImageError::DecodeTooLarge {
                width: 0,
                height: 0,
            },
            other => ImageError::Decode(other.to_string()),
        })?;
        let (width, height) = decoder.dimensions();
        Self::check_decode_policy(width, height)?;
        // Reserve the native output against the policy before the pixel
        // buffer exists. The decoder already carries the same limits for
        // its internal allocations; this covers the output buffer itself.
        let mut output_budget = Self::decode_policy_limits();
        let native_bytes = decoder.total_bytes();
        output_budget
            .reserve(native_bytes)
            .map_err(|_| ImageError::DecodeTooLarge { width, height })?;
        // Phones store photos as the sensor lies and say in the EXIF data how
        // to turn them. A file with a damaged note is shown as it is.
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        if orientation != Orientation::NoTransforms {
            let mut upright = image::DynamicImage::from_decoder(decoder)
                .map_err(|error| Self::map_decode_error(error, width, height))?;
            upright.apply_orientation(orientation);
            Self::check_decode_policy(upright.width(), upright.height())?;
            let (width, height) = (upright.width(), upright.height());
            let pixels = Arc::<[u8]>::from(upright.into_rgba8().into_raw());
            let image = Self::ready(source, DecodedImage::from_rgba8(width, height, pixels)?)?;
            return match resize {
                Some(options) => options.resize(image, &ImageConfiguration::empty()),
                None => Ok(image),
            };
        }
        // Some codecs (including WebP and progressive JPEG) require
        // full native scratch. Sample it directly, without first widening
        // every RGB/gray pixel into a second, full-size RGBA allocation.
        if let Some(options) = resize
            && let Some(target) = thumbnail::reduced_target((width, height), options)
            && matches!(
                decoder.color_type(),
                image::ColorType::Rgb8 | image::ColorType::L8 | image::ColorType::La8
            )
        {
            let channels = usize::from(decoder.color_type().bytes_per_pixel());
            let mut pixels = vec![0; native_bytes as usize];
            decoder
                .read_image(&mut pixels)
                .map_err(|error| Self::map_decode_error(error, width, height))?;
            return Self::ready(
                source,
                thumbnail::sample_native(&pixels, (width, height), target, channels)?,
            );
        }
        let image = Self::decode_full(decoder, source)?;
        match resize {
            Some(options) => options.resize(image, &ImageConfiguration::empty()),
            None => Ok(image),
        }
    }

    fn decode_full(decoder: impl ImageDecoder, source: ImageSource) -> Result<Self, ImageError> {
        let (width, height) = decoder.dimensions();
        let native_bytes = decoder.total_bytes();
        if decoder.color_type() == image::ColorType::Rgba8 {
            // read_image fills exactly total_bytes() in the decoder's native
            // format. For RGBA8 that is already the published pixel layout.
            let len = usize::try_from(native_bytes)
                .map_err(|_| ImageError::DecodeTooLarge { width, height })?;
            let mut pixels: Arc<[u8]> = std::iter::repeat_n(0, len).collect();
            decoder
                .read_image(Arc::get_mut(&mut pixels).expect("new pixel buffer is unique"))
                .map_err(|error| Self::map_decode_error(error, width, height))?;
            return Self::ready(source, DecodedImage::from_rgba8(width, height, pixels)?);
        }
        let color_type = decoder.color_type();
        if matches!(
            color_type,
            image::ColorType::Rgb8 | image::ColorType::L8 | image::ColorType::La8
        ) {
            // JPEG photos, opaque PNGs and grayscale images. Widen the native
            // rows straight into shared storage instead of through an
            // intermediate RGBA buffer that is then copied again.
            let len = usize::try_from(native_bytes)
                .map_err(|_| ImageError::DecodeTooLarge { width, height })?;
            let mut native = vec![0; len];
            decoder
                .read_image(&mut native)
                .map_err(|error| Self::map_decode_error(error, width, height))?;
            return match color_type {
                image::ColorType::L8 => {
                    Self::from_native(source, width, height, native, |[l]| [l, l, l, u8::MAX])
                }
                image::ColorType::La8 => {
                    Self::from_native(source, width, height, native, |[l, a]| [l, l, l, a])
                }
                _ => Self::from_rgb(source, width, height, native),
            };
        }
        let decoded = image::DynamicImage::from_decoder(decoder)
            .map_err(|error| Self::map_decode_error(error, width, height))?;
        // Header and actual dimensions travel separately through decoders;
        // re-gate the actual size before converting so the RGBA8 output is
        // covered by checked arithmetic rather than by assumption.
        Self::check_decode_policy(decoded.width(), decoded.height())?;
        let (actual_width, actual_height) = (decoded.width(), decoded.height());
        Self::ready(
            source,
            DecodedImage::from_rgba8(
                actual_width,
                actual_height,
                Arc::<[u8]>::from(decoded.into_rgba8().into_raw()),
            )?,
        )
    }
    fn ready(source: ImageSource, image: DecodedImage) -> Result<Self, ImageError> {
        if image.width == 0 || image.height == 0 {
            return Err(ImageError::InvalidDimensions);
        }
        LIVE_IMAGES.fetch_add(1, Ordering::Relaxed);
        LIVE_IMAGE_BYTES.fetch_add(image.byte_len() as u64, Ordering::Relaxed);
        Ok(Self(
            Arc::new(ImageResource {
                id: next_image_id(),
                source,
                image,
                #[cfg(debug_assertions)]
                _allocation: incular_core::memory::allocations::ObjectLifetime::new_if_observed(
                    "ui", "Image",
                ),
            }),
            1.0,
        ))
    }
    #[must_use]
    pub fn id(&self) -> ImageId {
        self.0.id
    }
    #[must_use]
    pub fn source(&self) -> &ImageSource {
        &self.0.source
    }
    /// Encoded source pixels per logical image pixel.
    #[must_use]
    pub fn scale(&self) -> f64 {
        self.1
    }

    /// Changes logical density without modifying or reallocating decoded pixels.
    #[must_use]
    pub fn with_scale(mut self, scale: f64) -> Self {
        self.set_decoded_scale(scale);
        self
    }

    fn set_decoded_scale(&mut self, scale: f64) {
        self.1 = finite_positive_or_one(scale);
    }

    /// Decoded RGBA8 pixel bytes, independent of the image's logical scale.
    /// Does not count encoded input, allocator overhead, or GPU copies.
    #[must_use]
    pub fn size_bytes(&self) -> usize {
        self.0.image.byte_len()
    }

    #[must_use]
    pub fn decoded(&self) -> &DecodedImage {
        &self.0.image
    }
    /// A non-owning reference that tells when every handle to this image is
    /// gone. GPU caches keep one to release a texture as soon as no handle
    /// can draw its image again (each decode has its own [`ImageId`]).
    #[must_use]
    pub fn downgrade(&self) -> WeakImageHandle {
        WeakImageHandle(Arc::downgrade(&self.0), self.1)
    }
}

/// Non-owning reference to an [`ImageHandle`]'s pixels: it never keeps them
/// alive. See [`ImageHandle::downgrade`].
#[derive(Clone, Debug)]
pub struct WeakImageHandle(std::sync::Weak<ImageResource>, f64);
impl WeakImageHandle {
    /// Whether every [`ImageHandle`] to the image has been dropped.
    #[must_use]
    pub fn is_dropped(&self) -> bool {
        self.strong_handle_count() == 0
    }

    /// Number of owning handles to the currently decoded pixels, without
    /// creating an owner. Useful to distinguish releasing a painter's
    /// resource from the eventual retirement of all retained frames.
    #[must_use]
    pub fn strong_handle_count(&self) -> usize {
        self.0.strong_count()
    }

    /// A strong handle, while any other handle still exists.
    #[must_use]
    pub fn upgrade(&self) -> Option<ImageHandle> {
        self.0
            .upgrade()
            .map(|resource| ImageHandle(resource, self.1))
    }
}
impl fmt::Debug for ImageHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageHandle")
            .field("id", &self.id())
            .field("source", self.source())
            .field("width", &self.decoded().width())
            .field("height", &self.decoded().height())
            .field("scale", &self.scale())
            .finish()
    }
}
impl PartialEq for ImageHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id() && self.scale() == other.scale()
    }
}
impl Eq for ImageHandle {}

/// Budget for an application-owned decoded-image cache.
///
/// `max_bytes` counts cache-owned residency per entry: decoded RGBA8 pixel
/// bytes plus the retained encoded key bytes. It does not count memory held
/// by live handles cloned out of the cache — eviction releases the cache's
/// references, never memory still owned elsewhere. A zero entry or byte
/// limit disables admission (loads still decode fresh on every call).
///
/// Cache limits govern retained entries only. Decoding itself is governed
/// separately by [`MAX_DECODE_IMAGE_DIMENSION`] /
/// [`MAX_DECODE_OUTPUT_BYTES`]: a cache budget never changes what decodes,
/// so an image that fits the decode policy but exceeds the cache budget
/// still loads successfully — it is served fresh without admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, SmartDefault)]
pub struct ImageCacheLimits {
    #[default(1000)]
    pub max_entries: usize,
    #[default(100 * 1024 * 1024)]
    pub max_bytes: usize,
}

impl ImageCacheLimits {
    #[must_use]
    pub const fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries,
            max_bytes,
        }
    }
}

/// Application-owned decoded-image cache. Equal byte payloads resolve to the
/// same immutable handle, so repeated widgets share one CPU resource.
///
/// Lookup compares full payload bytes (hash plus byte equality, never the
/// hash alone) and never copies the input on a hit. Admission is bounded by
/// [`ImageCacheLimits`]: entries larger than the byte budget are served
/// fresh without admission so one oversized image cannot evict the working
/// set, and failures are never cached. Eviction and [`Self::clear`] drop the
/// cache's references only — previously returned handles stay valid because
/// pixels and keys are reference-counted.
pub struct ImageCache {
    decoder: EncodedImageDecoder,
    store: DecodedLru<Arc<[u8]>>,
    diagnostics: ImageCacheDiagnostics,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::with_limits(ImageCacheLimits::default())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageCacheDiagnostics {
    pub loads_requested: u64,
    pub load_cache_hits: u64,
    pub load_failures: u64,
    pub image_decodes: u64,
    pub evictions: u64,
}

impl ImageCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_limits(limits: ImageCacheLimits) -> Self {
        Self::with_limits_and_decoder(limits, EncodedImageDecoder::default())
    }

    /// Uses the supplied decoder for cache misses only. A cache keeps its
    /// own decoder for its lifetime, so cached pixels never cross decoder
    /// contexts even if they originated from identical bytes.
    #[must_use]
    pub fn with_limits_and_decoder(limits: ImageCacheLimits, decoder: EncodedImageDecoder) -> Self {
        Self {
            decoder,
            store: DecodedLru::new(limits),
            diagnostics: ImageCacheDiagnostics::default(),
        }
    }

    /// Replaces the budget and immediately evicts oldest-first down to it.
    /// Live handles previously returned are unaffected.
    pub fn set_limits(&mut self, limits: ImageCacheLimits) {
        self.store.limits = limits;
        self.diagnostics.evictions += self.store.evict_excess();
    }

    /// Drops every cached entry, releasing the cache's references. Live
    /// handles previously returned stay valid. Counters are cumulative and
    /// are not reset.
    pub fn clear(&mut self) {
        self.store.clear();
    }

    #[must_use]
    pub const fn limits(&self) -> ImageCacheLimits {
        self.store.limits
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.store.images.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.store.images.is_empty()
    }

    /// Cache-owned resident bytes (decoded pixels plus encoded keys) as
    /// defined by [`ImageCacheLimits`]. Excludes memory retained only by
    /// live handles outside the cache.
    #[must_use]
    pub const fn resident_bytes(&self) -> usize {
        self.store.resident_bytes
    }

    /// Removes one encoded key from this cache, leaving live handles valid.
    pub fn evict_bytes(&mut self, bytes: impl AsRef<[u8]>) -> bool {
        let Some((_, charge)) = self.store.images.pop(bytes.as_ref()) else {
            return false;
        };
        self.store.resident_bytes -= charge;
        self.diagnostics.evictions += 1;
        true
    }

    pub fn load_bytes(&mut self, bytes: impl AsRef<[u8]>) -> Result<ImageHandle, ImageError> {
        let bytes = bytes.as_ref();
        self.load_with_key(bytes, || Arc::from(bytes))
    }

    fn load_with_key(
        &mut self,
        bytes: &[u8],
        retained_key: impl FnOnce() -> Arc<[u8]>,
    ) -> Result<ImageHandle, ImageError> {
        self.diagnostics.loads_requested += 1;
        if let Some((image, _)) = self.store.images.get(bytes) {
            let image = image.clone();
            self.diagnostics.load_cache_hits += 1;
            return Ok(image);
        }
        match self.decoder.decode_image_from_list(bytes) {
            Ok(image) => {
                self.diagnostics.image_decodes += 1;
                self.diagnostics.evictions +=
                    self.store.admit(bytes.len(), retained_key, image.clone());
                Ok(image)
            }
            Err(error) => {
                self.diagnostics.load_failures += 1;
                Err(error)
            }
        }
    }

    #[must_use]
    pub const fn diagnostics(&self) -> ImageCacheDiagnostics {
        self.diagnostics
    }
}

// Both byte-only application caches and the UI's size-aware memory
// providers use one admission policy. Charge the encoded key on every
// variant, even when several keys happen to share an allocation.
struct DecodedLru<K> {
    hits: u64,
    limits: ImageCacheLimits,
    images: LruCache<K, (ImageHandle, usize)>,
    resident_bytes: usize,
}

impl<K: Eq + std::hash::Hash> DecodedLru<K> {
    fn new(limits: ImageCacheLimits) -> Self {
        Self {
            limits,
            hits: 0,
            images: LruCache::unbounded(),
            resident_bytes: 0,
        }
    }

    fn clear(&mut self) {
        self.images.clear();
        self.resident_bytes = 0;
    }

    /// Admits a freshly decoded image unless it cannot fit the budget, then
    /// evicts oldest-first back within the limits.
    fn admit(
        &mut self,
        encoded_len: usize,
        retained_key: impl FnOnce() -> K,
        image: ImageHandle,
    ) -> u64 {
        let entry_bytes = encoded_len.saturating_add(image.size_bytes());
        if self.limits.max_entries == 0 || entry_bytes > self.limits.max_bytes {
            return 0;
        }
        self.resident_bytes = self.resident_bytes.saturating_add(entry_bytes);
        let previous = self.images.put(retained_key(), (image, entry_bytes));
        debug_assert!(
            previous.is_none(),
            "a freshly decoded image must follow a cache miss"
        );
        self.evict_excess()
    }

    /// Evicts oldest-first until both limits hold. The just-admitted entry
    /// is most recent, so a fitting admission is never its own victim.
    fn evict_excess(&mut self) -> u64 {
        let mut evictions = 0;
        while self.images.len() > self.limits.max_entries
            || self.resident_bytes > self.limits.max_bytes
        {
            let Some((_, (_, entry_bytes))) = self.images.pop_lru() else {
                break;
            };
            self.resident_bytes = self.resident_bytes.saturating_sub(entry_bytes);
            evictions += 1;
        }
        evictions
    }
}

/// Current UI thread's decoded bundle/file and encoded-memory caches:
/// (charged bytes, cumulative hits, configured maximum) for each owner.
#[doc(hidden)]
pub fn provider_samples() -> [(usize, u64, usize); 2] {
    [
        shared_bundle_image_cache().sample(),
        with_memory_provider_cache(|cache| {
            (
                cache.resident_bytes,
                cache.hits,
                ImageCacheLimits::default().max_bytes,
            )
        }),
    ]
}

/// Host admission grants; does not affect application-created ImageCaches.
#[doc(hidden)]
pub fn grant_provider_bytes(bundle: usize, memory: usize) {
    shared_bundle_image_cache().grant(bundle);
    with_memory_provider_cache(|cache| {
        cache.limits.max_bytes = memory;
        cache.evict_excess();
    });
}
