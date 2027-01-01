# incular-image

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Raster image identities, decoding, network loading and image caches. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; CPU cache budgets, eviction, and release are implemented. Shared GPU eviction stays in W2. |

Renderer-neutral raster image resources for Incular. This crate owns immutable
decoded RGBA8 images, source metadata, byte/file decoding, and the
application-owned decode cache. It intentionally owns no GPU texture, painter,
or widget state.

`ImageHandle` is cheap to clone and identified by a stable `ImageId`; renderers
use that identity to retain backend resources while widgets and display lists
remain renderer independent. PNG, GIF, JPEG, and WebP decoding happens at load
time, and generated RGBA8 pixels are validated before a handle is created.
PNG is always built in; the default `jpeg`, `webp` and `gif` features add the
other decoders. Without one, that format fails to load with an
unsupported-format error, and `AnimatedGifDecoder` or `AnimatedWebpDecoder`
returns an error from `from_bytes`.

`AssetImage` resolves density from the packaged asset manifest, using the
explicit bundle, image configuration, or root bundle in that order.
`ExactAssetImage` reads its specified key and scale without a manifest.
The resolved bundle key names the physical file and carries the density
used to map source pixels into logical image size. Unbundled native file
paths also support sibling density directories.

A mounted native `FileImage` resolves asynchronously using the host's
existing blocking executor. The path and scale identify its shared cache
entry. Empty files can be retried immediately after the writer fills them;
a nonempty decode failure is replayed until the key is evicted. Explicit
`FileImage::load` and headless resolution remain synchronous.

Use `FileImage::resolve_with_decoder` to read a file with a scoped
`EncodedImageDecoder` without sharing the provider cache. The resulting stream
reports an empty file before the decoder runs, and uses the host worker when
available.

The UI's `BundleImageCache` deduplicates pending loads and keeps recently
decoded bundle and hosted file images within independent count and byte limits.
A runtime memory-pressure message drops those retained entries. It does not
invalidate image handles already in use.

## Network images

`NetworkImage` loads through a `NetworkImageLoader`, which shares pending and
decoded pictures. With the `network` feature the crate brings its own
downloads: `ureq` with the system's certificates and a disk cache on native
targets, and `fetch` in browsers. `NetworkImageOptions` has the limits.

- **Threads:** a few threads read stored pictures, and others download. One
  server gets at most half of those, and one picture is downloaded once for all
  its sizes. A download ends when its last widget goes. Together, pictures that
  decode at the same time take at most `MAX_DECODE_OUTPUT_BYTES`.
- **Disk:** a file is named by the SHA-256 of the address and headers, and holds
  the picture, its expiry and validators, and a checksum. A damaged file is a
  miss. The files that were shown longest ago go first.
- **Browsers:** the page's thread decodes, as for other images.

Without the feature, `NetworkImageLoader::new` still takes an application's own
client.

## Thumbnail decoding

For ordinary baseline YCbCr JPEGs, `ResizeImage` can decode directly at
1/8, 1/4 or 1/2 resolution before resampling to the physical target.
Both axes must fit. The original dimensions still have to pass the full
decode limits. Reduced inverse DCT averages detail within blocks, so the
pixels need not equal a bilinear resize of the full image. Progressive
JPEGs, non-normal or ambiguous EXIF orientation, and color profiles stay
with the ordinary JPEG decoder.

For smaller static requests, non-interlaced PNG and in-bounds,
non-interlaced GIF first frames stream into the target using two source
rows. The decoder still reads the whole frame, including rows past the last
sample. Palette transparency, 16-bit rounding and straight-alpha output
match the normal decode followed by the same associated-alpha bilinear
filter. APNG, interlaced sources and clipped GIF frames retain their normal
decoder. Animation playback keeps its original canvas and disposal rules.

WebP and ordinary JPEG decoders require a full native buffer. Opaque RGB
and grayscale variants can sample that buffer directly instead of building
a full RGBA copy. Alpha WebP still requires a full RGBA frame. The same
source limits apply even for a one-pixel target. Memory providers retain
variants and full frames separately under one bounded budget. Evicting
the source evicts its variants.

To profile a photo, run the following from the workspace root. The example
uses the JPEG dependency's benchmark input, resized and re-encoded with
ImageMagick to exercise the 4:2:0 camera-photo path. The same profiler
also accepts PNG, GIF and WebP inputs.

```sh
cargo build --release -j1 -p incular-image --example thumbnail_profile
photo=$(echo "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/jpeg-decoder-0.3.2/benches/large_image.jpg)
mkdir -p .tmp
convert -limit thread 1 "$photo" -resize '4032x3024^' -gravity center -extent 4032x3024 -strip -sampling-factor 2x2 -quality 90 .tmp/photo.jpg
for mode in pair baseline variant original warm-baseline warm-variant; do
  cargo run --quiet --release -p incular-image --example thumbnail_profile -- .tmp/photo.jpg 320 "$mode"
done
cargo run --quiet --release -p incular-image --example thumbnail_profile -- "$photo" 2048 pair
```

The pair alternates full decode plus resize with size-aware loading.
Compare separate processes for Linux peak RSS, not the pair's combined
peak. The warm modes reuse provider caches. The final near-source-size
control exercises the ordinary decoder on both sides.
