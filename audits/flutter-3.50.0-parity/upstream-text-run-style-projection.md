# Flutter TextStyle run-level projection

All four exact pinned Flutter `painting/text_style_test.dart`
registrations and fourteen focused native tests passed.

- :106: The existing copy, merge, apply and nullable interpolation
  fixtures now also compare the separate engine-facing text-run
  data. Sizes 10 and 12, weights 800 and 700, heights 100 and 123,
  color presence and leading distribution compare as typed values.
  The ordered diagnostic strings include the omitted fields.
- :340: Ordinary and package-qualified primary font names appear
  unchanged in the run. Package-only fallback lists preserve their
  namespace across copying and applying. Absent and explicit empty
  lists remain distinct.
- :400: The run borrows the ordered fallback list without replacing
  its first entry with the primary. Changing the primary or fallback
  independently is reflected in the same diagnostic order.
- :547: An unset background remains absent. The framework
  diagnostic for green agrees, and the projected run reports a
  default solid background paint with that exact color.

The projection borrows font names, lists and engine settings. An
optional scaler changes only a specified font size, not paragraph
defaults, baseline metrics or spacing. The default allocation test
still passes. The Rust descriptor supports solid text paint; this is
not a claim about arbitrary shader/stroke Paint objects or diagnostic
spelling of raw font feature and variation strings.
