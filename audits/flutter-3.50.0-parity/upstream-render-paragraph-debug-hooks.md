# RenderParagraph debug and manual placement hooks

The remaining three exact `rendering/paragraph_test.dart` originals
passed on `ab2912035e160d9cad6306df307576da6128ebdb`. They are tracked
separately from the 44 paired paragraph cases.

- **:578, toStringDeep:** the test compares the exact dump of a detached
  Dart RenderParagraph, including missing parent data, constraints and
  size, Japanese locale, and the tree-diagram representation of its
  original TextSpan. The native mounted text diagnostics and resolved
  locale are already covered in their own cases. No detached object
  or exact detached dump is claimed here.
- **:1622, too many manual boxes:** the Flutter test invokes a protected
  layout hook with a manufactured box array unrelated to its span
  list. Native layout associates boxes and child IDs using the measured
  slot indices, including legal childless placeholder slots, and
  does not expose that array injection hook. A diagnostic parity
  counterpart is not established.
- **:1657, fewer boxes than children:** the native mounted ellipsis
  fixture in `flutter350_text_style_sources.rs` demonstrates that an
  unplaced child remains mounted and cannot paint or intercept hits,
  as it should with fewer retained boxes. This does not invoke the
  protected hook directly, so the exact case remains partial.

The earlier unsupported recognizer case is also partial. All 48
registered originals in this file now have a disposition: 44 paired,
two partial, and two open.
