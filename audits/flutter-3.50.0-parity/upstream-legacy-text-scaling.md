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
