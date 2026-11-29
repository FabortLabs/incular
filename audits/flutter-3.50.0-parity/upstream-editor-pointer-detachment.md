# RenderEditable releases its gesture routes on detach

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

`rendering/editable_gesture_test.dart:17` ("attach and detach correctly handle gesture") drives a pointer down into an attached RenderEditable, verifies a PointerRouter route exists, detaches the render object, and verifies that the route is gone before pointer up. The original registration passed on the pinned Linux reference.

Incular's editor routes live in the retained frame runtime, not in the public raw PointerRouter. The native test confirms actual selection capture and a pending hold after mouse down, replaces the keyed editor without pointer up, then checks the old capture, controller binding, and pending frame deadline are gone. The stale pointer events cannot focus or select text in the replacement; a fresh down on the same pointer can still use the replacement. The original code failed at the frame-deadline assertion. The focused `flutter350_editor_pointer_selection` target passed all 14 tests after cleanup.

Teardown now clears deferred editor pointer state when its owner detaches or gives up built-in pointer selection, without canceling an editor merely parked for global-key reparenting or canceling a selectable label's independent hold. A hold removed during layout no longer requests a follow-up frame.
