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

## Separate password-rendering comparison

The three target variants of the pinned :5632 were compared separately
against host-approved paint and expiration. See
[Mobile password reveal, expiry and focus](upstream-editable-system-password-masking.md).
