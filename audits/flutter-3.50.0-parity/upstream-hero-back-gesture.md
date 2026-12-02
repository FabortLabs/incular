# Hero opt-in during a back gesture

Flutter's iOS and macOS framework variants of :2341, :2385, and
:3283 passed against the pin. The native tests drive the mounted
Navigator's start, move, commit, and cancel methods. Without both
Heroes opting in, the two endpoints remain in their normal routes
during the swipe and its committed animation. This includes a
one-sided opt-in, and ordinary non-gesture pushes still fly.

With both opted in and the previous route's geometry retained, the
first moved frame paints the shuttle instead of either endpoint. A
linear sample follows the change in route progress from 0.75 to 0.25,
moving from x=100 to x=40. Committing continues that same flight;
it does not start a second one. Two consecutive unmoved cancellations
leave the top Hero mounted and clean up the overlay. Canceling after
a partial move settles back to that same page.

The pinned platform variants are framework tests; the native probe
does not claim a physical iOS/macOS swipe, system-driver behavior,
or parity with a Material or Cupertino route style. All 24 targeted
native tests passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'Heroes do not transition on back gestures by default (variant: TargetPlatform.iOS)' \
  'Heroes do not transition on back gestures by default (variant: TargetPlatform.macOS)' \
  'Heroes can transition on gesture in one frame (variant: TargetPlatform.iOS)' \
  'Heroes can transition on gesture in one frame (variant: TargetPlatform.macOS)' \
  'Remove user gesture driven flights when the gesture is invalid (variant: TargetPlatform.iOS)'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'Remove user gesture driven flights when the gesture is invalid (variant: TargetPlatform.macOS)'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_user_gesture --test flutter350_navigator_user_gesture \
  --test flutter350_hero_first_frame --test flutter350_hero_interruption \
  -- --test-threads=1
```

## Dismissal and a single shuttle through the snap

Pinned :2433 (iOS and macOS variants) and :3081 passed. The native
dismissal test moves a real Navigator gesture twice, paints only
the shuttle, and restores only the original endpoint when canceled.

The new `flight_shuttle_builder_with_animation` takes a live curved
animation and builds its widget once, keeping the same mounted
shuttle through gesture updates and the committed snap. A single
test watches the real count go from one after the original push to
two on the drag, and keeps it at two through lift, snap, and
settlement. It also samples the same animation handle at 0.75 and
0.25 and checks retained element identity through commit. The
existing scalar builder remains compatible for applications that
intentionally rebuild a shuttle each frame.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'Heroes animate should hide destination hero and display original hero in case of dismissed (variant: TargetPlatform.iOS)' \
  'Heroes animate should hide destination hero and display original hero in case of dismissed (variant: TargetPlatform.macOS)' \
  'On an iOS back swipe and snap, only a single flight should take place'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_user_gesture --test flutter350_hero_interruption \
  --test flutter350_hero_first_frame --test flutter350_hero_regression \
  -- --test-threads=1
```

## Host Back cannot interrupt the entering route

Both pinned `widgets/page_transitions_test.dart:101, :171` cases
executed on their iOS and macOS variants. The native comparison uses
neutral PageRouteBuilder routes and sends the actual host Back gesture
packets to the mounted runtime. Before the fix, an interactive Start
was incorrectly accepted 100 ms into the 300 ms entrance animation.
The route now requires its entry animation to be complete before an
interactive swipe can take over. Rejected Start, Update, and Commit
leave the original progress, route identity, and user-gesture state
untouched. At rest the same left-edge input sequence follows 62.5%
gesture progress, commits once and returns to the previous page.

The other native check verifies that an ordinary push creates the
Hero shuttle, but an interactive Back swipe paints both default
endpoints without creating that shuttle. Canceling restores the
current route. Flutter's original gesture is recognized inside the
Apple transition builder; Incular receives host gesture packets and
does not claim that design-specific slide or its x/y offsets. Both
sites are paired architecture differences.

The ordinary Android fallback for a noninteractive Back commit is
unchanged, as are nested ownership and local-history behavior. All
57 focused route lifetime, gesture, Hero and Android back tests passed.
