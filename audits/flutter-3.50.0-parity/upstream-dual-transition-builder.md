# DualTransitionBuilder lifecycle and interruptions

All four unchanged `widgets/dual_transition_builder_test.dart` registrations
passed on pinned Flutter 3.50.0. The native tests mount an actual transforming
and fading widget around a stateful child and drive the runtime clock.
They inspect the laid-out child, world paint transform, and emitted alpha
group (rounded to eight bits, so half opacity is 128/255).

| Original | Native observation |
| --- | --- |
| Runs animations | Scale grows 0 → 0.5 → 1 while opacity stays 1. Reverse leaves scale at 1 while opacity goes 1 → 0.5 → 0. Only the tick after the exact 300 ms endpoint resets scale/opacity to 0/1. |
| Keeps state | The same mounted stateful child survives every sample, including the fully hidden endpoints and both settled states. |
| Interrupted forward | At the direction change and first resample scale stays 0.5; it then decreases to 0.25 and 0 while opacity remains 1. |
| Interrupted reverse | At the direction change and first resample opacity stays 0.5; it then rises to 0.75 and 1 while scale remains 1. |

Four focused native tests passed. No change to the controller or transition
builder was needed. The exact-endpoint rule is the same strict comparison as
Flutter's interpolation simulation.
