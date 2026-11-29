# Flutter restoration root channel

All five original registrations at
`services/restoration_test.dart:24,78,100,135,183` passed on the pinned
SDK. Incular exposes a separate opt-in `flutter/restoration` binding.
It uses the existing standard binary codec; the native versioned
application store and its lease policy are unchanged.

## Engine push and disabled restoration

- :78: A push before the first root lookup makes the bucket available
  immediately, without issuing a get.
- :100: A push completes the pending root request. A later get response
  containing a different bucket cannot change the current root or its
  identity.
- :183: A disabled response completes the same waiters with no root.
  It does not notify a root change until a real bucket is pushed; a
  later disabled push withdraws it and notifies once more.

The controls check the actual encoded method calls and replies, parsed
values, shared completion identity and notification counts. A malformed
push leaves the outstanding request intact and repeated polls register
one wake for the same task. Missing optional replies are distinct from
an enabled but empty bucket.

## Root retrieval and replacement

:24 has the one get, shared pending completion, synchronous subsequent
reads, and correct root and child values. :135 has a distinct new root,
synchronous lookup inside the listener, and the new root's correct
values and children. These remain partial: the decoded bucket is
an immutable snapshot and has no writable child claim or disposal yet.
The channel exposes the replacement marker and a frame acknowledgment
for hosts, but this does not pair the separate host-frame test.

Seven focused Rust restoration checks and five adjacent clipboard
channel checks passed. The binding does not install a platform host
automatically; it gives that host the request and processes its
eventual binary reply or push.
