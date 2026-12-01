# Nullable fractional pages through PageView.custom

The authored reference uses a vertical PageView with one-quarter
viewport pages, no end padding, and a 600-pixel viewport. The normal
page constraints give children 150 pixels rather than the 300 they
request. No builder calls happen during construction.

- The uncounted view initially builds pages 0–3 and publishes an
  infinite maximum. Jumping to 450 finds the first missing page at
  index 6, then settles at 300 pixels. Both runtimes record calls
  `[0, 1, 2, 3, 4, 5, 6, 2]`: page 2 is rebuilt when clamping
  returns it to the visible window. In that final window Flutter
  advertises an infinite maximum again. Incular intentionally keeps
  the already-discovered exact maximum of 300.
- With a declared count of 42 but no page at index 3, only indexes
  0–3 are requested, and three 150-pixel pages have zero scroll range.

Previously the uncounted native constructor invoked seven builders
before creating the viewport. The custom descriptor now preserves an
optional count and uses the existing nullable fill-viewport path.
Public metrics no longer expose a guessed end while pages are open.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_page_view_custom_lazy_delegate -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe page_view_custom_lazy_delegate_test.dart
```
