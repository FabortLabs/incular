# Status-driven transition builds

The pinned `widgets/status_transitions_test.dart:18` registration passed
unchanged. Native `StatusTransitionWidget` follows the status of a retained
animation. The mounted builder observes Dismissed, Forward and Completed
exactly once at their corresponding frames; intermediate values, repeating
Forward at the end, and stopping without a change of status do not rebuild.

Swapping controllers immediately rebuilds with the new status, keeps the
same child, and detaches the old controller. Starting the new controller
then rebuilds once. A native control also verifies that unmount releases
the subscription and that a self-ticking controller follows the same rule:
it reaches the endpoint at the exact duration, then completes on the next
sample without subscribing the builder to every value.

The exported Rust builder receives the current status directly rather than
requiring a Dart widget subclass. Independently read reactive values remain
ordinary Incular dependencies.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_status_transition --test flutter350_upstream_animation_controller \
  -- --test-threads=1
```

## Positioned transitions and successful interruption at the endpoint

Pinned `widgets/positioned_test.dart:43` passed unchanged. The native
runtime drives the same 10-second relative-rectangle animation. At
0, 0, 1, 2, 5 and 10 seconds the retained Stack child remains 10 × 10
and its actual local offsets are (10, 10), (10, 10), (17, 17), (24, 24),
(45, 45) and (80, 80). It is the same child at every sample.

At exactly 10 seconds its last position is visible, but the controller
is still Forward and its future is pending. Explicit
`stop_with_canceled(false)` completes that future exactly once without
changing status or geometry. The default `stop()` still cancels;
the additional native callback control test starts a separate reverse
run while completing the first and shows that the old stop does not
cancel the replacement. The four focused targets passed 16 tests.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_positioned_transition_clock --test flutter350_status_transition \
  -- --test-threads=1
cargo test --locked --offline -j1 -p incular-animation \
  --test flutter350_ticker_future_stream --test flutter_animation_parity -- --test-threads=1
```
