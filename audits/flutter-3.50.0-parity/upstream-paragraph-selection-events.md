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
