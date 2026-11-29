# Manual overlay entry ownership

Pinned `widgets/overlay_test.dart:1412` passed. A manual entry now has
one live owner, shared across its clones. Inserting it again in that
owner or in a different owner returns the corresponding Flutter-style
diagnostic before touching either collection. Relative insertion
checks the same rule. Explicit removal releases the entry, and the
last handle to a store can disappear without retaining its entries.

The native tests mount a real Builder subscribed to both collections.
Rejections produce no additional build and leave the entry order
intact; removal and re-insertion preserve identity and notify normally.
Two focused native tests and the public facade check passed.

This registration is partial. The Rust collection is an independent
reactive value, not Flutter's disposed mounted OverlayState. The Rust
diagnostics distinguish the two ownership failures but do not include
Dart's full widget diagnostics on a disposed host.
