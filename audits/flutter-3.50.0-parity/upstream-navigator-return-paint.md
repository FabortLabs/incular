# Repainting a covered route on return

The pinned `widgets/navigator_and_layers_test.dart:28` passes.
The native scenario uses two maintained, opaque PageRouteBuilder
routes with the same default 300ms transitions and an identity
transition builder, not a synthetic fade or a no-transition route.
The home subtree has two nested real repaint boundaries and a
stateful child that alternates between two custom painters.

The original sequence matches the native painter calls at every
checkpoint: left once on initial mount, neither painter while the
second route settles and covers home, right once after popping
the second route, then left once after the next visible state
change. Both sides drive two animation pumps for the push and
pop; native additionally checks completion and dismissal status,
the retained element's identity, and the presence and absence of
the painters' distinct recorded colors, not merely the callbacks.

A second native test inserts one extra frame after the hidden
state update, before popping. That frame cannot paint either
home painter or consume its pending redraw. The same element and
latest content reappear after the pop. The adjacent retained
route removal scene also passed. This adds one paired original
registration; the extra hidden frame is a control.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_and_layers_test.dart 'Do we paint when coming back from a navigation'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_return_paint --test flutter350_navigator_remove_scene \
  -- --test-threads=1
```
