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

## Browser selection with Shift and arrows

The pinned web-only originals
`widgets/editable_text_shortcuts_test.dart:2041,2058,2075,2095,2115,2132,2149,2168,2187,2207`
run in headless Chromium with the Linux, macOS and Windows shortcut
maps (30 expansions). The Incular probe instantiates the actual
Wasm runtime in Chromium, registers the web host's Inter face, and
delivers browser keyboard events through a small test bridge to a
focused, laid-out editor. Both sides check exact selection offsets,
unchanged text and focus.

With selection enabled, Shift extends one character or visual line
without moving the anchor. The platform's Alt/Meta modifiers extend to
the line or document edge as appropriate. Previously, Incular also
extended the range with interactive selection explicitly disabled
(5→4 and 5→6). It now moves the caret to 4 or 6 without selecting.
The native regression also covers collapsing an existing reversed
selection when the flag is disabled.

The browser fixture compares the framework's keyboard behavior, not
browser-native text controls or GPU raster output. The engine and
renderer choice are unchanged. Both focused Rust targets passed
(31 tests).

## Browser selection during an active composition

The six pinned Chromium originals at
`widgets/editable_text_shortcuts_test.dart:2792,2816,2840,2864,2888,2912`
passed. They start with selection and composing range 0→3 and send
Shift+Arrow, Home or End. The browser framework must leave the text,
selection and composing range alone. Before the fix Incular changed the
selection for every chord, and Down and End could also clear composition.

The Web runtime now declines the default caret movement action while
the controller has a composing range and interactive selection is
enabled. This covers editing-client updates that do not mark each
keyboard event with the DOM's composition flag. The existing browser
shim still owns that flag's ordinary event routing. The change does not
disable these actions on non-web targets.

The original at :2816 is named Right but sends Left. The native Wasm
probe matches that input and has a separate true Right Arrow control.
An additional disabled-selection control shows that the guard does not
block permitted caret collapse in that mode. All 38 Wasm observations
(30 adjacent and eight composing) passed with the same focused editor.

## Browser paging and document edges on macOS

The eight original Chromium cases at
`widgets/editable_text_shortcuts_test.dart:2227,2256,2283,2314,2341,2369,2399,2427`
pass with the macOS shortcut map. The Incular browser probe uses
the original 464-character text, the SDK's fixed-metric fixture font
at 12 px, a 201 × 200 viewport, and an attached scroll controller.
The mounted maximum offset is 208 px.

- Plain Page Up and Page Down move exactly 160 px (80% of the viewport);
  selection stays at 464 or 0.
- Shift+Page Up preserves the base at 464 and moves the extent to 232;
  Shift+Page Down preserves the base at 0 and moves the extent to 238.
  The viewport moves in the same direction, to 192 and 16 px respectively.
- Plain Home and End move to the absolute scroll edges without moving the
  caret. Holding Shift also selects to the corresponding document edge.

All 46 focused Wasm browser observations passed, including the 38
adjacent arrow and composition checks. No production code changed.

## Browser paging and line edges on Linux and Windows

All 20 platform expansions of the twelve pinned registrations at
`widgets/editable_text_shortcuts_test.dart:2459,2482,2506,2529,2555,2579,2604,2628,2653,2685,2720,2752`
passed in Chromium. On these maps, Page Up/Down move a collapsed caret
or extend the original anchor with Shift, and the viewport moves in
the same direction. The retained probe recorded the page endpoints
at offsets 232 and 238 with scroll offsets 192 and 16 px.

Plain Home/End reach the current visual line edge without scrolling
the viewport; Shift preserves the base while extending the selection.
Windows Control+Home/End instead reach and reveal the whole document
edge. With Shift they cover 464→0 or 0→464, as the pinned tests require.

Some pinned tests read the existing controller length before assigning
the long fixture. Each focused Chromium batch also invokes preceding
original :2227 to seed that same value, without counting it again or
running the whole file. All 66 focused Incular Wasm observations
passed, including adjacent macOS and composition coverage. No
production code changed.

## Keyboard shortcuts owned by the browser

All 42 Chromium expansions of the fifteen pinned “Web does not accept”
registrations at :1753–:2022 passed. These tests dispatch framework key
events, not trusted browser-default editing. Flutter deliberately leaves
plain movement, the tested unshifted Alt/Meta arrows, Select All, and
clipboard chords to the browser. Its mock clipboard and controller do
not change during that isolated framework dispatch.

The matching Incular Wasm diagnostic explicitly uses the same
framework boundary and a synthetic window clipboard. Directly sending
those events to Incular moves or collapses the selection, selects
0→72, or changes the synthetic clipboard or text, depending on the
chord. All 42 observations show the ownership difference, with no
unexpected focus loss. They are recorded as partial mismatches and
add no paired credit. The ordinary 66-case browser replay still passes.

The shipped Incular web host uses an invisible textarea containing one
placeholder character; its regular keyboard route hands editing to the
retained editor, and trusted system paste already has a separate host
path. Turning off these actions at the runtime boundary would strand
that placeholder, not give the browser a real editable value. This
comparison does not say that real keyboard editing produces different
user-visible results. Trusted DOM event-to-editor comparisons are
still needed before changing that boundary.

Replay the diagnostic with
`INCULAR_WEB_EDITOR_DELEGATION_PROBE=1 bash native-probes/browser-editor-arrows/run.sh CHROME`.
Its PASS marker means all 42 differences were observed, not that their
behavior was paired.

## Modified navigation with interactive selection off

The authored `editor_disabled_movement_test.dart` compares nine
modified physical shortcuts on Linux, macOS and Windows without
interactive selection. On the same three lines, the word, line,
vertical, paragraph, document and page actions all move a caret
without expanding a selection. The exact offsets are
12, 14, 9, 17, 22, 4, 18, 26 and 22 from origin 13, with upstream
affinity at the line end and at the macOS document end only.

The mounted native test reproduced new ranges before the fix.
Now all directional commands use the editor's selection policy,
including Apple expansion and reversal actions. Ordinary actions
still retain their existing anchors when selection is enabled.
All 27 platform/chord combinations, 31 focused Rust tests and
66 adjacent Chromium Wasm observations passed. This authored
comparison adds no original-registration credit.
