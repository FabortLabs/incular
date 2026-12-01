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
animation, and rebound checks pass. Overriding movement to change how
the activity handles overscroll is a separate upstream case.
