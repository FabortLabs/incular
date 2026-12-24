# Scroll-aware images with pending and warm cache entries

Eight pinned registrations compare reactivity under no scrollable,
idle, slow, and fast motion, disposal of a deferred source, and
provider equality by both context and underlying provider. The native
tests check that immediate cases start I/O even though their first frame
is pending, pending work enters the image cache before completion, cold
fast-scroll requests wait, and a disposed cold request never starts.

An authored Flutter VM control and the native warm-cache test both
show that repeated warm requests do no I/O, even during fast scroll
and after the former context is disposed. They still promote the
resource in the LRU so a different entry is evicted. A cold request
that becomes warm can attach on the next scheduled frame without
interrupting scrolling. An already-pending cache entry joins the
original bytes request instead of starting another one.

The manually supplied result at :496 is compared separately below.
See [cache warm-up before the deferred frame](#cache-warm-up-before-the-deferred-frame)
for :435. A non-caching asset bundle cannot shortcut a resolution
that would need to read an unretained manifest.

```sh
cargo test --locked -j 1 -p incular-widgets --test scroll_aware_image --test flutter350_async_bundled_image -p incular-image --test flutter350_resize_image --test flutter350_bundle_image_cache -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe scroll_warm_image_test.dart
```

## Hash identity for independently wrapped providers

The unchanged pinned `widgets/scroll_aware_image_provider_test.dart:51`
passed. Two separately constructed wrappers over the same mounted
scroll context and equivalent image provider compare equal and produce
the same hash. Incular hashes the same context allocation identity used
for equality, together with the erased provider's identity. The disposed
flag is deliberately excluded: disposing the shared context changes
resolution eligibility without invalidating the hash. The focused
native probe verifies both hashes before and after disposal and checks
that a different context is not equal. All ten native scroll-aware
image tests passed.


## Cache warm-up before the deferred frame

The unchanged :435 original passed. An actual asynchronous Incular
bundle starts with no read and no cache entry while the editor scrolls
quickly. An independent request warms the same cache key with one read.
Stopping motion and draining tasks does not publish a frame or invoke
the deferred listener. The scheduled frame then attaches the already
decoded handle and delivers one asynchronous event; another frame
does not load or complete the image again.

This is paired with a representation difference: the native pending
stream exposes its loading state, not Flutter's nullable completer.
All 13 focused scroll-aware and bundled image tests passed.

## Manually supplied frame enters the LRU on the next frame

Unchanged Flutter registration `widgets/scroll_aware_image_provider_test.dart:496`
passed. Both fixtures start a deferred request at high speed and fill
the only cache slot with a second image. An independent, manually
assigned decoder publishes the first asset. Before the next frame the
old asset is still the sole retained entry. After that frame, the first
asset is the sole entry even though scrolling is still fast. The
original asset was read only once, and there is one published frame.

The native regression initially left the old slot occupied even after
the frame. Any explicitly assigned stream now stops the deferred loader
from starting a second decode. For a supplied completed frame, the
wrapped exact-asset provider admits the frame under its own key without
overwriting competing work. A separate native control assigns a pending
decoder and confirms that stopping scroll does not start a duplicate.
It does not claim early pending-cache admission for all provider types.
Seventy focused native checks passed.

## The deferred stream has no source until the frame

Flutter's `stream.completer` is null until a deferred request is resolved.
`ImageStream::has_assigned_source` answers the same question, and the native
:435 test now asserts it before the request, after the cache was warmed and
scrolling stopped, and after the frame. That was the only part of the
original without a counterpart, so it is recorded as a match.
