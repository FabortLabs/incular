# Design-system fixtures under the painting library

The selected parity scope excludes Material and Cupertino features,
not every test that happens to mount a Material or Cupertino app
around a neutral widget. These painting fixtures specifically assert
the excluded controls' internals, so they are accounted for without
adding a native parity claim:

- `colors_test.dart:745` compares the MaterialColor swatch.
- `system_fonts_test.dart:92,114,142` inspect Cupertino date/time
  picker column widths, label metrics, and invalidation.
- `system_fonts_test.dart:173,200,245` inspect Material range-slider,
  slider, and time-picker rendering internals.

System font refresh for neutral paragraph, editable, banner, and
scheduler behavior is tracked independently in
[the system font comparison](upstream-system-font-notifications.md).
