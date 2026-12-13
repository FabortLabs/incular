# Sliver prefix extents and real scroll positions

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/slivers_test.dart:752`, `:767`, and `:789`. The three original tests passed.

The mounted sliver builders receive 0 preceding extent on the first 150-pixel sliver and 0, 150, 300 across three slivers. On an actual controller jump to 100, the first builder now receives local scroll offset 100 rather than stale 0. The next sliver still has local offset 0, and the last keeps preceding extent 300 while it paints at global y=200. The mounted test uses a 300-pixel-high viewport to make offset 100 reachable; Flutter's fixed-offset render fixture does not need the shorter viewport.

A SliverLayoutBuilder now declares scroll-offset dependency because its closure can read the whole SliverConstraints. A covered cache still avoids relayout for delegates that do not depend on the offset. Focused Rust tests passed: 9 SliverLayoutBuilder and 10 viewport reveal cases. No full workspace tests were run.

## Uncounted prefix slivers

The pinned `widgets/sliver_constraints_test.dart:10` case passed. Two
150 px adapters lead a lazy, uncounted list. The last sliver receives
positive infinity for the preceding logical scroll extent until the
list publishes its real end. Previously the tail received Incular's
large internal seek estimate as if it were a known prefix.

Incular now distinguishes the logical prefix from the physical seek and
placement estimates. On a real jump to 14,850 px the list discovers its
100th row and both the direct and grouped native variants then deliver
the finite prefix of 15,300 px to the same downstream layout builder.
Padding and scroll coordinates keep using the existing finite placement
path. The grouped and finite-discovery checks are authored controls and
do not add upstream pairing credit.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_sliver_unknown_prefix --test flutter350_sliver_layoutbuilder_parity \
  --test flutter350_list_view_open_end_metrics -- --test-threads=1
```

## Layout wrappers preserve an unresolved extent

An authored probe on pinned Flutter observes infinity through a
LayoutBuilder and decoration, then 15,300 px after seeking to the real
end. When the list is hidden with retained state but without retained
size, only the two fixed leading adapters contribute: 300 px.

The native comparison exercises the same behavior plus ordinary clips,
zero opacity, and hidden widgets that explicitly retain their size.
Before the fix those wrappers could turn the internal estimate into a
reported bound. Rebuilding a sliver descriptor through an unchanged
lazy callback now retains its learned seek scale, so the real end can
still be discovered after a jump. It does not retain a guessed terminal
row across that rebuild. All 66 focused runtime and neighboring paint
checks passed. Wrapper results add no upstream registration credit.

## Parallel lanes and cross-axis constraints

Three authored pinned Flutter controls and their mounted Incular probes
check the prefix after a group of parallel lanes. Two 150 px adapters
precede the group. With one uncounted 100-row lane beside a finite 900 px
lane, the tail sees infinity, then 15,300 px after a real jump to 14,850 px
discovers the longer lane's end. This holds for both flex allocation and
a 120 px cross-axis constraint on the open lane. With both lanes finite
(750 and 900 px), the tail sees 1,200 px, not the sum of the lanes.

Before the fix the initial flex case reported approximately 644 billion
pixels instead of infinity. The cross-axis wrapper now relays its child's
extent status, and the group stays open while any lane is open. All 24
focused native tests passed. These controls add no registration credit.

## Animated opacity, semantics, and overlap wrappers

Three authored pinned Flutter controls repeat the resize-free jump through
a fully transparent animated-opacity wrapper, a semantic annotation, and
an overlap absorber whose child reports no pinned obstruction. All three
preserve infinity before discovery and publish 15,300 px afterward.
All three native controls initially leaked the seek estimate and now
match. Sixty-four focused native checks passed across the prefix,
sliver semantics, and nested scroll targets. These controls add no
registration credit.
