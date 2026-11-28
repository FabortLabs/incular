# Selection callbacks report the exact keyboard-selected text

`widgets/selectable_region_test.dart:6324` starts at "w ar", extends
and retracts character by character, then changes paragraphs with
vertical arrows. The callback reports the exact plain text after each
action, including `w are you?Good, an`, the complete trailing
paragraph, and finally `Ho` after reversal past the original anchor.

The Incular test observes actual callback deliveries, not a polling
snapshot, and checks there is one delivery per changed key action.
The pinned Flutter reference and all 33 focused Incular tests passed.
