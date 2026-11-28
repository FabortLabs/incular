# Scroll position restored through an ancestor PageStorageKey

The pinned `widgets/scroll_controller_test.dart:327` registration
passed. The native mounted counterpart gives every ListView a new
retained key, keeps the PageStorageKey on a shared ancestor, and uses
a new controller with each rebuild. Item 2 starts at the origin with
the first controller's initial offset 200. After a jump to 2000,
Item 20 remains at the origin when the second controller would
otherwise start at 25. With `keep_scroll_offset(false)`, the third
controller instead uses 100 and shows Item 1 at the origin.

The storage binding reads the nearest bucket and uses the entire
ancestor key path, not the ephemeral viewport identity. A valid stored
position replaces the pending initial offset instead of losing to
it on a subsequent metrics pass. Existing explicit storage keys
also use this startup ordering. Native controls verify separated
nested branches, the nearest bucket boundary, and that neither a
detached controller nor an opted-out viewport can overwrite the record.
