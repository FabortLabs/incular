# Window positioning geometry

The unchanged pinned `widgets/window_positioner_test.dart` was run as
one focused file, not a workspace test. All 100 original examples
passed; the audit counts 20 source registrations because one nested
registration expands to 81 parent/child anchor pairs.

Incular's typed `WindowPositioner` places child window frames in physical
coordinates. It clamps the parent anchor plus offset to the parent
before aligning the child, tries horizontal, vertical and combined
flips (mirroring the requested offset), then tries sliding, then
resizing. The tested last resort is the original position, not a
combination of partially successful adjustments.

The seven native tests exercise the actual placement API. They compare
full rectangles for all five parent clamps, all 81 anchor combinations,
three flips, five slides and five resizes, including asymmetric
resizes at the left and top boundaries. Additional checks cover flip
priority over later policies, negative monitor coordinates, zero
extents, malformed geometry and a window too large to slide. The
checked API declines nonfinite or negative geometry. This audit
compares the geometry contract; it does not yet claim that generic
ViewAnchor native hosts automatically apply this policy.

The 19 geometry registrations are paired matches. The diagnostic at
:13 is a paired mismatch: Rust Debug exposes the same anchors, offset
and all six flags, but not Dart's literal class and field spelling.

```sh
bash audits/flutter-3.50.0-parity/run-window-positioner-reference-linux.sh
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_window_positioner -- --test-threads=1
```
