# EditableText keyboard defaults from autofill hints

The three pinned non-Apple controls paired through an actual focused
Incular editor and its emitted native SetClient/Update commands.
A street-address hint chooses the address keyboard, an explicit
text keyboard wins, and an email OTP hint chooses text.
Only the first hint is used. An empty list preserves the normal
single/multiline distinction, and an explicit text keyboard on a
multiline editor stays text.

All six Flutter registrations ran, including both iOS and macOS
variants of the three Apple cases. The Apple keyboard table and
its precedence are tested directly in Rust, but only Linux host
attachment was available here, so the three Apple registrations
are partial. Other cases cover ordinary OTP, telephone, date,
decimal amount, and unknown hints in the typed policy.

## Apple conventions on a live editor connection

The three pinned Apple registrations at 972, 1047, and 1122 passed on
both Flutter test target variants. Incular now resolves inferred keyboard
types from the mounted window's editor conventions, not when a descriptor
is converted using the build host's OS. The six native configured-target
runs click the real field, check its SetClient and Show commands, and then
verify text "test" arrives on the same connection. iOS and macOS choose Name
for the street-address hint, Text for the explicit override, and Text for
email OTP. As on Flutter, web continues using the non-Apple table.

A live Linux-to-iOS policy change changes the inferred phone keyboard to
Name, republishes the appropriate semantic input classification, and
reconfigures the same focused client without clearing or reshowing it.
All 25 focused keyboard, autofill, and native text-channel checks passed.
The paired boundary is attached client data; these tests did not open a
physical Apple device keyboard.
