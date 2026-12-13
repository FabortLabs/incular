# Decoded bundle-image retention and memory pressure

The bundled-image cache keys actual retained resources by bundle identity,
physical path, and scale. Independent widgets resolving the same file no
longer reread or decode it. Count and decoded-byte limits evict by least
recent use; hits promote, exact-fit images are admitted, and an oversized
decode cannot evict other work. A zero budget disables retention.
Different bundles and scales stay separate even when the file bytes are
identical. This leaves Incular's application-owned byte-payload cache intact.

The exact Flutter reference controls cover the LRU sequence, full and
single-key eviction, oversized images, completed-key visibility, pending
eviction, and both count and byte reconfiguration. Two other exact
reference controls are partial: pending-key visibility and coalescing of
requests agree, but the Rust callback path shares a physical decode and
result rather than exposing Flutter's original ImageStreamCompleter
object. Flutter's separate live-listener index and animated frame
completers are not represented by this cache.

The runtime's real `flutter/system` memory pressure message now drops
decoded cache ownership as well as the root asset cache. The held image
in the native check stays readable and a subsequent cache miss repopulates
the new cache. A pending request detached by clear/evict still resolves
for its existing waiters, but cannot overwrite a newer cache entry.
No widget state is mutated from a loader thread.

```sh
cargo test --locked -j 1 -p incular-image --test flutter350_bundle_image_cache --test flutter350_asset_image_keys -p incular-runtime --test flutter350_root_asset_pressure -p incular-widgets --test flutter350_async_bundled_image -- --test-threads=1
```

## Failed exact asset resolution

Pinned `painting/image_provider_and_image_cache_test.dart:48` passed on
Linux. The native fixture resolves a missing name through `ExactAssetImage`
and observes the exact selected bundle key in the shared cache. The pending
count changes from zero to one, then back to zero before the stream exposes
the original not-found error. The failure leaves no retained entry.
A fresh resolution after correcting the fixture decodes once and is
retained under the same key. All eight focused bundle cache tests passed.

## Retention disabled at request start

The authored pinned `image_cache_retention_enable_test.dart` probe starts a
delayed resolution with either the entry count or the byte limit set to
zero, then enables retention before delivering the image. The listener
still receives the decoded frame, but neither case enters the retained
cache. Incular's blocking bundle path previously admitted the first image
after that transition. It now makes the enabled/disabled decision before
invoking the external loader, like its asynchronous path. A new resolve
after re-enabling the cache can still populate it. The regression failed
before the fix; all nine focused native bundle-cache tests now pass. This
authored comparison does not increase the upstream registration count.

## Per-key isolation during in-flight reads

Two authored Flutter probes verify that evicting a different or absent
key leaves an active decode cached when it completes, while evicting
the active key allows a replacement and does not let the old decode
replace it. These use Flutter's callback completer. The corresponding
native race was in the blocking loader: unrelated eviction invalidated
all in-flight blocking admissions, so the next lookup decoded again.

Incular now tracks blocking reads by exact decode key. Active reads
remain visible to pending queries, and eviction, clear, or a zero limit
detaches the corresponding reads without revoking their callers'
results. Native tests check original identity, decode counts, same-key
replacement after all three invalidation methods, and failed-read
cleanup. Twelve bundle-cache and 18 image-cache policy tests passed.
These authored checks do not increase the original registration count.

## Pending stream identity and membership

Two exact pinned registrations now pair (:211 and :311 in
`painting/image_cache_test.dart`). A pending exact bundle key is
already in the cache; a second resolution returns the same live
stream and issues no second provider read. When its only decode
finishes, both callers see the same frame and the cache no longer
counts a pending entry.

The native UI memo is weak and keyed by the actual pending
job, not only by filename. Clearing the cache creates a new
stream for the same key; old callers still receive their own
result, which cannot satisfy or replace the new pending job.
ExactAssetImage uses this path and keeps its decoded-key label.
Equivalent sharing across different UI threads, the completed
live-listener registry, and Flutter's separate clearLiveImages
policy are not claimed. All 44 focused native tests passed.

## Live listener ownership, eviction and LRU re-admission

Thirteen exact pinned registrations passed: :232, :344, :381,
:398, :415, :441, :455, :471, :488, :504, :525, :561, and :691.

The native cache now distinguishes a pending decode, a retained
decoded frame, and an actively observed stream. An observer keeps
its stream alive after the first frame, without making a decoded
cache entry or an expired stream inherently live. A pending key is
live while cache-owned work is tracked. Clearing it removes only
that ownership. Explicit clearLiveImages drops the UI index without
canceling consumers, and releasing an old observer cannot erase
tracking for a replacement at the same key.

Default eviction removes all three applicable states. Passing
includeLive=false preserves only an externally observed stream;
a subsequent lookup reuses that stream without repeating the I/O.
A live image can lose the only retained LRU slot and stay live.
Re-admitting a live 8 × 8 image restores exactly 256 decoded bytes.
Six unobserved decodes leave zero live images with enabled or
disabled retention. These comparisons use exact bundle keys on
one UI thread; cross-thread stream identity is not claimed. All
65 focused native cache, listener, resize, and frame tests passed.

### Deferred AssetImage provider handoff

The ordinary AssetImage path also shares the chosen pending
stream. Delivery of a deferred manifest still starts the asset
read immediately on its callback; the UI thread subsequently
attaches the result without rereading the asset. Group ownership
is forwarded to the canonical source after attachment and
removed when the group leaves or a mapped frame detaches.
A queued old handoff cannot mark a replacement's key live.
Discarding the original view still allows its decode to warm
the cache. All 51 focused native image and mounted scroll-aware
checks passed; these controls add no original registrations.

## Loader errors and decoded resource ownership

The remaining four pinned originals were executed. :178 pairs:
an inline loader failure returns to the caller as a typed error,
or invokes its supplied handler and returns no stream. A deferred
failure still arrives through its stream, never through the inline
handler.

At :291, Flutter can explicitly evict the failed pending entry
from its error listener. Incular has already removed that entry
when its error listener runs, so the explicit eviction reports a
miss and a retry starts immediately. The callback timing and
return-value difference is recorded rather than counted as parity.

The exact :604 and :649 originals now pair as measured differences.
Native strong-handle counts start at three after delivery, compared
with Flutter's two reported engine handles. Removing the listener
before eviction lowers the native count to two, and eviction leaves
only the consumer's `ImageInfo`. Evicting while the listener is still
active instead leaves two until the listener is removed. Both paths
then release the actual decoded pixels when the final `ImageInfo`
drops. Native counts are reference ownership, not recorded Dart
allocation stack traces. Both originals and all 38 focused native
bundle-cache checks passed.

## Clearing live tracking while a decode is pending

The exact `painting/image_cache_clearing_test.dart:17` original passed.
Incular exercises the same timing through its asynchronous bundle decoder
(the native memory provider decodes directly). Removing only live tracking
leaves the original pending decode and external listener intact. After
the held asset bytes are released, that listener receives exactly one
asynchronous frame, and the resulting decoded image remains retained.
All 33 focused native cache tests passed.

### Transport failure and decoder failure are distinct

The earlier :291 witness used a missing bundle asset, not malformed
bytes. Flutter's own asset provider explicitly evicts a failed bundle
load before reporting it. The pinned authored probe now compares that
path separately: both implementations report no pending entry and
`evict` returns false inside the error listener.

For asynchronous invalid bytes, the pinned probe and Incular now
leave the same job pending until explicit eviction. The listener can
evict it and retry, or a later resolver reuses the same failed
stream without starting another load. It retains no decoded pixels.
Before the fix the native listener observed `(false, false)`
rather than `(true, true)` for pending and eviction. Inline decoder
errors, low-level callback-only loads, and output-budget rejections
retain the Rust retry behavior. All three authored Flutter comparisons
and 58 focused native stock-provider cases passed.

### Arbitrary provider keys and deferred errors

The exact :291 Flutter registration passed. Its custom `ImageProvider`
counterpart now uses an explicit `ProviderImageCache` with the same
bounded decoded storage and generation checks as stock providers.
Concurrent requests for key 1 share one pending stream. Its error
listener sees the key still pending, evicts it successfully, and a
retry delivers new pixels without retaining the failed result. This is
a paired difference: Flutter enters the shared cache automatically;
the Rust custom provider selects its own typed cache.

Additional native tests verify that an evicted loader which finishes
inline cannot displace its replacement, different keys with the same
hash stay separate, inline errors remain retryable, dropping an unfinished
callback reports an error, and an oversized image remains shareable
while observed without using the retained-byte budget. All five custom
provider tests and 50 unchanged bundle and file tests passed.
