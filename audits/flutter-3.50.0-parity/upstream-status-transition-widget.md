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
