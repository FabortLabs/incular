# Two-dimensional scroll hit behavior and touch cancellation

The pinned unchanged `widgets/two_dimensional_scroll_view_test.dart`
cases at :375 and :412 passed in all six target-platform variants.
The native fixtures also exercise all six platform configurations
through mounted input instead of inspecting a descriptor.

- **:375:** An empty cell at the center of the viewport does not absorb a
  touch through a translucent two-axis scroll surface. The opaque
  background gesture receives the tap. An opaque scroll surface with the
  same cells blocks the lower gesture. Previously the view hardcoded the
  opaque policy rather than forwarding the caller's selection.
- **:412:** A physical 200-pixel touch fling on either axis leaves that
  position moving beyond 170 px and above 1,500 px/s. The untouched
  axis stays at zero. A tap stops the active position at its exact
  current offset without invoking a cell's callback. A second tap
  reaches the cell at the now-stationary point. The native test computes
  the expected vicinity from its explicit viewport touch coordinate and
  the stopped offset rather than using the Flutter finder's tap target.

The two-axis viewport previously omitted both controllers from the
same scrolling-activity hit gate used by ordinary scroll views, so the
stop tap also invoked the moved cell. The gate now considers both live
axis leases and leaves the scroll recognizer in the path. Holding without
motion and activities that intentionally allow child input retain the
existing shared policy. The focused hit-policy, cancellation and adjacent
trackpad checks passed (9 native tests).

## Supplied controllers and independent positions

The pinned :81 case passed in all six variants. Incular now accepts the
app's two controller objects in the scroll view constructor. A real
descendant resolves the same horizontal and vertical controllers through
the mounted scrollable scope.

In all six native policy configurations the first frame publishes
horizontal 50 and vertical 100. Both positions reach their independent
ends at 19,200 and 19,400. A simultaneous jump another 100 px on both
axes publishes those requested pixels and then settles each position at
its own end. The test uses a mounted 100×100 lazy grid of 200-pixel
cells in the same 800×600 viewport.

## Mounted direction and drag configuration

Pinned :26 and :325 both passed under all six target policies. A
descendant now reads the actual mounted scope: right/down with no
diagonal mode and a recognition-point drag by default, then left/up,
weighted continuous and down-point drag after a retained update.
The same scope and controllers survive that update, and both
controllers publish their newly configured physical directions.

The runtime also dispatches real touch input on both axes. A 60-pixel
first movement contributes zero immediately in Start mode and all
60 pixels in Down mode, while the other axis stays stationary. This
proves the setting reaches the recognizer rather than only the scope.

The checked Rust view setter rejects incompatible axes without
mutating either controller model. :26 remains a partial comparison:
Flutter reports its assertion and message when building an invalid
declaration; Incular rejects it earlier with a typed error. Across the
scope, validation and actual contact targets, 10 native tests passed.
