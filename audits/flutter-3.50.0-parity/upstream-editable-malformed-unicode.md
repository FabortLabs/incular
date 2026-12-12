# Malformed UTF-16 at the editing boundary

The unchanged pinned `widgets/editable_text_test.dart:17937,17989,18039`
passed. Flutter's UTF-16 strings preserve an unpaired high surrogate
after a family emoji prefix, a run of six high surrogates, or a run of
six low surrogates. In all three originals it can move across and
delete the unpaired units.

The native test sends the same three strings as escaped editing-channel
packets to an obscured and focused editor. Rust strings cannot represent
an isolated surrogate. Incular reports the codec error atomically,
preserves the controller and focus, and does not emit stale keyboard
changes. A subsequent valid family emoji is accepted on the same
client. These are paired behavior differences, not missing tests or
claims that unpaired units survive a Rust text mutation.

All 28 focused native full editing-channel tests passed.
