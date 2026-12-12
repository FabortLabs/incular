# Mounted gesture detector hit testing and drag coordinates

The five pinned registrations in `widgets/gesture_detector_test.dart` at
130, 174, 246, 274, and 303 passed, including all three button variants
for each tap case (13 runs). The native Runtime fixture sends real raw
press and release metadata for each variant.

* A default childless detector above a Listener is translucent: both see
  the press. Explicit defer reaches only the listener, explicit opaque
  only the detector, and explicit translucent both. The lower listener
  is actually hit behind the detector, not simulated by a callback.
* A childless detector fills the Center's loose constraints, while a
  child-present detector with a plain, unpainted Container defers its hits.
  Pointer controls verify primary, secondary and tertiary releases.
* Rebuilding with equivalent detector configuration retains both the
  mounted element and the actual render-object identity in each variant.
* A pan accumulates the updates from Flutter's three-segment diagonal
  motion. The last local position equals that accumulated movement, and
  adding the real 10px padding reaches the global end point (50, 60).

All four focused native tests passed. This backfills existing behavior;
no gesture production code needed changing for these cases.

## Pressure, held buttons, and shared timer ordering

The pinned registrations at :343, :478, :540, :582, :671, and :742
passed, including all three button variants in the tap-deadline and
long-press release cases (10 original runs). The native scenes attach
actual raw recognizer factories and use physical pointer metadata.
A force press starts above 0.4, updates through a pressure dip, peaks
above 0.85 once, and ends on release. It cannot take the arena after a
long press or a horizontal drag wins. Primary and secondary holds stay
independent, and raw long-press up waits for release on all three buttons.

Before the fix, a delayed 500ms frame processed the raw hold first,
discarding the mounted tap's already-due 100ms down callback and its
subsequent cancellation. Mounted timers now advance through each due raw
cutoff before the later raw recognizer can end that contention. The
mounted control checks the 50ms, 100ms, and 500ms branches for each
button. Five native press tests and 10 nearby raw semantics tests passed.
