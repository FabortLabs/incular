# Fixed sliver child delegates remain lazy and obey itemExtent

Two authored pinned Flutter probes and the native mounted control
exercise a `SliverFixedExtentList` with a child delegate and a
100-pixel itemExtent. Each builder requests 300 pixels, but real
layout uses 100. Both configurations call nothing at construction.

With no declared count, the first 600-pixel viewport only builds
indexes 0–8 and reports an unknown end. Jumping to 600 requests
through index 12, where the missing child establishes a finite
maximum of 600. A declared count of 42 can still end at index 4:
only indexes 0–4 are requested and the list has zero scroll range.

The earlier native constructor enumerated the entire uncounted
source. Fixed slivers now use the shared nullable layout path and
preserve the existing explicit-child and app-supplied key policies.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_fixed_sliver_open_delegate -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe fixed_sliver_open_delegate_test.dart
```
