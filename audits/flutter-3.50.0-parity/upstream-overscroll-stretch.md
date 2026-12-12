# Stretch overscroll transform fallback

The first four paired registrations in the pinned
`widgets/overscroll_stretch_indicator_test.dart` are :96, :557, :875
and :1336. The tested Flutter configuration uses the transform
fallback, not a different renderer. Incular keeps wgpu.

- A vertical drag sends no confirmation to a horizontal indicator,
  leaves rows at their original coordinates, and creates no filter.
- A matching-axis confirmation can be vetoed before it affects the
  actual visual row geometry. Both cases are tested during the hold
  and after release.
- The second 34-pixel row is centered at y=51. Pulling 610 or
  1,000 pixels in a 600-pixel viewport clamps at the same native
  y=52.631784 (32-bit tolerance), matching the pinned Flutter
  transform-fallback value.
- The horizontal indicator emits a matrix image filter only when
  the stretch is nonzero. Idle and settled frames have no filter.

The native tests are in `flutter350_overscroll_edge_routing`.

## Physical pivots in both reading directions

The pinned :161, :245, :285, :327 and :422 registrations passed their
original runs. Native input and retained geometry now match their
vertical and horizontal leading/trailing start positions, tile shifts
under a 200-pixel pull, scroll positions and released geometry.

Incular previously selected the right pivot for a positive RTL stretch,
moving the first row left when Flutter leaves its edge fixed. Flutter
reverses the *directional* anchor name before resolving it against RTL,
so its two reversals cancel. The corrected transform picks the
physical edge, keeps the same child, and needs no inherited direction
lookup of its own.

These five original tests also assert golden images. Their native
geometry comparisons do not by themselves count as paired golden
comparisons. Raster evidence is checked separately.

### Wgpu readback

A separate pinned Flutter probe records 24 actual viewport images:
rest and held stretch at both edges for all six axis/reverse/RTL
combinations. The two RTL configurations' captures are byte-for-byte
identical to their corresponding physical LTR configurations, so
the fixture keeps only 16 distinct PNGs. To regenerate, run
`overscroll_stretch_raster_test.dart` via the pinned reference runner
with a writable `INCULAR_STRETCH_GOLDEN_DIR`.

The focused `incular-desktop --test flutter350_overscroll_stretch_raster`
target exercises the input-driven indicator and compares every visible
RGBA pixel of each wgpu readback at 800 × 600. A channel may differ by
one byte; the active stretch's outermost anchored line permits three
bytes to account for backend filter rounding. The tolerance does not
allow a missing row, shifted edge, extra border, or interior mismatch.
The :161, :245, :285, :327, :422, and :508 cases pair the original
reference runs with native geometry and pixel evidence.

### Clipping

The original short-list regression (:702) passed its pinned Flutter
golden. The native wgpu case substitutes solid green rows so that
even a single pixel of overflow into the translucent red sibling is
detectable. Hard-edge clipping preserves the sibling's exact RGBA
value; the explicit no-clip negative control visibly overlaps it.
The native widget test checks the real render clip before a pull,
during the stretch, and after settling (:755 and :812). It also
covers the nearest MediaQuery reporting a screen exactly as high as
the 300-pixel viewport, in which case no clipping is needed even when
the host window is 600 pixels high. Without a MediaQuery, Incular
retains its host-viewport fallback.

### Fling veto

Both exact upstream cases passed. The native boundary case (:603)
vetoes one real drag overscroll notification at the trailing end and
processes an outward ballistic request without starting a stretch.
For :650 the native test first vetoes a leading pull, then flings
50 pixels from mid-scroll with timestamped pointer samples. The
gesture releases before reaching the trailing edge; only the
ballistic frames reach that edge and deliver its accepted
confirmation. The viewport's stretched geometry proves a veto is
not carried into the next activity.

### Held pointer direction

All three original cases passed. The native multipointer case (:931)
keeps four distinct pointer contacts active. The measured row moves
farther for each of the first three, reaches the cap, and stays there
with the fourth; releasing all contacts restores the original row
position and removes filtering. The viewport uses the tight 600 px
root constraint, as it does in the Flutter fixture.

The native axis cases (:1014 and :1092) track three real retained
render boxes. A 600 px pull anchors the first box, a 20 px reversal
preserves that anchor and near-maximum stretch, and a following 1200 px
reversal crosses to the opposite physical anchor. Releasing returns
all three to their exact original origins on both axes.

### Edge impact and recede

The three original cases passed. Native pointer samples reproduce
the 50-pixel flings, and the viewport runs its actual clamping
simulation. At the original sampling frames the three boxes satisfy
Flutter's coordinate bounds after impact at both edges (:1171 and
:1216), and all settle to exact untransformed positions. With just
15 pixels of content travel (:1273), turning the finger back to the
leading scroll position while the trailing stretch recedes keeps
its physical pivot, decays below a 1% scale delta at the next sample,
and returns all three boxes to their original positions.

### Release regressions

The last three original tests passed. The native high-friction
test (:1361) installs a real clamping ballistic factory with friction
0.94, drives the viewport with coarse 300 ms frames, observes an
edge overscroll velocity below 25 px/s, and verifies that the filter
clears and the boxes settle at their exact positions. Public
ClampingScrollSimulation can now be converted into the factory's
FlingSimulation without reconstructing or rounding its trajectory.

For :1412 and :1456, 50 timestamped 1 px moves reproduce the short
1000 px/s gesture before release. Native tests measure the actual
negative and positive transform strength from retained render
origins, checking that 51 ms of additional frames increase its
magnitude and that the geometry returns to its exact resting
position. All 24 pinned stretch registrations now have paired
evidence; backend-specific shader behavior is not inferred from
the transform fallback.
