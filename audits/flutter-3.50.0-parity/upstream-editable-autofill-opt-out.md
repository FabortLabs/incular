# EditableText Autofill is opt-out, including on autofocus

Pinned originals `widgets/editable_text_test.dart:13837,13858`
passed. A mounted, autofocused editor attaches its keyboard client
and asks for Autofill once after showing the keyboard when its default
hints are empty. Explicit null instead disables just the Autofill
request; the field still focuses, attaches and shows the keyboard.
A repeat Show for the same client does not repeat Autofill. The
test checks the real native client traits and resulting Flutter
wire calls. Seven focused keyboard lifecycle and Autofill tests
passed.

## Separate open password-rendering case

The three Android, Fuchsia and iOS variants of the pinned :5632 also
passed: text changed from `AA` to `AAA` exposes one character, then
masks it again after three 500 ms cursor ticks. Incular currently
masks the input without that transient reveal. This is not a native
match. Any later implementation must keep the platform preference
and focus/expiry checks, and must never reveal plaintext to semantics,
clipboard or spelling services.
