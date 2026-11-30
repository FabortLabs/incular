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
The :161, :245, :285, :327 and :422 cases now pair the original reference
geometry and native pixel evidence. The :508 RTL case also has native
coverage but its exact upstream registration is tracked separately.
