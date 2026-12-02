# Keyed multi-child render order

The three original registrations in
`packages/flutter/test/widgets/multichildobject_with_keys_test.dart`
passed on the pinned Flutter 3.50.0 VM. All three focused tests in
`crates/incular-widgets/tests/flutter350_multichild_keyed.rs` passed.

- **:11, keyed order:** checked exactly `0,1,2,3,4,5,6,7,8` →
  `0,6,7,8,1,2,3,4,5` with retained text children. Incular verifies
  the declarative child order, both directions of element/render identity,
  and increasing actual vertical layout offsets in the new order.
  Distinct glyph inks independently verify render paint order rather than
  inferring it from an element walk.
- **:79, duplicate on mount:** two directed Text children claim key 1.
  Mount fails with that key and the exact required `Duplicate keys found.`
  prefix, and no root mounts.
- **:104, duplicate on update:** a mounted Column starts with keys 1 and 2.
  Replacing 2 with 1 fails with the same diagnostic prefix. A valid update
  then keeps the first child and retires the replaced one. Rust reports
  the diagnostic through the ordinary typed tree error return.

The tests exercise existing behavior; this batch changes no production code.
