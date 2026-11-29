# Network image request and stream behavior

All eight original `painting/image_provider_network_image_test.dart`
registrations passed on the pinned Linux tester. Flutter's fixture
injects a fake HTTP client; it does not fetch public network resources.

| Original line | Required behavior | Native status |
| --- | --- | --- |
| 51 | A 404 becomes an exception with the status and resolved URL after draining the response; pending cache entry evicted. | Partial: the injected HTTP reader drains all response packets and returns a typed status and URI. No pending URL cache yet. |
| 96 | Same contract through a resized provider. | Open: generic resize is not an HTTP cache. |
| 145 | A new resolution selects the configured debug client. | Open: typed application providers are not a native network transport hook. |
| 177 | The active error listener handles the transport I/O error without a fallback report. | Partial: the HTTP reader preserves typed I/O errors, and the native stream routes them to active listeners; they are not wired together yet. |
| 217 | Each eight-byte response packet is published in order with cumulative bytes and the same expected length before the decoded frame. | Partial: all 16 events from the original 126-byte PNG and the real transparent frame are verified in the native stream, and the HTTP reader separately reports the same packets and decoded bytes from a fake client. No asynchronous live bridge yet. |
| 257 | A socket failure evicts the pending URL key. | Open. |
| 291 | Equal URL/scale/header arguments reuse the decoded stream without a second HTTP request. | Open. |
| 336 | The completer's debug label is the URL. | Open for network images. |

Native tests exercise the grouped listener and real decoder. They do not
add paired credit for the missing end-to-end transport, stream and network cache behavior.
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
