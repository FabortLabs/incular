# SelectableRegion keyboard focus and nested editor precedence

The pinned originals at `widgets/selectable_region_test.dart:3690,3759,3826`
passed: four non-Apple targets, iOS and macOS, and four non-Apple
select-all variants. The native fixture uses the raw design-neutral
EditableText, not Material decorations.

A region with an explicit FocusNode can now take primary keyboard
focus before any mouse press. With the nested editor focused, Ctrl+A
or Cmd+A selects the editor's 21 characters and none of the surrounding
paragraphs. After transferring primary focus to the region, the same
shortcut selects its paragraphs without modifying the unfocused editor's
unset selection. A separate mouse-free fixture selects all three
paragraphs and their exact 42 UTF-16 code units. The additional Ctrl+C
and Cmd+C control copies the region's selection with equivalent focus.

The region's focus owner does not add an accessibility node solely for
keyboard control, matching the pinned `includeSemantics: false` scope.
Eight focused native clipboard/selection tests and eleven adjacent
shortcut-precedence/focus-navigation tests passed.
