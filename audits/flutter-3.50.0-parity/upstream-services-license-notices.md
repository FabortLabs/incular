# Packaged service license notices

Pinned `services/binding_test.dart:73` passed unchanged on the Flutter VM and in headless Chrome.
The Incular root-bundle collector reads real gzip `NOTICES.Z`
bytes off the native caller thread and supplies both entries to
the foundation registry. It preserves all three package names
and three paragraphs for each entry, in the original order.
No request occurs at registration or until a stream is polled.

The plain `NOTICES` path uses UTF-8 and bypasses cached text.
Tests show a new raw notice supersedes an older cached string
without removing the old cache entry. Missing files, bad UTF-8,
invalid compression and an expanded-size limit have explicit
asset errors; one broken collector does not prevent subsequent
collector output. The five target tests passed, alongside
the asset and foundation regression targets.

The same Incular application startup path also ran as actual wasm32
in headless Chrome. It asks for raw UTF-8 `NOTICES`, not compressed
`NOTICES.Z` or the cached string path. Two application roots yield
exactly two document entries in order, after one lazy load. Both
platform branches are now paired. The fixture supplies a known bundle;
it does not depend on a network font or a packaged app's manifest.

## Application startup

The native app integration constructs two actual application roots and
verifies that neither reads the notices eagerly. It then replaces the
configured bundle before reading the registry. A single asynchronous
read from the new root yields both gzip entries with the original
package and paragraph order. The first bundle was never queried.
A missing packaged file does not drain the registry or hide explicit
collectors. Invalid existing files report one application diagnostic and collection continues. All 40 focused native cases passed.

Application startup registers once per UI thread; it does not replace
a bundle or start a background job by itself. Applications that used
the manual collector only for their standard root bundle can now
omit that manual registration and avoid collecting notices twice.

```sh
cargo test --locked -j 1 -p incular-runtime --test flutter350_application_license_notices -- --test-threads=1
cargo test --locked -j 1 -p incular-assets --test flutter350_license_notices --test public_api -p incular-core --test flutter350_licenses -- --test-threads=1
cargo check --locked -j 1 -p incular-assets --target wasm32-unknown-unknown
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream services/binding_test.dart 'Adds rootBundle LICENSES to LicenseRegistry'
CHROME_EXECUTABLE=/path/to/chrome-headless-shell \
  bash audits/flutter-3.50.0-parity/run-reference-linux.sh web-services-binding services/binding_test.dart 'Adds rootBundle LICENSES to LicenseRegistry'
CHROME_EXECUTABLE=/path/to/chrome-headless-shell WASM_BINDGEN=/path/to/wasm-bindgen \
  bash audits/flutter-3.50.0-parity/run-incular-browser-licenses.sh
```
