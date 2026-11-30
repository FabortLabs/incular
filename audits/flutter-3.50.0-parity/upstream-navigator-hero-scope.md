# Inherited Navigator Hero controllers

Pinned Flutter `widgets/navigator_test.dart` :3385, :3461, :3536,
:3685 and :3727 all passed. The native scene exercises a mounted
Navigator and its nested child, then replaces a Navigator or swaps
the controllers on two simultaneously mounted siblings. Real push
callbacks record the route and predecessor; outgoing Navigators held
by an application stop notifying the transferred controller. The
swap preserves each mounted route element without replaying either
initial push. Two simultaneously mounted Navigators attempting to
inherit the same controller produce a deferred framework diagnostic
with both owners and the `HeroControllerScope.none` remedy.
`HeroControllerScope` hides the inherited controller beneath each
Navigator, without obstructing explicit new scopes for nested uses.

An additional native check inspects actual shuttle paint when the
controller is inherited rather than manually attached. It also
covers the zero-alpha first-frame path: flight endpoints are measured
from layout, before the destination has any published paint layer.
The existing interrupted flight now starts on time, retraces the
original tween with the same shuttle, and does not create a shuttle
if the page is popped on its first frame. Push/pop curves and the
bulk-removal source selection remain green. These are supplemental
checks, not additional upstream registration counts.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_test.dart \
  'hero controller scope works' \
  'hero controller can correctly transfer subscription - replacing navigator' \
  'hero controller can correctly transfer subscription - swapping navigator' \
  'hero controller subscribes to multiple navigators does throw' \
  'hero controller throws has correct error message'

cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_hero_scope --test flutter350_hero_regression \
  --test flutter350_hero_interruption --test flutter350_navigator_bulk_replace \
  --test flutter350_navigation_initial_focus --test flutter350_navigator_interrupted_pages \
  -- --test-threads=1
```

## Swapping a controller during a flight

Pinned `heroes_test.dart:505` passed. On the previous public native
code, replacing the inherited controller at 32 ms removed a shuttle
that was already painting: its live element went from present to
`None`. The mounted Navigator now owns the scoped overlay rather
than either controller, so a swap changes the observer but preserves
the same shuttle element and its paint until the route settles. A
subsequent pop verifies that the replacement actually drives a new
flight; no old controller retains the Navigator's subscription.
The explicit manually mounted controller API is unaffected. All
17 focused tests across Hero paint, interruption, scope, and bulk
replacement passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart 'Heroes still animate after hero controller is swapped.'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_regression --test flutter350_hero_interruption \
  --test flutter350_navigator_hero_scope --test flutter350_navigator_bulk_replace \
  -- --test-threads=1
```
