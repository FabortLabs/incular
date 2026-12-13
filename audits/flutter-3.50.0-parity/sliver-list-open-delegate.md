# SliverList delegates do not enumerate the source at construction

Both authored Flutter references and their native counterparts passed.
An uncounted child delegate makes no builder calls when constructed.
The first 600-pixel viewport builds indexes 0–8 and reports an
infinite maximum extent. Moving to 600 probes through index 12
for the first missing child and publishes the finite maximum at 600.
The native direct `SliverList::builder_unbounded` path follows
the same sequence and uses sparse storage for the unmeasured rows.

A delegate whose declared count is 42 may still return `None` at
index 4. It builds indexes 0–4 exactly, lays out four 100-pixel rows,
and publishes zero scroll range. It does not panic, insert an empty
placeholder, or call later indexes.

The prior uncounted constructor invoked all 13 callbacks before a
viewport even existed. The prior counted builder failed when the
viewport requested the first missing row. The renderer now uses the
delegate's optional count hint to defer the work to layout and
treats a missing child as the end. Explicit callers of the existing
count-estimation method can still ask it to evaluate the builder.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_sliver_list_open_delegate -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe sliver_list_open_delegate_test.dart
```
