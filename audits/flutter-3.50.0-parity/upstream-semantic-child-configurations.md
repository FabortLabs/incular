# Child semantics configuration delegates

The six unchanged registrations in
`widgets/semantics_child_configs_delegate_test.dart` passed. They
distinguish three destinations for a child configuration: merge upward,
join a separately emitted sibling group, or be omitted. The assignment
is by configuration instance, not label or tag equality. The original
duplicate cases reject both a repeated upward assignment and assigning
the same instance upward and into a sibling group.

## Validating the delegate result

Incular's result builder preserves both ordered result lists and
rejects a reused configuration instance before returning an arrangement.
Separately created configurations with identical labels are allowed.
Tags intended for children remain distinct from the configuration's
own node metadata, and cloned tags retain their identity.

Three focused builder tests and seven adjacent configuration and
detached-tree checks passed. These are partial comparisons for duplicate
validation only. The mounted widget delegate, publication of sibling
groups and omissions, and exact dirty-boundary behavior remain open.

## Mounted label routing

The delegate now receives mergeable label configurations from the mounted
tree. In the pinned three-child fixtures it merges label 2 into the parent,
publishes labels 1 and 3 as a separate sibling group when requested, and
leaves those labels out of semantics when omitted. Omission does not remove
or resize the underlying 100×100 layout children. A repeated assignment
returns the validation error before replacing the previous live semantic
tree. The enclosing merge test also updates a group member and verifies
the retained node still reads `parent\n2\n1 updated\n3`.

Five mounted regressions and 31 neighboring semantic/scroll checks passed.
This is the opt-in mounted label-fragment slice, not a complete Flutter
render-semantic extension point. In particular, new synthetic configurations,
arbitrary action routing, and exact dirty-boundary propagation remain out of
this comparison. Ordinary trees with no delegate keep their incremental
collection path.
