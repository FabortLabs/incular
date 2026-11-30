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
