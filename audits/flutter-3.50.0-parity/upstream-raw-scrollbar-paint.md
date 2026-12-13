# RawScrollbar track and thumb painting

Four pinned `widgets/scrollbar_test.dart` registrations passed.
The native focused target exercises the corresponding raw geometry
and the retained overlay's display-list recording:

- :89 keeps a 3.5 px minimum thumb on a 100,000 px range, at
  the boundary and then one pixel into the range.
- :122 preserves thumb length at six normal scroll offsets and
  moves it proportionally to the available travel.
- :247 checks all four explicitly selected edges and exact 2.5 px
  thickness. The thumb uses the metrics' 23 px viewport extent when
  the canvas is wider; the canvas sets the physical cross edge.
- :1682 paints a 600 px track above retained child content and
  draws the thumb at y=10 with length 348. The track is not inset
  by the thumb margin. A second paint moves the thumb to y=242
  after the controller reaches the opposite end.

The explicit retained overlay was not recording its foreground.
It now has a foreground picture and rerenders only when tracked
geometry or opacity changes. The test makes the track color
visible to inspect its rectangle; a transparent track still draws
no pixels. This is not GPU readback. Default orientation, hover,
and routing pointer input into the explicit overlay are separate.

All 24 focused native scrollbar and retained scrolling tests passed.

## Retained thumb drag, hover, and track tap

Three exact registrations in the pinned `widgets/scrollbar_test.dart`
passed. The native `flutter350_raw_scrollbar_input` target drives
real pointer events through Runtime with the automatic overlay disabled:

- :622: tapping below and above the thumb moves the controller
  between 0 and 400; the 360 px thumb lands at y=240 and y=0.
- :823: hovering at (794, 5) reveals the 90 px thumb without a
  prior scroll, using the initial layout's viewport metrics.
- :855: dragging the 90 px thumb 10 px with touch moves the
  controller over 20 px, paints the thumb at y=10, and closes
  the activity on release.

The track tap clamps its target, drives a 100 ms ease-in-out
animation, and pages by 80% of the viewport (480 px for a 600 px
view with enough content). A move past touch slop or a cancel
before a quick tap commits does not page. Overscroll during
thumb drag is not covered by these tests.
Incular uses an explicit shared controller for these comparisons;
Flutter's automatic primary-controller wiring is a separate API.

All 13 focused native pointer, paint, and editor-focus tests passed.

## Omitted orientation, rectangular thumb, and resizing

The pinned `widgets/scrollbar_test.dart` registrations at :300,
:1922, :1954, and :1989 passed. Native retained paint now chooses
right for vertical LTR, left for vertical RTL, and bottom for
horizontal scrolling when the edge is omitted. The former right
default failed even on a retained vertical overlay updated to RTL.
Explicit edge choices remain unchanged. The :300 comparison uses
the upstream painter test's 2.5 px thickness and 18 px minimum;
an actual default RawScrollbar uses a 6 px rectangle as in :1922.

The same overlay starts hidden for content exactly 600 px high
in a 600 px view. It paints if content grows to 600.1 px or if the
view shrinks to 599 px, and hides again when they fit. The resize
tests passed without a production change. All 23 focused native
geometry, input, and adjacent defaults tests passed.

## Held track tap deadline

The authored `raw_scrollbar_track_deadline_test.dart` probe and
the native Runtime test reach the same held-press outcome: at
99 ms there is no movement, at roughly 150 ms scrolling is in
progress, and at 210 ms the position is 480 px before release.
Releasing afterward does not page again. Incular previously
waited until release for every track tap. It now drives the
100 ms deadline from the frame clock and disarms it when a
quick tap commits, the press exceeds slop, or the press ends.
All 18 focused native scrollbar and editor-focus tests passed.
The authored probe does not add an upstream registration.

## Custom thumb shapes

`RawScrollbar.shape` fills the existing outline, then paints that shape's
own border. It neither changes track geometry nor invents a border. The
thumb's fill follows the scrollbar opacity; a configured shape side does
not have this opacity applied a second time. A uniform thumb radius and a
custom shape are mutually exclusive in debug builds.

Three pinned `widgets/scrollbar_test.dart` originals and 17 targeted native
tests passed. The mounted display-list checks cover the beveled tips at
exact coordinates (1713), a circle centered at (782, 180) with radius 18
and a 2-pixel stroke centered on the radius-17 contour (1779), and an
8-pixel rounded top-left corner without changing the other corners (1843).
The circle test also removes the shape from a live overlay and verifies
that its retained stroke and fill disappear. A transparent Flutter track
does not require a transparent draw command on the native display list.

## Backfill for automatic overlay paint checks

Seven older overlay tests still recognized only rounded rectangles,
even though the neutral scrollbar had already switched to the same
rectangular thumb as pinned :1922. The test helper now measures real
rectangle fills, ignores the white content rows, and explicitly rejects
a rounded neutral fill. The existing geometry, fade/hover timing, track
visibility, and drag-hit assertions remain in force. The unchanged
Flutter original and all 49 native scrollbar and two-axis tests passed.
No production code or upstream registration count changed.
