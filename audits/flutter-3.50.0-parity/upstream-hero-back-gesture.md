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
