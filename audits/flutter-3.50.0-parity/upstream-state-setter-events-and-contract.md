# StateSetter input, rebuilds and callback contract

The five unchanged pinned `widgets/set_state_{1,2,3,4,5}_test.dart`
registrations all passed. The counterpart uses a mounted runtime and
sends pointer events through hit testing, not directly into handlers.

- **1:** one pointer down reaches both nested listeners and rebuilds both
  state owners exactly once, without rebuilding their outer builder.
  Pointer up does not invalidate any of them.
- **2:** the tap produces the same exact build sequence:
  `outer, stateful, middle 0, inner, ---, stateful, middle 1, ---`.
  Reusing the inner descriptor does not rebuild that subtree.
- **3:** after two pumps of the same descriptor, the original setter can
  introduce another nested builder. The leaf remains visible at the same
  coordinates and the retained tree passes its structural invariant check.
- **4:** an ordinary synchronous unit callback runs. Rust rejects
  futures and non-unit results at compile time. Flutter accepts and
  discards the integer result and reports the future at runtime.
- **5:** Flutter reports constructor-time `setState` at runtime.
  Incular's private handle is only supplied to a mounted builder; it has
  no default constructor. The compile-fail check covers the native
  pre-mount contract, not Flutter's exception.

All three mounted runtime scenarios and three compile-fail checks passed.
