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
