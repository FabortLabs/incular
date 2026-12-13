# Typed value identities in widget reconciliation

The unchanged pinned `widgets/key_test.dart:22` passed. Native ValueKey
could be compared through the core key handle but previously could not
be passed to Widget::with_key. It now keeps its concrete value type in
retained reconciliation. Equal same-type values match; equal-looking
values of different types or a distinct marker type remain distinct.
The existing string and unsigned-integer shortcuts keep their compact
representation and match explicit ValueKeys of the corresponding type.
Other typed keys share their immutable value during cloning.

An authored Flutter fixture reorders two separately typed keys with
the same numeric value. The native widget fixture preserves both exact
element identities while reversing their positions. A native control
reorders ten keys with identical hashes and verifies each retained
element and position. ObjectKey continues to use allocation identity
even when the object's own equality returns false; unique, object,
global and value descriptions stay on one line.

Flutter accepts raw NaN and deliberately non-reflexive value objects as
ValueKeys. Rust requires Eq and Hash for retained keys; the negative
doctest confirms raw NaN cannot be mounted as a key. The original is
therefore a compared difference, not a claim of full key parity.
All 29 focused native checks and both key doctests passed.
