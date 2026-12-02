# Retained preview brightness and descriptor updates

The Flutter scaffold originals `theming_test.dart:188,230` passed. Their
Material and Cupertino theme assertions are out of scope, so both sites are
recorded as partial rather than counted as complete pairs.

The authored `reference-probes/scaffold/preview_brightness_reference_test.dart`
executes Flutter's real preview scaffold but observes the inherited
brightness through a neutral custom theme and preview child. It compares
initial platform brightness, two actual toggle presses and their tooltips,
an explicit default that must not overwrite a manual selection, adoption of
a changed default after toggling back, fallback when removing a default,
and preservation of a manual choice while removing an explicit default.
The native version mounts an independent sibling, a neutral theme that reads
the effective brightness, and a child that reads the same inherited media.
It applies updated descriptors to the retained root and checks that the
child keeps its element identity and the sibling does not change.

This follows the pinned scaffold's value-based rule: changing the descriptor
adopts its new default only while the interactive value matches the previous
default (or, when adding an explicit value, the current platform default).
There is no permanent override bit. Switching back to the default allows
a later descriptor to change the mode.

## Theme wrapper order and absent-theme fallback

All four unchanged scaffold originals passed. The original assertions at
:126 and :160 compare concrete Material and Cupertino theme objects. The
neutral portion matches, but those original sites remain partial because
design-system theme objects and their default colors are not targets.

The authored `reference-probes/scaffold/preview_neutral_theme_reference_test.dart`
uses the pinned scaffold and two independent inherited values. Each theme's
`apply` sees the same ambient starting context. Once mounted, the outside
witness sees only the outer wrapper's accent; the preview child sees both
the accent and the inner wrapper's density. A sibling preview without a
theme factory still sees the ambient defaults rather than either override.
Light/dark values and darkness at the leaf are asserted on retained
rebuilds in both engines. The authored Flutter test and all nine Incular
`flutter350_preview_zoom_controls` tests pass.
