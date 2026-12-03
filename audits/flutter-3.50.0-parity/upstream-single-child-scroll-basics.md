# SingleChildScrollView: drag, controller attachment and overflow

Pinned Flutter passed five selected original registrations. The Incular
runtime target passes four, with one paint-clip assertion red:

- :52 partial mismatch: both axes produce the intended clip on a 0.1 px
  layout overflow, but Incular also clips when content exactly matches
  the viewport. The retained display list reports four clips instead of
  the expected false/true/false/true. Flutter's private painting context
  and descriptor inspection are not substituted by the Rust fixture.
- :146 fully paired: the node starts at (0,0) and moves to (0,-200)
  after the same diagonal touch, including the testing helper's 20 px
  slop waypoint. This exercises actual runtime gesture routing.
- :159 paired difference: the viewport now transfers its live pixels and
  steady drive to the incoming controller. Incular does not have the
  custom Dart subclass of ScrollPosition asserted in the original.
  See the mounted handoff below.
- :195 fully paired: changing from a controllerless child to an explicit
  controller inside a dirty LayoutBuilder while width changes from 750
  to 700 completes layout without an assertion. An extra Rust check
  confirms the controller attaches to the 1400-pixel scroll range.
- :1087 fully paired: the reference test sets its TestFlutterView physical
  size to zero. The native test now likewise delivers a zero physical
  size through the runtime's platform metrics path and verifies that
  the centered viewport mounts at Size.zero without an exception. Two
  subsequent 800×600 host metrics at 2× recover the same retained
  viewport at 400×300 logical pixels, without a remount. Neither test
  requires resizing a real monitor.

Reference: five exact names in `widgets/single_child_scroll_view_test.dart`.
Rust: `cargo test --locked -j 2 -p incular-runtime --test flutter350_single_child_scroll_basics -- --test-threads=1`.

Remediation: the single-child viewport now attaches its rect clip only
when the translated layout bounds of that child exceed the viewport.
The exact-fit and 0.1 px overflow cases now agree in both dimensions;
all five focused runtime tests pass. This does not claim Flutter's
private paint-context or antialias inspection.

The pinned Flutter and Windows wgpu pixel probes agree over six retained
frames. An in-bounds child's paint-only shift stays visible past the
viewport; identical pixels produced by an overflowing layout child
are clipped. Clip.none keeps the same content visible and re-enabling
HardEdge clips again. The four named Windows wgpu targets also cover
existing Stack, IndexedStack and invisible-border controls.

### Retained clip coverage

The exact pinned :52 and :111 originals and all six focused native
tests pass. The native default checks the actual retained HardEdge
setting, no clip on exact-fit layout, and one HardEdge viewport rect
on 0.1 px overflow along each axis. The same retained render object
updates from HardEdge to AntiAlias; its recorded clip coverage now
updates with it instead of silently remaining HardEdge. The Flutter
Scrollable and its private viewport expose separate descriptors;
the native equivalent uses one retained scrolling/render setting
and verifies both that setting and its submitted draw clip.

## Retaining the mounted position while changing handles

The unchanged Flutter :159 registration passed: switching from an
implicit position to a controller subclass creates that class's
position. The authored probe checks the visible handoff more deeply.
Both horizontal and vertical views start at 72 px and scroll to 208 px.
Replacing the controller with one configured for 450 px does not move
the mounted child or change its render identity. Removing and restoring
the explicit controller retains 244 px; replacing the viewport's key
actually creates a new position and uses the configured 450 px.

Incular previously jumped immediately from 208 to 450 px while the
child remained mounted. The SingleChildScrollView now carries the live
position into the replacement lease; the old handle no longer moves
the view. A fresh lease still uses initial pixels, and restoration
takes priority when a restored offset is pending. Raw viewport offset
ownership is unchanged.

During a one-second driven scroll the two engines show 100, 200, and
400 px at 250, 500, and 1000 ms. Detach and attach both observe 100 px
with scrolling active, and the original completion resolves without
restarting the drive. This exercises unchanged axis and physics, not a
held pointer drag, an overscroll rebound, or a custom position subclass.
The unchanged original, all three authored Flutter comparisons, and 80
focused native controls passed (including primary controllers, restored
positions, reveal geometry, and retained record-size budgets).
