# Hero return flight

Reference: Flutter 3.50.0, `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/lib/src/widgets/heroes.dart` (flight manifest, `start`,
and `_maybeStartHeroTransition`).

A controller can emit repeated notifications before layout and paint
republish the route's hero boxes. The previous two-listener-tick fallback
could therefore consume the entire wait on one frame and measure the
popped hero when its old layer was gone and its replacement had not
painted yet. Flutter starts after the route's frame; Incular now takes
its geometry from that same post-frame phase. The next frame paints the
overlay over both routes. Pop drives its geometry with the reverse of
the curved route animation; the shuttle builder still receives the
curved route animation itself. The entering hero supplies the push
curve, and the departing hero supplies the pop's `reverse_curve` (or
its flipped forward curve when absent).

| Exact existing frame scenario | Strict result |
| --- | --- |
| `navigation__hero__push_flight_navigator` | 25/25 match |
| `navigation__hero__pop_flight_navigator` | 47/47 match |

The previous absence at 416 ms is now a strictly matched shuttle. No
probe or tolerance changes. Interruption, gesture-driven pop, nested
navigators, and disappearing endpoints are separate cases; this result
does not verify them.

The original Flutter `Default Hero animation is fastOutSlowIn`
(`widgets/heroes_test.dart:732`) and `Default popped hero uses fastOutSlowIn
curve` (`:3400`) pass on the pin. Their Incular twins in
`flutter350_hero_regression` assert the same initial and terminal sizes
and quarter-step size progression; neutral route and widget hosts replace
the design-system surfaces. Additional native controls check center
alignment, actual paint, a linear push, a custom flipped pop, and an
explicit reverse curve.

## Interrupted push

Flutter's original `Pop interrupts push, reverses flight` (`:2013`)
passes. The neutral Dart probe and native
`flutter350_hero_interruption` agree on the cubic asymmetric path and
keep the in-flight shuttle mounted on the same element through the
breakpoint. Before the fix Incular switched to the home shuttle at
reversal. The native test now also ensures the overlay disappears
after the last reverse sample. A second, fully settled push and regular
pop now compares the separately created reversed-endpoint path in both
neutral harnesses. At 70% and 80% this ordinary pop follows the fresh
asymmetric tween instead of either corresponding interrupted position.
The Flutter variant uses a Material arc to distinguish the paths; the
paired neutral comparisons use the same cubic custom tween in both
frameworks without taking on design-system parity.

Flutter invokes its builder once per shuttle. Incular's existing
per-frame scalar builder API still invokes it on updates, but keeps the
same mounted shuttle and original builder over the interrupted reversal.
This known API difference is outside the pinned registration's geometry
assertions.

## Outlet-started page routes

The exact Flutter `Popping on first frame does not cause hero observer to
crash` (`:945`) passes. The Rust twin uses the public
`PageRouteBuilder`, pumps the new route at controller value zero, then
pops immediately and asserts the original route is restored without a
lingering leaving route or shuttle. The overlay now observes terminal
status even when reversing at zero sends no value update. Another native
case checks push and normal reverse geometry with a controller that
starts in the outlet, rather than starting manually before navigation.
The strict Hero and fade fixtures match both timelines (25 push frames
and 47 pop frames each) using `PageRouteBuilder` in both frameworks.

## Overlapping and redirected flights

Pinned :970, :1064, :1137 (Android and Linux framework variants), and
:1234 passed. The native cases use neutral mounted routes and compare
real shuttle geometry, paint, element identity, and cleanup. A push
interrupted halfway by a pop returns through the same shuttle, from
150 to 133.33 and then 100.33 shortly before it settles at 100. Two
overlapping pops followed by a one-hour gap leave only the home route
painted. Rebuilding the departing Hero away during a return does not
prevent the 100×100 destination from reappearing; this reproduces
the actual builder changed by the pinned test, despite its title.

On the previous public code, a new push during a pop removed the
original shuttle. Redirection now keeps that same overlay element.
Starting from 150 halfway through the return, the new 300 ms push
moves to 158.33 at 50 ms and 175 at 150 ms, without a jump. The
incoming route then paints normally and no old shuttle remains. These
geometry samples use a neutral linear tween, not Material route styling.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart \
  'Overlapping starting and ending a hero transition works ok' \
  'Hero push transition interrupted by a pop' \
  'Hero pop transition interrupted by a push (variant: TargetPlatform.android)' \
  'Hero pop transition interrupted by a push (variant: TargetPlatform.linux)' \
  'Destination hero disappears mid-flight'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_first_frame --test flutter350_hero_interruption \
  --test flutter350_hero_regression --test flutter350_navigator_hero_scope \
  -- --test-threads=1
```

## Custom rectangle tween and non-fullscreen Navigator

Pinned :1759 and :1881 passed. A neutral authored Flutter probe and
the mounted native checks sample all four rectangle components
within 0.001 at the launch and at 25%, 50%, and 75% in both
directions. The custom case uses an explicit nonlinear two-axis
path in place of the original Material arc; it verifies the Hero
callback rather than implementing the design system's tween. The
other case uses an ordinary linear tween under a Navigator mounted
with a ten-pixel left inset. The rect is transformed back into
view coordinates exactly once, and the shuttle is removed at the
end of each flight.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart 'Hero createRectTween' \
  'Hero createRectTween for Navigator that is not full screen'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe hero_rect_tween_coordinates_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_rect_tween_coords -- --test-threads=1
```

## Full curve matrix

All fifteen expanded Flutter cases for the three registrations
:782, :3483, and :3497 passed. Each registration expands through
Linear, Ease, LinearToEaseOut, EaseInOutCubicEmphasized, and
FastOutSlowIn. Native samples actual mounted and painted shuttle
geometry at 25%, 50%, and 75% for each curve in three modes: forward
push, explicitly configured reverse, and implied flipped reverse.
The expected progress values come from pinned Flutter, not from
an Incular method compared against itself. Width, height, and both
center coordinates agree to 0.001 logical pixels.

`hero_curve_quarter_samples_test.dart` prints the numeric reference
and Flutter's exact dynamic names, including the trailing space
in ThreePointCubic. Those names were used to run each five-case
pinned group without running the whole file.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe hero_curve_quarter_samples_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_regression all_five_pinned_curves -- --test-threads=1
```
