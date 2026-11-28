# RenderParagraph selection paint and registration

Pinned Flutter `ab2912035e160d9cad6306df307576da6128ebdb` and
`flutter350_paragraph_selection_paint` pair three registrations:

- `rendering/paragraph_test.dart:1061`: the mounted paragraph
  registers once and unregisters when its text is changed to empty.
  Its retained element is not replaced.
- `:1074`: before selection, no rectangle is painted. Real edges
  on the 14 px FlutterTest layout produce (14, 0, 56, 14)
  and (28, 0, 28, 14), with exact color `0xAF6694E8`. The
  selection rectangle precedes the glyphs in the actual picture.
- `:1144`: selecting the word hit at (7, 0) in `你好` changes
  the picture from unselected to a nonempty highlight of that color.

Previously the mounted paragraph kept a registration even when
empty and painted the same hard-coded blue for every selection.
It now resolves explicit paragraph color, then ambient
DefaultSelectionStyle, then Flutter's neutral `0x80808080`.
The pinned authored `paragraph_selection_color_test.dart` and
native picture regression confirm the live precedence without
losing selection content or changing the paragraph's geometry.
This applies to both normal and faded paragraph pictures and
does not change the standalone Incular selectable label style.

All 54 focused retained paragraph, lifetime, registry, and runtime
checks passed. Five of seven additional standalone selectable
pointer tests passed. The other two, for RTL edge clicks and
a wrapped-line partition, fail identically at the clean parent
commit under the same environment and are not attributed to
this change.
