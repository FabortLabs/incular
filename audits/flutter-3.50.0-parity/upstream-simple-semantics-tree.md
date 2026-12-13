# Minimal accessibility trees

Both registrations in pinned `widgets/simple_semantics_test.dart`
(:11, :36) passed. The mounted native cases inspect the entire retained
semantic graph, including order, labels, direction, and actual layout:

- Centered LTR text is the only published leaf. With the pinned test
  font its rect is 84 × 14 at (358, 293) in an 800 × 600 view.
- A default WidgetsApp publishes the centered 10 × 10 label at
  (395, 295) through exactly two full-view nodes. These are the
  explicit navigation focus scope and the active route; neither
  becomes an extra focus action target. The label is a leaf.

The former app tree had two extra anonymous viewport nodes for
passive shortcut handling. The authored pinned
`widgets_app_semantics_shape_test.dart` also identifies the actual
focus scope and confirms the default shortcuts resolve to that same
node in Flutter. The native app keeps both passive shortcut handlers
in the keyboard focus chain, while using the navigation scope as
their semantic representative. Standalone shortcuts and registrars
retain their own semantic configuration. The default-app result does
not claim arbitrary custom-builder merge behavior when a caller
replaces or rearranges the navigation scope.

Both focused Rust fixtures and 30 adjacent navigation, activation,
builder, and shortcut tests passed.
