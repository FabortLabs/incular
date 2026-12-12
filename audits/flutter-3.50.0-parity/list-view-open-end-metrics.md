# Nullable ListView builders and open-ended scroll metrics

Two authored Flutter and native comparisons passed. The viewport has
height 600 and rows are 100 pixels tall, with and without explicit
`itemExtent`. The builder first returns no child at index 12.

On mount each list calls only indexes 0–8 and publishes an infinite
maximum scroll extent. A jump to 600 discovers the end at index 12,
publishes a finite maximum of 600, and keeps the requested offset.
Both sides call each index 0–12 once, and the missing row is not
mounted. The engine still uses finite internal geometry for searching
the materialization window; that internal bound is no longer exposed
as an exact user-facing maximum while the end is unknown.

This is an authored control, not an additional upstream registration.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_open_end_metrics -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe list_view_open_end_metrics_test.dart
```
