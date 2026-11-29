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
