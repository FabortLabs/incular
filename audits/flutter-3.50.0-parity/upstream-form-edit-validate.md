# Form editing callback and validator timing

Both unchanged pinned `widgets/form_test.dart:56,121` passed. All
19 focused `incular-runtime` form editing tests passed.

- A real pointer focuses the native editor. The platform text event
  invokes the change callback with `Test` before any frame, selection
  alone does not invoke it, and keyboard deletion synchronously calls
  it with the empty string. Mount and focus alone emit no changes.
- With disabled autovalidation, the visible error remains absent after
  entering `Test` or the empty string until explicit form validation.
  After resetting and rebuilding the same form with the always policy,
  the equivalent edits update the mounted error text without an
  explicit validation call. The test checks the actual keyed error
  nodes instead of only the validator's return value.
