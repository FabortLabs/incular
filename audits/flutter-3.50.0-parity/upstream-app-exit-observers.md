# Application-exit observer dispatch

The two pinned `widgets/app_lifecycle_listener_test.dart` exit-request
registrations are paired. An inbound engine query reaches a registered
listener and replies with its decision on the existing JSON method
channel. If one asynchronous listener is pending, another disposed
before its turn is never called.

An authored Flutter probe also verifies that a cancellation cannot skip
later observers, an observer error is reported without aborting dispatch,
and a listener added during a pending notification is first visible on
the next request. The native route matches all three properties,
reports both callback and future panics, and leaves unrelated methods
available to the embedder.

This is a Flutter-compatible application binding, not a change to native
process shutdown. Four focused observer tests and the existing exit
and lifecycle targets passed.

## Retained application binding

Pinned `widgets/binding_test.dart:943` and both neighboring lifecycle
listener originals passed. The retained Application now sends the
decoded engine query through the same asynchronous observer registry.
One failed observer reports a structured widget error before the next
observer still runs. Cancellation remains sticky without hiding later
observers; removing that observer restores the default exit reply.
Unrelated platform methods are left alone. The result does not itself
close a native window or stop the process. All 20 focused native
exit, lifecycle, and navigation tests passed.
