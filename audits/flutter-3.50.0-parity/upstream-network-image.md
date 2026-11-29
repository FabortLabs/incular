# Network image request and stream behavior

All eight original `painting/image_provider_network_image_test.dart`
registrations passed on the pinned Linux tester. Flutter's fixture
injects a fake HTTP client; it does not fetch public network resources.

| Original line | Required behavior | Native status |
| --- | --- | --- |
| 51 | A 404 becomes an exception with the status and resolved URL after draining the response; pending cache entry evicted. | Paired: pending entry is removed before the typed 404 and input URI reach the error listener, after draining the whole error body. |
| 96 | Same contract through a resized provider. | Paired: a real ResizeImage observes the same drained and evicted failure and can immediately retry. |
| 145 | A new resolution selects the configured debug client. | Open: typed application providers are not a native network transport hook. |
| 177 | The active error listener handles the transport I/O error without a fallback report. | Partial: the HTTP reader preserves typed I/O errors, and the adjacent native stream tests verify active-handler routing. The exact combined failure path is still open. |
| 217 | Each eight-byte response packet is published in order with cumulative bytes and the same expected length before the decoded frame. | Paired: an injected HTTP client feeds the original 126-byte PNG in eight-byte packets through the actual background reader and UI image stream. All 16 events precede the decoded transparent frame. |
| 257 | A socket failure evicts the pending URL key. | Paired: the transport failure is already untracked when its listener runs; another resolve performs a real retry. |
| 291 | Equal URL/scale/header arguments reuse the decoded stream without a second HTTP request. | Paired: real pending and decoded stream identity, one HTTP request, and exactly one live image observer entry; differing header values do not hit this cache. |
| 336 | The completer's debug label is the URL. | Paired: the stream exposes the resolved request URL as its debug label before completion. |

Native tests exercise the injected transport, grouped listener and real decoder. Six of the eight registrations now pair. Dart debug global override and zone-specific errors are not equivalent to native injected clients and typed callbacks.
The transparent PNG fixture is the pinned `kTransparentImage` from
`packages/flutter/test/image_data.dart`; its Flutter BSD license is
included alongside the bytes.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream painting/image_provider_network_image_test.dart \
  'Expect thrown exception with statusCode - evicts from cache and drains' \
  'Expect thrown exception with statusCode - evicts from cache and drains, when using ResizeImage' \
  'Uses the HttpClient provided by debugNetworkImageHttpClientProvider if set' \
  'Propagates http client errors during resolve()' 'Notifies listeners of chunk events'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream painting/image_provider_network_image_test.dart \
  'NetworkImage is evicted from cache on SocketException' 'Network image with same arguments uses cache' \
  'Network image sets tag'
cargo test --locked --offline -j1 -p incular-image \
  --test flutter350_network_stream_boundary --test flutter350_image_chunk_delivery -- --test-threads=1
```

## Native HTTP response boundary

`NetworkImageRequest::load` consumes a response from an explicitly
configured blocking client. A non-200 response is drained before the
status exception is returned, without emitting image progress. Success
reports each packet with cumulative bytes and the optional known total,
then returns actual decoded RGBA pixels and the requested image scale.
An empty 200 is a separate error; failed transports keep their typed
error. Encoded accumulation has a separate 64 MiB cap and decoder
allocation checks still apply. These are application adapter entry points,
not a bundled HTTP client or a URL-keyed `ImageProvider`.

```sh
cargo test --locked --offline -j1 -p incular-image \
  --test flutter350_network_http_response --test flutter350_network_stream_boundary \
  --test flutter350_resize_image -- --test-threads=1
```

## Asynchronous native delivery

`NetworkImageRequest::resolve_on` runs its blocking adapter on a
caller-selected background executor and uses the UI task scheduler
to deliver typed progress and completion. The bounded channel keeps
at most 16 pending events and blocks its producer instead of dropping
packets. The UI task yields after each 16 progress events. A test feeds
all 126 one-byte packets as an extra backpressure control, verifies
no lost events or callbacks on the wrong thread, and still obtains
the decoded frame. An inline or rejecting executor produces a typed
failure without accidentally performing blocking HTTP on the UI thread.

This native path does not yet share pending or completed URL variants.
There is no bundled transport or web resolution strategy in this comparison.

```sh
cargo test --locked --offline -j1 -p incular-image \
  --test flutter350_network_http_response --test flutter350_image_chunk_delivery \
  --test flutter350_image_unhandled_errors -- --test-threads=1
```

## Pending, live and decoded image variants

An application-owned `NetworkImageLoader` resolves actual native
`ImageProvider` descriptors with its client and background executor. It
registers a pending entry before submitting the job. Equal URI, scale,
headers and normalized resize settings share pending work or the decoded
stream; unrelated client contexts do not share cached credentials or
responses. Errors are removed before notifying listeners, allowing
retries. The ready cache obeys both entry and byte budgets; a weak live
entry permits reuse while an active listener owns the original stream
even if the ready entry was evicted. Clearing pending work cannot let
a stale completion overwrite a newer request. Tests exercise raw and
resized 404 errors, socket failures, independent headers, shared live
count, late completion and capacity-one eviction.

The client and URL resolution are still supplied by the native
application: this does not provide Flutter's global debug HTTP override,
default bundled HTTP client, or web HTML image strategies.

```sh
cargo test --locked --offline -j1 -p incular-image \
  --test flutter350_network_image_provider --test flutter350_network_http_response \
  --test flutter350_resize_image -- --test-threads=1
```
