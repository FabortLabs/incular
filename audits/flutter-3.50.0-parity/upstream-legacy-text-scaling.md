# Legacy and modern text scaling

Seven unchanged registrations in
`widgets/text_scaler_backward_compatibility_test.dart` pass on pinned
Flutter. The native counterparts exercise equivalent properties and
the resulting layout, not just API names.

- **:13:** Resolving a 14px run at factor 2 gives a 28px font while
  the source style and letter spacing remain unchanged. The native
  run's typed size replaces reading that field from Dart's debug text.
- **:21:** A legacy factor of 42 becomes the linear scaler. Setting
  the modern scale to 12 and then the legacy factor to 10 updates both
  views of the policy and invalidates the previously measured geometry.
- **:67, :106:** Both the scalar and the modern scoped constructors
  expose factor 4 and a linear policy to descendants. Outside the
  scope the legacy factor is 1 and the modern policy is system-derived.
- **:180, :192, :203:** RichText, Text, and EditableText all shape
  actual 20px glyph runs from an explicitly 10px style at factor 2,
  including the right-to-left editor inside an unscaled media scope.

Seven focused compatibility checks and three neighboring system
scaler checks pass.

## Copies, precedence, and live relayout

The five remaining unchanged registrations in this file pass on pinned
Flutter. Native comparisons cover the following:

- **:47:** Replacing a captured media snapshot's scalar with 42
  exposes 42 and a linear 42 policy; overriding that snapshot with
  no scaling exposes 1. Unrelated brightness and device scale fields
  and the original snapshot are unchanged.
- **:40, :59:** Flutter rejects simultaneous legacy and modern
  arguments both in construction and in `copyWith`. The Rust API
  instead takes one stored environment and an explicit replacement
  policy. It accepts a previous non-default scalar and exposes only
  the replacement, including when the factors differ. These are paired
  differences, not Rust tests of matching Flutter assertions.
- **:141, :163:** On each retained native render object, changing from
  1× to legacy 3× to modern 4× paints 10px, 30px and 40px glyphs.
  The editor keeps focus, preserves its collapsed selection at
  offset 3, and repaints a taller caret on each scale change. These
  are partial matches: the native API updates the retained objects
  from declarative widgets instead of offering Flutter's public mutable
  RenderEditable and RenderParagraph setters.

All ten focused native tests pass. All 12 original registrations in
this file have a recorded disposition.
