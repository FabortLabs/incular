# Arbitrary grid geometry with uncounted and nullable children

The authored Flutter and Incular controls use a custom layout, not the
regular row-packing implementation. It puts alternate tiles at x=20
and x=350, and fixes the tile at (350, 100) to 200 × 100 pixels even
though that child requests a 300-pixel height.

No builder runs at construction. In a 600-pixel viewport, the uncounted
form builds indexes 0–8 and publishes an unknown maximum; scrolling
to 600 calls through the first missing child (index 12) and publishes
the exact maximum of 600. The counted form declares 42 but stops at
index 4, calls only 0–4, and has zero scroll range.

The arbitrary layout was the last viewport constructor that used
the eager count adapter. All built-in delegate-backed viewports now
use optional count hints and discover an absent child during layout.
This does not change the custom geometry API or the
explicit count-estimation API.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_arbitrary_grid_lazy_delegate -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe arbitrary_grid_lazy_delegate_test.dart
```
