# Asynchronous widget snapshots

All six pinned AsyncSnapshot originals in `widgets/async_test.dart`
passed. The native cases distinguish missing data from a computation
failure, borrow the original error and trace without replacing either,
and preserve the trace through a connection-state change. Nothing and
Waiting are different states, but neither has a value, error or trace.
A failure without a supplied trace has an empty trace and compares
equally when constructed twice from the same error.

Flutter throws on `requireData` failure. The public typed Rust API
reports either failure or missing data in `Result` without losing the
error payload. All 12 focused native async-builder tests passed.

## Retained FutureBuilder

Eight pinned FutureBuilder originals and eight corresponding native
mounted-builder cases pass. Synchronous completion builds the Done
snapshot immediately. Installing, clearing, or replacing a pending
future updates the state without delivering stale results. Replacing
the initial data on an existing builder leaves the retained starting
value intact. The successful result and the failed result each arrive
on the next build; a failure preserves the original trace, even if
the caller tries to complete the future again. The native callbacks
assert the state, values, error and trace instead of relying on the
Dart presentation string. The neighboring snapshot and async tests
also passed, for 20 focused native checks.

## Retained StreamBuilder and custom folds

Six pinned StreamBuilder and four StreamBuilderBase cases pass on the
mounted native widget path. Cancelled and replaced streams do not change
the current summary. Connection/disconnection callbacks fold in order.
Data 1 followed by 2 displays 2; data 3 followed by a traced error
displays that error and the original trace; data 4 followed by Done
retains 4 and moves to Done. A later event on the closed stream does
not invalidate the builder. Initial data stays with the retained
builder rather than being reapplied by a new configuration.

The custom collector matches the exact ordered strings, including
`conn, data:1, error:bad stackTrace:trace, data:2, done`.
Disconnection, replacement, and stale-source events also match.
The existing synchronous-broadcast regressions were rerun and fixed
alongside these tests. All 24 focused native tests passed.

## Sharing a future with a stream

All six pinned comparisons between FutureBuilder and StreamBuilder
on a Future-derived stream pass in the native mounted fixture.
Both builders wait for the same pending result, preserve initial data
while waiting, and reach identical Done snapshots for data, errors
with an empty trace, and errors with the exact supplied trace.
They both remain disconnected when there is no source.

Three authored controls also pass on pinned Flutter and Incular.
Completion before the first subscription retains the only result;
a cancelled subscription cannot receive it or be reopened. The
native stream then ends and releases its completion forwarder.
Repeated subscriptions report a typed error in Rust's `try_listen`
instead of Dart's StateError. This tests snapshots and lifecycle,
not Dart's microtask timing for already-completed futures.
A live subscription also keeps a temporary future-derived stream alive
after the stream handle leaves scope. The regression previously delivered
neither data nor Done and now delivers both in order; the stream holds
only weak listeners and the forwarder holds a weak stream reference.
All 41 focused native builder and stream checks passed.

## Delivering a completed future and an iterable stream

The unchanged widgets/async.dart smoke originals registered in
`async_test.dart:67,73,82` passed. In the Incular fixture a mounted
FutureBuilder builds text with an explicit LTR direction, first mounting
the waiting child and then replacing it with `hello` on the next layout
after completion. The completion has neither error nor stack trace.

The same two values as Flutter's iterable source, `hello` and `world`,
arrive before another frame, followed by completion. The ordinary
StreamBuilder observes a Done snapshot whose data is `world`; the
custom StreamBuilderBase retains both values in order, along with the
initial connection and final done event. All nine focused
`flutter350_stream_builder_snapshots` tests passed.

## Debug observation of a failed future

The unchanged :235 reference passed: with `FutureBuilder.debugRethrowError`
enabled, Dart's guarded zone catches the pending future's original
`bad` error. Native `FutureBuilder::on_debug_error` is opt-in per
mounted builder in debug builds. It receives the original typed error
and trace at completion, while the next layout still receives the
same error and trace in its Done snapshot. Replacing the handler for
the same future does not replay the error. Replacing the future or
unmounting the builder revokes pending observation, even if its old
descriptor is retained by the caller. An already-completed future
reports at attachment, and an observer panic is reported without
blocking another builder observing that future. Two children mounted
from one cloned descriptor hold independent bindings: each receives its
own event while mounted, and removing one does not cancel the other.
Before the mount-scope repair the two children reported only once.

This is a paired mismatch: the Rust hook does not rethrow through a
process-wide switch or a Dart asynchronous error zone. It is disabled
in release builds. The three focused async targets passed 33 tests.
