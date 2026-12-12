# RenderParagraph debug and manual placement hooks

The three exact `rendering/paragraph_test.dart` originals below
passed on `ab2912035e160d9cad6306df307576da6128ebdb`.

- **:578, toStringDeep:** paired diagnostic difference. The pinned case
  ran unchanged. The native test inspects the real retained root
  paragraph before its first layout: no parent or resolved geometry,
  the same full text, start/LTR, wrapping at box width, clip overflow,
  Japanese locale and unlimited lines. Reading the diagnostic twice
  does not perform layout. It now shows logical start and resolved left
  separately. After a real 400 × 120 layout, the same render object
  publishes its geometry; an update to RTL, a Hong Kong locale and
  ellipsis refreshes the snapshot. An inherited RTL end alignment
  resolves to left without losing its requested value. Incular reports
  an unlaid retained root rather than a detached Dart object, uses
  the locale's hyphenated spelling, and prints flat text instead of the
  Dart TextSpan tree. Sixty-four focused native checks passed.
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
registered originals in this file now have a disposition: 45 paired,
two partial, and one open.

## Text.rich and raw RichText own separate paragraphs

Two authored pinned Flutter cases mount a real 40-pixel WidgetSpan.
Updating its height between 20 and 24 pixels retains the child and
RenderParagraph when the descriptor type does not change. Switching
between Text.rich and RichText keeps the same geometry but replaces
the render object and any locally keyed inline child. A globally keyed
inline child instead keeps the same element through both switches.

Incular previously reused the same paragraph and local child for
both public descriptors. It now preserves their distinct types using
the existing inherited-versus-explicit text policy, without duplicating
layout. Both pinned cases and 33 focused native paragraph, diagnostics
and inspector checks passed. These authored cases add no registrations.

## Ellipsized inline children have no paint transform

The authored [pinned probe](reference-probes/test/ellipsized_inline_transform_test.dart)
lays out three inline widgets, with two placed and the last omitted.
Flutter zeros the omitted child's entire direct and ancestor paint
matrices. Its local origin projects to NaN, not to the paragraph
origin. Widening keeps the same child and restores a finite offset
near x=300; narrowing clears the transform again.

Incular already skipped that child's paint, hits and accessibility,
but reported an identity paint matrix for its retained subtree.
Now the omitted parent edge supplies a homogeneous zero. Coordinate
queries within the retained child subtree still work, and widening
restores the same child's position and visible glyphs. The common
case with no omitted children takes no additional ancestor walk.
The protected manufactured-box case at :1657 remains partial; this
authored probe adds no upstream registration credit.

The pinned probe and 64 focused native text, sliver, editor-overlay
and performance checks passed. No workspace-wide test was run.

The world-space rectangle query previously still fabricated a
20 × 40 box at (0,0) for a hidden descendant. The extended pinned
probe verifies that Flutter cannot project a finite rectangle until
the same inline child fits. Incular now returns no world-space box
for that subtree while preserving its measured 20 × 40 layout size.
Widening restores the bounds at the paint origin; narrowing removes
only the world-space box again. The pinned probe and 65 focused
native checks passed, including inspector and sliver controls.
