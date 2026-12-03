# Sliver axis and geometry protocol values

All six pinned `rendering/slivers_helpers_test.dart` registrations
ran. The native cases pair all eight forward/reverse physical
direction mappings, default zero geometry, and both failures for
layout or maximum-paint extent violating the actual painted extent.
The typed validation error does not mutate those inputs.
The authored controls also exercise the pinned precision tolerance
and a supplied zero scroll correction.

## Constraint directions through copies and live layout

The exact pinned `rendering/slivers_helpers_test.dart:35` and `:58`
passed again. `flutter350_sliver_protocol_values.rs` now matches the
one-line description, copy equality/hash, changed numeric fields, all
five normalized-growth assertions, and the independent cross-axis and
user-scroll direction fields. Rust struct update is the counterpart to
Dart's `copyWith`. Like Flutter, changing the main axis alone does not
silently rewrite the cross axis. An authored control checks that a
same-axis pair fails validation and retains the diagnostic fields.

In paired authored Flutter and mounted Incular probes, a vertical RTL
viewport with a centered, padded reverse sliver delivered physical Left
to both children, with independent cross extents 789 and 800. An active
drag to scroll position 50 delivered Forward to the reverse-growth
child and Reverse to the forward-growth child. Dragging back to 15
exchanged those values. A cancellation and programmatic jump left both
Idle. The cross-axis value remained unchanged throughout. These are
observed layout inputs rather than inferences from scroll notifications.

Commands: pinned `run-reference-linux.sh upstream rendering/slivers_helpers_test.dart`
for the two named originals, plus `probe sliver_constraint_directions_test.dart`.
Focused native `flutter350_sliver_protocol_values` (10 passed) and
`flutter350_sliver_layoutbuilder_parity` (19 passed) ran serially.
