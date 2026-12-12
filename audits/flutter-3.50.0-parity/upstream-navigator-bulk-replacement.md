# Bulk removal, slide, and Hero source selection

All four group-qualified cases in pinned Flutter
`widgets/navigator_replacement_test.dart` pass. The original
previous-top paint remains visible at 100ms while the incoming
route slides in, then only the new route paints. Native checks
actual draw colors and the destination's moving geometry.

For the Hero cases, the bulk predicate keeps home and removes the
preceding /a. When /a has the Hero, the native destination
shuttle really paints and its measured x and y both lie strictly
between the source and destination at 16ms. Without a Hero on /a,
there is no shuttle: the destination stays at x=100 and slides
above y=100, even though the retained home route has a matching
Hero. Both cases settle with only the destination Hero paint
and the original layout position. These three registrations
are paired matches.

## Named route observer callback order

The unchanged `:47` original passed again. Its native counterpart
mounts an app-owned observer implementing `did_push` and `did_remove`
on the real RouteOutlet, and generates each destination through the
named route registry. Both original callback logs match exactly:
pushing /b names /a as its predecessor, both removals have no remaining
predecessor, and the later partial removal reports /b below the
removed /. The explicit active-route event is tested independently and
is not used to stand in for the push's predecessor. The test checks
mounted routes before and after each operation. Twenty-seven focused
bulk, named-route and observer-mount tests passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_replacement_test.dart \
  'pushAndRemoveUntil notifies appropriately' \
  'pushAndRemoveUntil triggers page transition animation for pushed route' \
  'pushAndRemoveUntil Hero transition triggers when preceding route contains hero, and predicate route does not' \
  'pushAndRemoveUntil Hero transition does not trigger when preceding route does not contain hero, but predicate route does'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_bulk_replace -- --test-threads=1
```

## Predicate boundaries, secondary motion, and mounted results

The five pinned :1360, :1520, :1576, :2543, and :3204 registrations
passed in Flutter. A mounted native tap on the top route now pops
the entire stack if the predicate never matches, without crashing.
This uses the imperative pop path rather than the guarded maybe-pop
path, which normally lets a root bubble instead of disappearing.
The matching-predicate case retains both its matching route and every
route beneath it, and Back reveals their original route identities.

The native secondary-animation port checks real translated geometry:
the initial page moves left when A pushes, and A still slides left
over its replacement even when the lower stack is removed.
The named-route semantics test checks the live scope, header and
route-name flags for Pages 1, 2, and 3 after actual pointer taps.
No departed route leaks a second heading.

Pinned :3204 now matches. The 300 ms push starts at 0, and at its
0.4 and 0.8 samples the outgoing top and incoming page are visible
while earlier retired pages stay mounted offstage. The outlet removes
only that committed batch when the replacement settles, never reviving
a route whose content had already unmounted. Back reveals the
original root. The authored pinned
`bulk_route_completion_before_unmount_test.dart` confirms that old
route results complete before their widgets unmount, in top-down
order. The native test checks those real results and mounted
lifetimes separately. Twenty-nine focused native checks passed.

The paired authored `interrupted_bulk_route_retention_test.dart` covers
a second bulk replacement before the first frame and after the first
replacement has already animated for 100 ms. Both pinned Flutter
variants retain the earlier offstage widgets until the newest push
settles. Incular now also carries the already-mounted retiring batch
across both interruption paths instead of disposing it when the first
replacement disappears. Neither variant adds an upstream registration.

## Registered restorable replacements

Pinned :2093 and :2144 passed. A registered named page or route factory
can now perform the same atomic bulk push, retaining its restoration
recipe and completing both real outgoing String waiters with null.
The native scene uses mounted taps to acquire those waiters and verifies
the matching predecessor survives. A separate control rejects invalid
arguments before the predicate runs and successfully round-trips the
resulting registered stack and its saved data. Twenty-one focused
native checks passed.
