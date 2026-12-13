# Linux NumLock and text editing

The pinned locked and unlocked Linux keypad registrations both passed.
They use an action spy outside the editable target and assert intent
types and flags. Incular now exercises that same mounted action-scope
path above the inactive editor. With real hardware lock transitions,
the two native controls check all 14 plain and Control chords in each
state: character, word, paragraph, line and page movements, including
direction and collapse flags, plus forward character and word deletion.
The wrong Shift state does not dispatch; the parent retains primary
focus and the child editor stays unchanged.

An additional paired Flutter probe toggles NumLock with physical key
events. With NumLock on, keypad 6 without Shift leaves the caret at
3, while Shift extends to 4. After toggling off, keypad 6 moves the
caret to 4 without Shift; Ctrl+keypad moves or deletes a full word.
Incular previously moved the caret on the first unshifted key despite
its hardware lock state being on. Both the editable and read-only
selectable paths now use the observed lock state for shortcut
resolution. The original physical key event is unchanged, so callbacks
that bind the original flags still work.

The 19 native text-shortcut checks and seven focused lock/shortcut
regressions passed.

## Unlocked keypad moves the real editable caret

Exact pinned registration **823** passed on Linux. The native focused
editor contains `Flutter`, starts with the collapsed caret at offset
7 and unlocked NumLock, and receives a complete keypad 4 key pair.
The caret moves left to offset 6; neither the key-up nor the digit
changes the text, lock state, or focus. This registration pairs
separately from the action-spy cases and from the browser-only case.
