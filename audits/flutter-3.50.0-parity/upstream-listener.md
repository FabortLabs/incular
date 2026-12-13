# Listener routing and coordinates

All eight original registrations in pinned Flutter `widgets/listener_test.dart`
passed. The focused Rust target `flutter350_listener_parity` verifies:

- Line 15: a touch down bubbles bottom → middle → top through a decorated subtree.
- Line 45: a buttonless touch move, after adding the pointer, emits exactly one hover.
- Lines 70, 136, 207 and 280: touch down/move/up and a fresh wheel signal
  report the expected global/local positions and deltas under translation,
  scaling, their combination, and rotation. The later matrix check
  also verifies the actual transform delivered to each callback.

The RenderPointerListener registrations at lines 353 and 376 are covered
in the [separate diagnostics comparison](upstream-pointer-listener-diagnostics.md). The separate
`listener_captured_transform_test.dart` pair checks transforms across a
retained reposition during an active press (G02 in the behavior audit).

## Actual hit-test matrix

The four pinned originals (:70, :136, :207 and :280) passed. A mounted
`Listener::on_routed_pointer` now receives the same raw values as the
existing callbacks and the actual planar global-to-local matrix. The native
test checks all six coefficients for each press, move, release and wheel
event. Rotation allows only floating-point rounding. The compact bare
`RawPointerEvent` is unchanged; regular callbacks do not carry the matrix.
The dispatch now clones the applicable callback rather than the full set.

The additional mounted regression moves a detector after its press. Move
and release keep the captured transform, while a wheel event at the same
point uses the new layout. Both pinned authored relocation variants and
23 focused native listener, signal arbitration, event-field and hover cases
passed. The older callbacks remain available without an API migration.
