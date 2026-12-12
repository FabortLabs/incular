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

## Variable font settings

In the pinned Icon suite, the default four settings are ordered as
`FILL=0`, `wght=400`, `GRAD=0`, and `opsz=48`. The focused native suite
asserts exact tags and values in the actual retained paragraph. Explicit
icon options override the corresponding theme settings. The original
six invalid fills, weights and optical sizes trigger debug assertions.
Incular’s supplementary `IconData` axes survive without duplicating the
standard tags. A separate test uses Flutter’s pinned variable test font
to verify that a weight edit preserves the glyph and font face, but
changes the normalized font location handed to the painter.

The foreground case at :392 is covered by the Clear path below. It
checks that an explicit paint takes the place of a plain text color.

## Directionality

The additional pinned `glyph_icon_direction_test.dart` probe checks five
combinations of ambient direction, explicit direction, and
`IconData.matchTextDirection`. Mirroring is a center-aligned horizontal
reflection in RTL only, keeps the 24-pixel square, and does not transform
hit testing. Native assertions inspect the retained text direction,
transform, and actual paint commands. Both implementations report a
missing direction even with null glyph data, and accept an explicit
direction instead. These two probes add evidence, not registration counts.

## Inspector metadata

The pinned `widgets/icon_data_test.dart:10` passes. The native
`flutter350_icon_data_diagnostics` target serializes an existing
`IconDataProperty` as `valueProperties: {"codePoint": 101010}` and
omits that field for null data. It also verifies the specialized node
type and inspector delegate ordering and the compact view's omission
of specialized metadata.

### Clear coverage evidence

The focused `glyph_icon_clear_pixels_test.dart` probe finds fully
covered pixels, partial edge pixels, and untouched background in a
pinned 80 × 80 Flutter icon. With icon opacity .5, Clear still removes
exactly the glyph's coverage from an opaque backdrop.

The focused native wgpu readback in `flutter350_glyph_icon_clear_pixels`
shows that an opaque glyph used as a destination-out mask produces the
same coverage rule, with at most one alpha-byte difference and no
changes away from the glyph.

The wgpu renderer also supports a direct glyph-mask clear draw. It reuses
the normal glyph atlas, clip coverage, and painter order and multiplies
the destination by one minus glyph coverage. It uses a separate lazy
pipeline only when requested, not an offscreen rectangular clear. The
native readback compares the direct path to the isolated mask at every
pixel.


The public glyph icon Clear setting now uses that draw. The resolved
`TextStyle` stores the opacity-adjusted foreground paint with no explicit
plain color, matching the pinned :392 assertion. A whole-frame native
readback confirms the public icon matches the direct draw. The reference
and native probes also show a shadow outside the glyph while the
foreground still clears the correct coverage. Native paint tests verify
sharp shadow order and mixed foreground modes in adjacent spans. Only
source-over and Clear are supported by this glyph API now; other blend
modes return an explicit error rather than a different visual result.
