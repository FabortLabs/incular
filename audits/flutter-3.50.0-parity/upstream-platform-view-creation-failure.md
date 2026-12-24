# Embedded view creation failure at the host boundary

The retained runtime previously had a successful `Created` completion only.
On rejection it could not report why the controller never became ready, and
continued queuing placements and accepting late focus events for that ID.

The native view bridge now accepts a terminal `CreationFailed` completion,
with the affected ID and original `PlatformOperationError`. The application
can observe the error through the runtime or read it from the controller.
Only a previously issued, pending request can fail. A duplicate or
contradictory late completion cannot change either the failed controller
or a sibling that already succeeded. No later placement, pointer, focus or
dispose command is emitted for a view the host never installed. A host
sending this completion owns cleanup of any resources it allocated while
trying to create the view.

The mounted native regression sends two actual create commands through a
fixture host, including exact type, size, direction and creation payload.
It rejects the unknown factory and accepts the registered sibling. It
checks the exact error, callback order, late and duplicate callbacks, focus
on the valid sibling, and subsequent layout and cleanup. All 49 focused
platform-view runtime and hit-path tests passed. This is host-boundary
evidence, not an Android or UIKit native compositor run.

## Pinned original cases

All five selected originals in `services/platform_views_test.dart` passed.
The iOS unknown-type case (:594) pairs at the host boundary: a creation
request that names an unregistered factory returns a platform error and
does not create a view. The Android case (:20) also verifies a valid
creation with the **same explicit ID** after registering the factory.
The opt-in Android creation transport now tests that sequence (failed
ID 0, then successful IDs 0 and 1). Process-unique mounted controller
allocation is unchanged. The Android and iOS duplicate-ID originals (:208, :625)
are compared using one actually reserved link ID below. The iOS
double-dispose case (:662) has a separate paired host-boundary control.

## Disposing the same iOS controller twice

The unchanged `:662` passes: with two registered views, Flutter sends
the second disposal to the host, which reports a PlatformException
for the missing view. The mounted Incular control obtains both
actual iOS view controllers and acknowledges both creations through
the fixture host. Disposing one controller removes exactly its host
view. A second call emits no request, leaves the first view mounted,
and does not change any other view's placement. This is an intentional
paired difference at the host boundary. All five focused Darwin
runtime cases passed; this does not claim iOS device execution.


## Single claim of a linked view ID

The exact Android :208 and iOS :625 originals both pass. Flutter's
second request with the same ID reaches the fake host and is rejected.
Incular ordinarily allocates process-unique IDs, but a Link factory
could previously create two independent controllers from clones of one
reservation. The native fixture reproduced that alias before the fix.

A link now issues exactly one controller for its reserved ID;
`try_create_controller` returns a typed error on a duplicate, changed
ID, or retired reservation. The existing factory convenience method
rejects the same operations by panicking at the call. In the mounted
two-case fixture, a wrong ID cannot make the genuine surface ready;
the bridge emits one Create with the original type, bytes, dimensions
and direction. A real host acknowledgement builds the legitimate
surface once, and retirement issues exactly one Dispose. Invalid or
retired claims neither overwrite that controller nor send a request.

These are paired mismatches for the rejection boundary (pre-dispatch
rather than host rejection). All 52 focused native lifecycle,
host-command and rejection tests passed. This is normalized runtime
host evidence, not Android or UIKit device compositing.

An authored native control also aborts a Link factory after it has
handed out a copy of its unclaimed parameters. The old token previously
still created a controller after the exact framework error. It now
retires on unwind, cannot affect focus or readiness, and emits no host
command. The existing synchronously acknowledged and retiring Link
controls passed unchanged. All 53 focused Rust checks passed; this
adds no same-name upstream registration.

## Rejections count as matches

Under the [error-shape decision](upstream-error-shape.md), :208, :625 and
:662 match. In all three the misuse is rejected, no view is created or
removed by it, and the other view stays as it was. `try_create_controller`
returns a typed error for an ID that is in use. `PlatformViewController::dispose`
returns `false` for a view that is already gone, and sends nothing.
