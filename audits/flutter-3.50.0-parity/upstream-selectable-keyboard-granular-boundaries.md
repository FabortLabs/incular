# Region keyboard selection across word, line, and document boundaries

`widgets/selectable_region_test.dart:4800,4937,5130` compare the
platform-specific Shift chords for word, line, and document extension.
Extending and reversing moves the same active edge, including past
paragraph ends and past the original anchor. Retired fragments report
their collapsed range at offset 0, without painting or adding clipboard
content. A fresh pointer selection clears those fragment-local carets.

The pre-fix run lost the collapsed range in the second paragraph.
All 18 pinned Flutter platform variants passed, as did 31 focused
Incular runtime and seven widget selection-lifetime tests.
