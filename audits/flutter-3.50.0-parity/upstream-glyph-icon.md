# Font-backed widgets.Icon

Scope: pinned `packages/flutter/test/widgets/icon_test.dart` at :190,
:202, :214, :230, :242, :259, :274, :300 and :421. Both focused Flutter
reference runs passed. The native target is `incular-widgets --test
flutter350_glyph_icon`.

Incular keeps its existing vector `Icon::new(path)`. `Icon::from_data`
uses the same retained rich paragraph, text shaping and wgpu glyph
rasterization as ordinary text. It does not add Material or Cupertino
icon sets.

| Scenario | Native verification |
| --- | --- |
| Explicit family, weight and fallback families | Inspect the mounted text run’s primary family, weight and ordered fallback names. Package-qualified fallback names are checked in a separate native case. |
| Vertical metrics | The rendered text style sets height to 1.0 with even leading and does not inherit the surrounding text style. |
| Label with and without glyph data | The semantic tree exposes exactly the requested label, without exposing the underlying character; a null icon has no text render object. |
| Label update | The mounted paragraph element and render object both survive a change from no label to a label. |
| Metadata | Values compare and hash by icon metadata and display the original padded hexadecimal form. |
| Zero area | A tight zero-area parent leaves the icon with zero bounds and painting succeeds. |

Additional native checks inspect the actual `GlyphRun` display-list
command: the inherited theme opacity multiplies the explicit glyph
color, and text scaling resizes the box and painted glyph exactly
once.
