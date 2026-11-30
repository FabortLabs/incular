# Observing only the requested ModalRoute aspect

Unchanged Flutter `navigator_test.dart:2325` and `:2463` passed.
The mounted native sequence taps A, B, and C, replaces covered B
with D, and pops C. D builds once while covered, and C's unchanged
settings do not rebuild it. The independent-aspect case only rebuilds
page 2 for its current-route changes, not page 1's unchanged canPop or
page 3 after it exits.

The native baseline did not invalidate any delegate that merely read
a modal property. Dependencies are now lazy and per route, with
separate sources for settings, isCurrent, and canPop. They fire on
actual changes, not animation frames. A first incoming build runs
before old current-route consumers when that distinction matters,
without changing the stack's normal paint, hit, or layout order.
Constraint-dependent LayoutBuilders still wait for actual layout.

Supplemental native controls verify same-key route renaming only
rebuilds the settings consumer, and adding/removing the root's local
history changes canPop without remounting. Four direct and 40 nearby
native controls passed.

## First, active and opaque

Unchanged `routes_test.dart:2430,2464,2498,2625` passed. Native uses a
separate mounted observer for each of first, active and opaque. It
observes true initially, pushes and settles another page, and verifies
the covered root has the same identity and did not rebuild for an
unchanged aspect. The route's opacity aspect is the presentation
property, not an intermediate animation sample. The lookup test
also resolves the actual mounted unit-result animated page.
Four direct and 13 nearby native controls passed.

## Pop disposition is a derived aspect

Unchanged `routes_test.dart:2532` passed. A native mounted observer
starts at Bubble, builds once when a real PopScope changes it to
DoNotPop, and stays idle when another route is pushed above it. A
second native case toggles two independent vetoes: allowing one
does not change the disposition, and allowing the last causes
exactly one new Bubble build.

The scope's mounted dispatcher observes the combined veto rather
than each guard independently. A veto masks canPop dependencies
until the disposition can actually change. Two direct and 18
nearby native tests passed.
