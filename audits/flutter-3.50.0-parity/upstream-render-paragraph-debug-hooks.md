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
