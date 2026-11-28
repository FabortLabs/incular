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
