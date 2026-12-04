# RenderParagraph selection commands

Seven exact pinned cases from `rendering/paragraph_test.dart`
passed against Flutter `ab2912035e160d9cad6306df307576da6128ebdb`
and the retained `flutter350_paragraph_selection_events` fixture.

- :1220 grows a character range (4,5)→(4,6)→(4,5).
- :1263 moves by whole words through the anchor: (4,5)→(4,7)→
  (4,4)→(4,0). The collapsed range still has an active caret.
- :1317 reaches the current explicit line's end at 11 and start at 0.
- :1360 reaches the document's two boundaries (31 and 0) and
  returns the next or previous result to the owning selection area.
- :1411 starts at the first or last paragraph position when there
  is no active range. Clearing removes both endpoints.
- :1460 uses the rendered selection edge's horizontal baseline to
  extend down to 25 and then back up to 15.
- :1517 starts on the first or last rendered line for a new
  directional selection and moves to the supplied horizontal point.

The native commands update the actual selection area controller,
including the directional UTF-16 range, status and selected text.
They use shaped positions for visual navigation and the text boundary
engine for logical movement. This batch targets ordinary mounted
paragraphs; it does not claim separate Flutter fragment identities for
each piece surrounding a WidgetSpan. All 11 focused command and
paragraph-selection paint tests passed.

## RTL and wrapped pointer fixture corrections

Both failing standalone pointer assertions reproduced on the clean
parent, before the selection color changes. The authored pinned RTL
probe confirms that a drag end outside the paragraph to screen-left
is treated as earlier in screen order and leaves a collapsed range
at the RTL paragraph's leading edge. A drag to the actual inside
left edge selects the entire Hebrew text. The native test now
checks both cases and still checks the selected two-character suffix.

The wrapped-line fixture now narrows the actual layout and derives
the partition point from its laid-out height. It no longer assumes
that y=34 is an inner line regardless of the host's font. The two
drags use the same interior hit and still assert a complete
partition with no overlap or gap. All seven native pointer tests
passed. These authored corrections add no upstream registration.

## Text fragments separated by a WidgetSpan

Pinned `rendering/paragraph_test.dart:1185` passed. The mounted
native paragraph registers its two nonempty text fragments, and
each responds to Select All with an uncollapsed selection, one
highlight rectangle and the correct selected string. No command
on a fragment can extend through the inline widget by accident.

The authored Flutter probe reads actual pixels: the interiors of
both selected text fragments show the expected opaque color, while
the middle of the reserved widget box stays white. Incular's real
paint list and selection geometry likewise contain two independent
rectangles with no coverage through the widget's box. In the
mounted native area, selecting the whole paragraph still copies the
inline child's visible text without exposing the replacement marker.
That rendered selection and the native clipboard representation are
tested independently.

All 58 focused native fragment, selection, paragraph, and registry
checks passed. The authored pixel and boundary controls do not add
an upstream registration.

## Directional selection through a 4×4 transform

The pinned authored directional probe holds global `dx=45` fixed while
moving the same edge on the first line, down one line, then back up. The
ordinary paragraph ends at 3, 15, 3. With positive perspective it ends at
6, 18, 6; negative perspective gives 2, 14, 2. A matrix that mixes x
with depth also gives 6, 18, 6 despite leaving the local XY paint plane
unchanged. The stationary start stays at offset zero in every control.

The old native affine inverse moved only three characters under positive
perspective. Directional selection now inverts the complete retained
paint matrix at the command's view-space baseline. This is not pointer
hit unprojection: a pointer must land on the rendered XY plane, whereas
the directional command explicitly supplies a point at world depth zero.
No original registration is added by this authored probe.

Both unchanged directional originals, all four authored matrix controls,
and 87 focused native checks passed.
