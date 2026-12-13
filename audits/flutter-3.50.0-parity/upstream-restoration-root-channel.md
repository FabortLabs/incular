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
values and children. Both cases now use writable handles from the actual
engine completion. A loaded child is claimed from each live tree. The
previous root remains available inside the change notification, then
retires and detaches its child. The old child can still be disposed
without disrupting either the new root or previously returned read-only
snapshots.
The [frame-boundary comparison](upstream-restoration-frame-boundary.md)
verifies the replacement marker and host-frame acknowledgment with a
real runtime frame.

The two pinned root cases were repeated after adding the writable
completion. All ten focused channel checks and nineteen writable bucket
checks passed. The initial channel slice also ran five adjacent clipboard
channel checks. The binding does not install a platform host
automatically; it gives that host the request and processes its
eventual binary reply or push.
