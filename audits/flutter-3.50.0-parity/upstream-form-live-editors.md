# Live editor coordination and form lifetime

The unchanged pinned `widgets/form_test.dart:538,720,828` passed, and
all 22 focused Incular runtime form tests passed.

- **:538:** Two mounted editors in a scrolling form share validation.
  Real pointer and keyboard input changes the first value to `Test`
  and then the empty string. The second field's validator sees the
  current first value and displays the corresponding real error node.
- **:720:** A focused editor starts empty, takes the first external
  controller (`Foo`), then moves through `Wobble`, `Wibble`, `Bar`,
  and `Xyzzy` through both controller writes and user input. Updating
  the removed first controller to `Plugh` leaves the current field
  unchanged and emits no form notification. Removing the second
  controller takes an independent editing snapshot, and the final
  `Plover` edit does not update either former controller. The focused
  element and registered field stay mounted throughout. The neutral
  Rust API explicitly rebinds the registered field and its editor.
- **:828:** Removing the focused invalid field revokes its live form
  registration. Its prior value is saved once, and subsequent reset,
  save, and validation succeed without invoking the removed field or
  leaving keyboard focus on it.
