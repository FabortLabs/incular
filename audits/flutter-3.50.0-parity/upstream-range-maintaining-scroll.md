# Pinned Flutter range-maintaining scroll behavior

The exact pinned Flutter tests were run from
`widgets/range_maintaining_scroll_physics_test.dart`. The native
cases drive actual pointer events, retained layout, and ballistic
frames in `incular-widgets --test flutter350_range_maintaining`.

## Shrinking lists with live or idle input

The idle and held-drag cases (:59 and :106) produce the same
numerical ranges and offsets. The collapsed list begins at
0..100 and the first expanded estimate reaches 1800 before the
second child is measured. Two drags settle the measured range at
0..900 and the position at 900. After a shrink the intended result
is 100, not zero. With a held drag, the activity stays alive, no
ballistic starts, and a 50 px reversal moves to 50.

Previously, a reconstructed lazy delegate could publish a provisional
600 px content extent and clamp to 0 before the actual measured
700 px extent reached the observer. When an otherwise in-range
position appears beyond a reduced estimate, Incular now probes the
reachable layout before committing the smaller range. A measured
range still clamps normally. The probe is not used for ordinary
scrolling, PageView reflow, or shrink-wrap layout. Existing keyed
transfer and activity tests cover nearby paths.

With leading overscroll and a competing tap (:169), the position is
-500 on release, remains in ballistic motion through list shrink,
and settles to exactly 0 with min=0 and max=100. The drag is not
misdelivered to the tap handler. Native compares the application
activity and geometry rather than Flutter's private type names or
its semantics-only pumping bookkeeping.

## Viewport size changes

After animating to page two, increasing viewport width from 600 to
800 moves the actual centered child by exactly +100 horizontally.
It stays on page two and does not move vertically (:238).

A 200 to 220 px viewport-height change while the child is
overscrolled keeps the child's world rectangle unchanged (:251).
The scroll policy now preserves an intentional out-of-range offset
even if only the viewport dimension changes and both extents stay
equal. If the range shrinks instead, the distance outside either
edge is preserved using that edge's old and new bounds.

## Inserting and removing content during overscroll

The original :291 case passed in pinned Flutter. Native input reproduces
both held gestures. Inserting a 100 px row keeps the first row's precise
geometry and changes relative overscroll by -100, without starting a
rebound at release. Removing the row during the next overscroll keeps
the 50 px excess and restores the first row to its earlier rectangle.

The pinned `range_maintaining_rebound_test.dart` probe records the actual
test-view DPR of 3 and the offset after each 100 ms pump. Both engines
sample 50, 18.575114, 6.900628, 2.563574, 0.952364, 0.353802, and 0 px
before stopping. Native built-in release and ballistic policies now
take the tolerance from the supplied position metrics rather than
reusing the widget descriptor's default DPR of 1. The old version
stopped after five pumps rather than seven physical samples.

At rest one scheduling difference remains: Flutter requests one more
non-scrolling frame and Incular requests none. The native Runtime test
enables semantics and checks frame demand, not just the spring's
completion. Before the fix, an opted-out automatic scrollbar could
keep requesting frames after motion had stopped. Disabled or unusable
overlays now clear their fade/timer work, and the visible scrollbar
tests still pass. The :291 registration is paired-mismatch for the
one rest-frame difference, with matching geometry and motion.

## Shrinking content during an outward clamping fling

The pinned authored box and fixed-row list use the same physical touch
samples. Both are at about 71.546 px when the trailing edge shrinks to
20 px. Flutter's single-child box viewport corrects its pixels to 20
during layout, before scroll physics applies the dimensions. Its later
frames stay there. The sliver list instead keeps the live sample on
the shrink frame and uses a spring: the next sample is strictly between
that sample and 20, and the original notification bracket ends once at
20. Neither case creates a second Start.

Before the fix the native box retained the out-of-range live sample.
The list kept the correct resize-frame sample but dropped its motion
without returning to the new edge. Native now distinguishes the box
resize correction from the sliver position policy, and retargets the
regular stock clamping fling when the layout changed its bounds without
overwriting its pixels. Unrelated position writes still invalidate the
old driver, and compatible controller transfers preserve its bracket.
Custom simulations and page snapping do not take the new local-fling
path. The authored probe adds no original registration credit.
