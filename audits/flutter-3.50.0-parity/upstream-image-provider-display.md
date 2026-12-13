# Image provider diagnostics

The pinned Linux original `painting/image_provider_test.dart:184`
passes unchanged. Native `Display` provides the corresponding labels:
network and exact-bundle images use their actual source names and a
one-decimal scale; an in-memory image shows only its byte-identity token,
not its data. The token stays the same across clones and is the same
identity used by the native stream label. An exact asset in a named
package reports its resolved package key.

Formatting does not decode an asset, start a network request, or
change the cache. Native has no HTML image-element strategy, so its
label is `never`. The default no-headers label matches `null` exactly.
An explicitly empty map remains distinct as `{}`; populated request
headers are intentionally redacted, unlike Flutter's IO diagnostic.
This avoids exposing authorization or cookie values in logs. These
controls are separate from the original default-headers scenario.

All seven focused provider-label tests and five adjacent networking
cache tests passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream painting/image_provider_test.dart 'ImageProvider toStrings'
cargo test --locked --offline -j1 -p incular-image \
  --test flutter350_image_provider_labels --test flutter350_network_image_provider -- --test-threads=1
```
