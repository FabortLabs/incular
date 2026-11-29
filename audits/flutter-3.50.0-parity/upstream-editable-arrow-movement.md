# EditableText arrow movement

## Horizontal arrows and modifiers

The original mounted shortcut cases at
`widgets/editable_text_shortcuts_test.dart:946,964,974,986,1002,1017,1027,1039,1059,1091,1156,1541,1556,1576,1591,1612,1677`
passed across all 60 pinned platform expansions. The native harness
uses the same multiline text, 201 × 200 viewport, 10 px test font and
zero-width caret. It sends physical key-down and key-up to the focused
editor and checks the exact UTF-16 selection, text and focus.

- Left and Right at their document edges do not move past the text
  with any of the 16 Shift, Control, Alt and Meta combinations.
- Ordinary arrows move a caret by the previous or next character.
  For a range they collapse at the corresponding edge, regardless of
  which endpoint is the active one.
- Word and line variants instead start at the active endpoint.
  Non-Apple maps use Control for words and Alt for lines; the pinned
  macOS map uses Alt and Meta, respectively. Moving to a hard-line
  end puts the caret before the newline with upstream affinity.
- The mounted Android map is shared with Fuchsia. Separate adjacent
  native checks verify logical movement in RTL and mixed-direction
  text.

The retained implementation already matched these scenarios. All four
replay tests and the two adjacent RTL tests passed; no production
changes were required. This does not count web or vertical movement.

## Vertical arrows and page movement

The nine original cases at
`widgets/editable_text_shortcuts_test.dart:1224,1259,1288,1368,1397,1438,1461,1491,1520`
passed across all 52 pinned platform expansions. The mounted native
fixtures use a 201 × 200 viewport, physical keyboard events, and exact
UTF-16 selection, affinity and focus checks. They include every
modifier combination at the document edges, alignment of a single-line
editor, a changed layout or selection ending an existing run, and 98
consecutive movements through fractional-height lines.

When moving beyond the first or last line, Flutter changes the caret
to the document edge without discarding the run's desired column.
Incular previously lost the original column there. On the return trip
in the uneven-line fixture, Up landed at offset 11 instead of 10.
The run now lives with the retained editor's layout and survives a
cursor blink reset but not a committed value, selection or layout
change. A controller update before the next frame still cannot
produce an invalid native selection.

Page movement now measures travel between actual line baselines, not
the estimated number of average-height lines. An authored Flutter
probe independently checks the 200 px viewport and 10 px baseline
interval in the original fixture. The native PageDown sequence now
passes 4→82→78→2 with the expected affinities. Native comparisons run
with the pinned font registered separately on each test thread and
with the ordinary fallback font at the same measured height. The
baseline search avoids skipping an extra line at a rounded boundary.
