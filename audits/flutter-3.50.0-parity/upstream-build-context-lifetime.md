# Widget build context lifetime

The four original tests in Flutter's `widgets/build_context_test.dart`
and `widgets/disposable_build_context_test.dart` passed on the pinned
VM. Six focused native lifecycle and context tests passed.

- **`build_context_test.dart:9`, stateful, and :23, stateless.**
  Flutter can retain the same BuildContext and read `mounted` as true,
  then false after replacement with Container. Incular tests the equivalent
  live widget in both builder forms: the element exposes an actual borrowed
  context with a resolvable Stack ancestor, loses that context when removed,
  and does not revive when the same key mounts a replacement. In the
  stateful case the original setter also stays defunct while the replacement
  setter is mounted.
- These are paired differences: a Dart caller can save the context
  reference, but a Rust caller saves the generational element ID and borrows
  a context only while its owner is live. A standalone compile check against
  the actual crate accepted querying a live borrow and rejected returning
  that borrow from `with_element_context` with a lifetime error. The
  application-wide task context is a different native type.
- **`disposable_build_context_test.dart:10`.** Partial: the live-to-dead
  lookup above covers removal and stale state, but there is no separate
  managed `DisposableBuildContext` wrapper with Dart's assert/dispose
  sequence.
- **`disposable_build_context_test.dart:33`.** Reference-only: no native
  allocation instrumentation for such a disposable context object.

Tests only; this batch changes no public API or production behavior.
