# Rendering: application render boxes

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`rendering/cached_intrinsics_test.dart` and
`widgets/render_object_widget_test.dart`.

Incular now has a public `RenderBox` trait (layout, dry layout, the four
intrinsics, actual and dry baselines, paint, `hitTestSelf`) and a
`RenderObjectWidget` that creates one box per element and updates it in
place. Leaf, single-child and multi-child widgets mount it. Before this, the
dry-baseline cases below were contract differences because an application
could not write the user-defined `RenderBox` these tests subclass.

The native tests are in
[`crates/incular-widgets/tests/render_box.rs`](../../crates/incular-widgets/tests/render_box.rs).

```sh
cargo nextest run -p incular-tests -E 'test(/^incular_widgets::render_box::/)'
```

## Dry baselines

| Original | Native result |
| --- | --- |
| `cached_intrinsics_test.dart:208` | Match (typed error). A box whose `compute_dry_baseline` returns `DryLayoutUnavailable::because("no dry baseline for you")` makes `WidgetTree::try_dry_baseline` return a `FlutterError` with Flutter's summary, "The RenderBaselineBox class does not support dry layout.", and the reason. It fails again at the same constraints and at the box's own incoming constraints, as Flutter's does when the cache is warm. |
| `:238` | Match. With `set_debug_check_intrinsic_sizes(true)`, Flutter's `debugCheckIntrinsicSizes`, a relayout whose dry baseline (123) differs from the actual one (100) reports one error through the framework error hook: "The TextBaseline.alphabetic location returned by RenderBaselineBox.computeDistanceToActualBaseline differs from the baseline location computed by computeDryBaseline." plus the two values. Flutter throws at the first inconsistent baseline, and so does Incular. |
| `:261` | Match (compile-time rejection). Flutter throws at run time when `computeDryBaseline` reads `RenderBox.size`. Incular's dry queries take `&self` and a `RenderBoxDryChildren`, which has no size; the `compile_fail` doctest on `RenderBox::compute_dry_baseline` checks it. |
| `:278` | Match. A box that reports `DryLayoutUnavailable` lays out without any consistency report. After the update makes it return `Ok(None)`, the next layout reports Flutter's "The computeDryBaseline method returned null while the computeDistanceToActualBaseline returned a non-null TextBaseline.alphabetic of 100.0." |
| `:169` | Still a paired difference. Incular computes both actual baselines eagerly at layout. Flutter computes them lazily and shares one cache between dry and actual baselines, so its `computeDryBaseline` call counts differ. |

The check is off by default, as `debugCheckIntrinsicSizes` is outside
Flutter's own test configuration, and release builds never run it.

## Children the parent forgets to visit

`render_object_widget_test.dart:235` is a match (compile-time rejection).
Flutter's test overrides `visitChildren` to skip its child, which leaves
the child's compositing bits stale and throws during paint. An Incular
render box cannot override child visitation: the framework owns the child
list, lays out and paints every child, and requires `perform_layout` to lay
out each one, otherwise layout fails with "performLayout did not lay out
child N".

## Still open

`render_object_widget_test.dart:93` and `:170` inspect `RenderDecoratedBox`
parents and children through the element's `renderObject`. The rows in
`mutations_test.dart` need `markNeedsLayout` from inside `performLayout`.
`proxy_box_test.dart:1015` and `:1027` test Dart mixins and covariant
constraints. None of these is covered by this API.
