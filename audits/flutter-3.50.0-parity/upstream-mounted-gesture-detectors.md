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
