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
restarting the drive. This exercises unchanged axis and physics, not an
overscroll rebound or a custom position subclass. The separate held-touch
comparison is below.
The unchanged original, all three authored Flutter comparisons, and 80
focused native controls passed (including primary controllers, restored
positions, reveal geometry, and retained record-size budgets).

### Same accepted touch contact through a controller swap

The authored pinned held-touch test starts at 100 px and drags to 140.
Swapping to a controller configured for 450 leaves the original drag
active. The same finger moves the retained content to 170 px. After a
stationary 100 ms pause, cancellation rests at 170 and closes the
original notification bracket: exactly one Start and one End.

Native previously transferred the pixels but retired the drag; the
replacement still showed 140 and its scrolling flag was already false.
The ordinary single-child position now transfers the held drag token,
recognizer target and contact group together. It keeps the recognized
gesture's velocity history, motion threshold and hit suppression; it does
not open a second Start or allocate a new drag controller. This path
requires compatible axis and physics and no restored position. It does
not claim handoff of a trackpad stream, a coordinated outer position,
a pending cross-axis capture, or an existing ballistic motion. The
authored pinned case and 53 focused native checks passed. This adds no
new upstream registration.

### Replacement attach callbacks see the existing dimensions

The authored pinned callback reads 208 px, a measured 600 px viewport,
and a maximum offset of 1400 px before jumping to 231 px. The final
content origin is y=-231, not the new controller's configured initial
450 px or the earlier 208 px. Native previously reported an unmeasured
zero position in the callback and discarded its jump during layout.

The measured box snapshot now transfers silently with both leases
still live, before attaching the new handle. The real layout still
publishes any changed dimensions and does not overwrite the callback's
jump. A lower-level control confirms that an unpublished source, a
different tree, a page destination, and an already-published destination
are rejected; the supported handoff creates no synthetic Metrics
notification. This is the same-axis/physics, no-restoration case.
The authored Flutter probe and 65 focused native checks passed.
This adds no upstream registration.

### A released in-range fling survives the controller swap

The pinned probe releases a real touch fling under clamping physics,
samples movement after pointer-up, swaps controllers, and then compares
the remaining trajectory against an untouched control in the same
engine. The same position is still scrolling after the swap. The next
two samples, final offset and single Start/End bracket are identical
to that engine's own control.

Incular previously kept the offset at the instant of the swap but
discarded the live ticker. The compatible single-child view now keeps
the original released driver and transfers its activity token with
the lease. Both live leases and the driver's last committed sample
must still agree; a held contact or superseded sample cannot take this
path. This check covers an in-range clamping fling with unchanged
geometry, axis and physics. It does not assert equal Flutter and native
simulation coefficients, or cover overscroll springs and nested
drivers. The authored Flutter probe and 45 focused native tests passed.
This adds no upstream registration.

### Returning from either edge after the finger is released

Two physical touch sequences move beyond the leading and trailing
bounds of a bouncing view. The pointer pauses before release so this
is a spring back to the edge, not an outward velocity fling. Each
engine is sampled while still outside the range, the controller is
swapped without changing bounds or physics, and the next samples and
terminal offset match that engine's untouched control. The original
Start/End bracket closes once, and final positions are exactly 0 and
3400 px.

Incular formerly kept the initial overscrolled pixels but made the
replacement idle. The compatible box view now transfers its existing
built-in released spring instead of retiring it or starting another.
Custom simulations, nested or recomputed geometry, and programmatic
overscroll changes remain separate. Both authored pinned registrations
(in-range fling and both edge controls) and 38 focused native tests
passed. This adds no upstream registration.

### Older native handoff fixtures now check the retained activity

Two older `scroll_viewport_lists` tests expected the old controller to
end a held drag or a released fling and the replacement to start at
zero. The current pinned replays confirm the opposite: the handle
changes while the mounted drag or released animation continues with
its original notification bracket. The updated native tests still
verify that a separately reattached old handle is unaffected. The
replacement receives the later updates and one End with no synthetic
Start. These corrections update tests for the established handoff
behavior; they do not change production or add upstream registrations.
