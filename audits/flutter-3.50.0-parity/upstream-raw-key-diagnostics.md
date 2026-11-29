# Legacy raw key diagnostics and packet width

Six pinned originals in `services/raw_keyboard_test.dart` passed.
The macOS and iOS cases (:1912, :2142) compare the platform-specific
label, original character, character ignoring modifiers, key code,
and raw modifier mask. The two Linux cases (:2670, :2922) verify the
toolkit name, original Unicode value, scan code, key code, mask and
down state. Native checks convert the typed payload into a real raw
event, then format its retained platform data. They compare the
complete fields and order. Native identifiers do not fabricate Dart
object hashes, which the original comparisons already ignore.

The separate GTK and GLFW cases (:2622, :2859) supply
`0x1F00000000`. The native checked packet setter rejects it before
narrowing or translating the key. Controls verify the 32-bit mask
boundary, the valid U+10FFFF label, and optional logical-key override
diagnostics. All seven focused native tests passed.
