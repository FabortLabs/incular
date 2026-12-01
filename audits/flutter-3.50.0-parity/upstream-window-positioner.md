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
compares the geometry contract. The desktop ViewAnchor wiring below
is an additional authored check, not another upstream registration.

The 19 geometry registrations are paired matches. The diagnostic at
:13 is a paired mismatch: Rust Debug exposes the same anchors, offset
and all six flags, but not Dart's literal class and field spelling.

```sh
bash audits/flutter-3.50.0-parity/run-window-positioner-reference-linux.sh
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_window_positioner -- --test-threads=1
```


## Opt-in auxiliary window placement on desktop

`ViewAnchor::positioner` attaches the policy to a real auxiliary window.
Changing the anchor publishes a new positioning request for the same
native window ID. It does not recreate the window or replace its view
controller. Removing the optional policy leaves the existing window
alone. An ordinary window is unaffected.

The desktop host uses the owner's client origin, current physical scale
and monitor work area (or the monitor bounds if no work area is
available). It positions the opted-in child before showing it, and
recomputes when the owner moves, its size/scale changes, or displays
change. When resizing is enabled, the frame geometry excludes native
decoration thickness from the requested client size. It does not invent
a global position on Wayland or other unsupported hosts.

All 21 focused tests passed. The runtime test checks the actual
auxiliary host's placement record, command and native window identity.
Desktop tests check a negative monitor origin, 2× owner scaling,
both-axis flip, and a decorated child's physical frame-to-client size
conversion. This is not a physical multi-monitor or compositor run.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_view_anchor_native_host --test flutter350_auxiliary_window_scope \
  -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_view_anchor_lifecycle --test flutter350_window_positioner \
  -- --test-threads=1
cargo test --locked --offline -j1 -p incular-desktop --lib \
  'auxiliary_positioning::tests::' -- --test-threads=1
```
