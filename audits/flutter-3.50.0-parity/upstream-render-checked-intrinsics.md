# Rendering: checked intrinsic-size arguments

The unchanged pinned `rendering/box_test.dart:600`, “getMinIntrinsicWidth
error handling,” passed. On an actual laid-out constraints transform and
fixed-size child, Incular's checked min/max width and height queries now
return the matching structured summary, description and hint at -1.
The test checks the full wrapped diagnostic and the standalone hint for
each method; “to” fits on the preceding line only for the shorter
`width` argument. The diagnostics renderer needed no special wrapping.

The native checked API distinguishes an invalid input from the absence
of a measurement; the old Option API is unchanged. NaN is explicitly
reported, while positive infinity and negative zero still query real
size values. Rust's numeric argument cannot be null.

Nine focused native tests passed across the new check, dynamic
intrinsics, and dry proxy behavior. The four probes inside the single
Flutter registration add one paired case.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/box_test.dart \
  'getMinIntrinsicWidth error handling'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_checked_intrinsics --test flutter350_dynamic_intrinsics \
  --test flutter350_dry_intrinsic_proxies -- --test-threads=1
```
