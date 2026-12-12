# A contradictory modifier-down packet must not dispatch

The pinned original in `services/raw_keyboard_test.dart:859` sends Windows
virtual key 16, scan code 42 and a zero modifier mask through the legacy key
channel. Flutter inserts left Shift, reconciles the modifier mask, then
asserts before delivering a key-down if no keys remain pressed. The original
ran on the pinned Linux harness using the Windows packet branch.

Incular exposes the same invariant as a typed
`LegacyRawKeyboardError::EmptyPressedKeysOnKeyDown` rather than panicking in
the platform event loop. The real Runtime consumes the rejected raw-only
event; it reaches neither passive raw readers, focus routing, a custom key
route nor hardware handlers. The diagnostic identifies the invariant without
logging keystroke data. The alternate browser packet from the pinned test
was supplied independently to Incular's decoder; the pinned browser branch
was not run. A valid right Shift packet still goes through normally.

Incular also preserves independently valid typed input if a malformed raw
packet was paired with it. The regression exercises both a single pair and
an engine batch, including preservation of a synthesized typed event and
its label. These extra checks are not counted as Flutter registrations.

All 17 focused Incular engine-transit, hardware-state and platform-sequence
tests passed, including the fixture spanning 25 original packet sequences.
