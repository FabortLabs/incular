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
## Disposable context handles

Both unchanged DisposableBuildContext originals passed again. For :10,
the new native handle can query the original mounted stateful element.
It rejects another tree and the retired element without running the
query, including after a same-key replacement. An explicitly disposed
handle yields no context. Incular never owns or extends the element's
lifetime; it reborrows from the original tree via a generational ID.
A typed retired/foreign error replaces Dart's assertions, so :10 is a
paired mismatch.

For :33, the native debug observer receives one Created and one
Disposed event with the same identity, both for explicit disposal
and for a separate normally dropped handle. Disposal is idempotent;
dropping an already disposed handle adds no event. This behavior
matches the exact original. The handle remains on the UI thread with
its tree and observers. All 18 focused native context, phase and
inherited-dependency checks passed.

## App facade

The focused facade build exposed a bad re-export: the handle and its
error live in widgets, not runtime. An app-facing test now imports both
through the prelude, reads RTL direction from the actual mounted
context, rejects a different tree, and verifies disposal. This does not
add an upstream registration.
