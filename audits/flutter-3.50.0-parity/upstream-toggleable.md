# Widgets-layer Toggleable

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/toggleable_test.dart`. All five
unchanged originals passed.

Incular now has a design-neutral controlled Toggleable that supports a
child builder or a custom painter. It supplies interaction state and
animations, without prescribing a border, size, color, or design system.
The native fixture paints a real custom delegate, checks that its ink is
the only rectangle, and verifies that no border is introduced.

Actual pointer taps cycle true → mixed → false → true, with one callback
per activation. The reaction controller keeps the pinned 100 ms default
and accepts a 250 ms override. A compatible keyed rebuild with a requested
400 ms duration retains the same element and the original 250 ms controller.
The fixture also holds a physical touch and verifies intermediate and full
radial paint, local down position, and cleared paint on release. The four
focused native tests passed.

The position controller uses a 200 ms timeline with direction-aware
curves, and the independent focus and hover fades use 50 ms. The
controllers use the retained widget's ticker policy and are disposed
together. The five case pairs do not imply migration of any design
system or that every custom painter chooses a radial reaction.
