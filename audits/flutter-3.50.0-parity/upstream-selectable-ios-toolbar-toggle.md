# iOS selection toolbar toggles on a tap inside existing text selection

`widgets/selectable_region_test.dart:3026` selects "How" by holding a
touch for 500 ms. A tap within its visual range closes the toolbar; the
next tap opens it. Both keep `0..3` and expose Copy and Select All. A tap
outside moves the caret to offset 9 and closes the menu.

The Incular regression first reproduced the inside tap incorrectly
collapsing the selection at offset 2. The corrected path tests the
retained visual selection bounds at release and remembers visibility
before transient dismissal on press. The pinned iOS Flutter reference
and all 27 focused Incular tests passed.
