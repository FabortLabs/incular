# Multi-child layout queries, invalid child counts, and live relayout

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

Nine exact original Flutter registrations passed. Initial loose
800×600 constraints, delegate box 200×300, and child sizes
150×100/100×200 match (:164). Changing preferred size also
matches and zero-area parent clamps the result to zero (:229,
:435). Nested layout (:205) compares independent repeated slot
IDs with separate Rust delegate descriptors, rather than Dart's
same delegate object; partial.

The replacement must decide whether relayout is needed (:182).
As in the single-child case, Rust instead asks the old receiver
((1,2),(1,3)). The replacement never sees either request and
the true request does not relayout.

Flutter rejects laying a child out twice or omitting it entirely
(:320, :388, :410), but Rust accepts both. The duplicate layout
can overwrite 150×100 with 100×90. An omitted child quietly
receives zero size, for both the one- and two-child omissions;
these are one shared fallback. These tests verify rejection or
accepted layout, not exact Dart diagnostic text.

The listener-driven case (:257) is partial. A shared retained
size changes from 100×200 to 150×240, but without replacing
the descriptor Rust keeps the stale size. A replacement with
new state works. Rust has no equivalent public relayout Listenable.
See `flutter350_multi_child_layout_parity`.

All four remaining original invalid-input registrations also pass
on pinned Flutter. Trying to lay out or position nonexistent ID 1
(:308, :351) raises the typed Rust missing-ID diagnostic. Negative
maximum constraints (:332) are rejected at Rust construction even
before layoutChild; Flutter reports them at the layout call. These were
initially partial; the later recovery checks below pair them as typed
diagnostic differences. At this earlier revision only, an unlabelled
child (:363) was accepted and silently laid out as 0×0, unlike Flutter's
rejection. The current slot validation below also closes that fallback.

## Current replacement delegate direction

The replacement instance, not the previous one, receives the relayout
question. A no-relayout result preserves the measured geometry but still
installs the new instance, so the next comparison sees that replacement.
The exact single-child :121 and multi-child :182 originals both passed
on the pinned SDK. The two focused native counterparts and eight adjacent
custom-layout checks also passed.

## Current child-slot validation

Pinned :320, :363, :388 and :410 and the native counterparts now reject the
same invalid layout operations. A repeated measurement returns an
`AlreadyLaidOut` error (the infallible call rejects it); the first measured
size is not overwritten. A child without a LayoutId is rejected before the
delegate runs. Omitting one or several named children returns an error with
the affected slots, in child order, rather than placing zero-sized children.
These compare invalid-operation behavior and reason, not Dart's formatted
diagnostic tree. Eighteen focused native tests passed; the separate live
relayout case was not part of this batch.

## Current live relayout

The delegate can now supply a `LayoutRelayout` signal. On :257 the same
retained delegate changes its size from 100×200 to 150×240 after a signal,
without a descriptor replacement. Both the pinned original and the native
counterpart pass. An authored Flutter/native single-child probe also verifies
that replacing a delegate can keep the current geometry while unsubscribing
from the prior source; only the new source triggers the later layout.
The three focused custom-layout targets passed all 24 native tests.

## One delegate shared by nested layouts

Pinned :205 passed again. The native public shared-delegate constructor
uses one actual retained delegate for the outer and inner layout.
Each invocation has an independent child ID map, even when both
use 0 and 1. The nested callback returns the exact inner leaf sizes
150 × 100 and 100 × 200 to its own view; the resumed outer callback
gets 200 × 300 and 100 × 200. Both see the correct loose constraints
and reject a nonexistent slot. Reusing the same mounted configuration
keeps its cached layout without calling should-relayout. All 23 focused
native layout checks passed. This replaces the earlier partial case
that used two separate delegate instances.


## Recovering from an invalid request without touching a valid slot

The three error-control originals :308, :332 and :351 ran unchanged.
The existing native direct calls reject an absent layout or position ID
and reject invalid constraints. The companion mounted native check catches
each typed error, then lays out its one valid child exactly once at
73 × 42 and places it at (313, 169) in the window. Neither the missing
position request nor invalid constraints can leak into the valid child.

The missing-ID errors are typed rather than exact formatted Flutter
diagnostics. The negative size bounds are rejected by the native
constraints constructor rather than the later layout call. These are
paired interface differences; all 16 focused native checks passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/custom_multi_child_layout_test.dart \
  'performLayout error control test layoutChild on non existent child' \
  'performLayout error control test layoutChild on invalid size constraint' \
  'performLayout error control test positionChild on non existent child'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_multi_child_layout_parity -- --test-threads=1
```

## The frame after a failed layout

An authored pinned probe measures and places a valid child, then aborts a
real layout frame by trying to position missing ID 1. Notifying the same
delegate after correcting its state resumes layout. Both backends keep
the original child and render identity, then place the corrected 73 × 42
box at (313, 169). The native child also records its actual white
rectangle at the corrected size and retained-tree invariants pass.
The error presentation differs; the authored check adds no upstream
registration. The pinned case and 22 focused native tests passed.
