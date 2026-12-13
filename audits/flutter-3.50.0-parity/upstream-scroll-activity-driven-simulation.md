# Drive a scroll position with an application simulation

The exact Flutter `widgets/scroll_activity_test.dart:314` registration
passes unchanged. Incular's counterpart mounts the same 10 natural
100px rows in an 800×600 viewport and starts the same gravity
simulation (9.8px/s², zero start and velocity, a 1,000px completion
limit). The sample is at precisely 0px, 4.9px, and 19.6px on frames
at 0s, 1s, and 2s. No precomputed easing curve substitutes for the
application's trajectory.

`ScrollController::animate_with_simulation` drives the supplied
`Simulation` in absolute pixels using the regular scroll activity
and completion lifetime. The native tests also exercise a nonzero
origin, interruption by jump, reaching a mounted bound, an unattached
position, and reduced motion. For reduced motion the native policy
completes without sampling an arbitrary trajectory with no declared
instant destination.

All three focused simulation tests and 22 adjacent lifecycle, reentrant
animation, and rebound checks pass.

## Overriding the proposed move

The unchanged Flutter registration at :74 passes: a 100ms drive from
0px to 410px produces one overscroll at the 400px limit by default;
an application move override clamps to 400px and ends without emitting
overscroll. The native counterpart drives the same schedule in a
mounted list, applies the hook to a sample with live metrics, and checks
the exact attempted position, end offset, callback count, and future
completion. The mapped path omits only the unwanted overscroll.

Additional native controls verify that an outward attempt while
already on the edge still reports overscroll without an Update; a
custom curve can touch the edge and reverse without stopping; and a
simulation cannot overwrite a move made reentrantly by its own callback.
Seven focused simulation tests and 22 neighboring checks passed.

## Overscroll velocity on the terminal sample

The authored reference drives 0px to 410px in 100ms against a 400px
clamping range. At 99ms both engines report about 5.9px of overscroll
and 4,100px/s as the velocity. At 100ms both report exactly 10px
and zero activity velocity. Before the fix the native notification
incorrectly retained the 4,100px/s simulation derivative at natural
completion. The application movement callback still receives the
trajectory's derivative; it is distinct from the completed activity's
public velocity. Both Dart controls and 28 focused native tests pass.
The two authored controls add no upstream registration credit.
