# Literal selection around placeholders and across bidi text

* `widgets/selectable_region_test.dart:4214,4265`: a mouse drag spans a
  real non-text placeholder. Control+C on Android, Windows, Linux and
  Fuchsia and Command+C on iOS and macOS each write exactly
  `w are you?Fine`, with neither an object replacement character
  nor text from the placeholder. Only the two literal ranges register.
* `widgets/selectable_region_test.dart:4314`: the mouse crosses from
  LTR into an actual shaped Arabic paragraph and then back into LTR.
  The native test follows the physical RTL caret but checks each
  logical paragraph range and the region-wide UTF-16 endpoints.

All seven pinned variant runs and 18 focused Incular tests passed.
