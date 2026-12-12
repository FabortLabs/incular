# Design-neutral slider semantics

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/slider_tester_test.dart`.

The Flutter helper is a 200 × 36 box with explicit Semantics callbacks,
not the Material Slider. The native fixture uses the same geometry and
public Widgets-layer Semantics. It verifies the real
semantic bounds, current/next/previous percent strings at 50%, 0% and
100%, and the actual mounted runtime's Increment and Decrement action
delivery. Incrementing 50% moves to 60%; decrementing it moves to 40%;
95% increases to 100% and 5% decreases to 0%. The rebuilt value stays on
the same semantic node.

The 10% step and clamping are policies supplied by both fixtures, not
claimed defaults of an Incular slider control. The audit compares how
the framework retains, exposes, and invokes the supplied semantics.

## Design-neutral checkbox

The five unchanged `checkbox_tester_test.dart` originals passed.
The paired native fixture supplies an explicit 18 × 18 visual inside a
48 × 48 hit target and routes actual taps through the Widgets-layer
Toggleable. A tap outside the visual but inside the target changes the
value once. A disabled control is unchecked and explicitly disabled in
the retained semantics tree, rejects accessibility activation, and
does not change after a physical tap. In tristate mode the same widget
reports checked, mixed, then unchecked on successive taps.

The 18-pixel visual, 48-pixel target, and border are requested by the
custom fixture; the neutral Toggleable does not impose them. Both
slider native tests and both checkbox native tests passed, against
seven and five unchanged Flutter cases respectively.
