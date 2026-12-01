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
and arbitrary action routing remain out of this comparison. Ordinary trees with no delegate keep their incremental
collection path.

## Dirty boundaries

The mounted test instruments actual semantic-node assembly, including calls
whose published contents do not change. Like pinned case 241, it verifies
that marking the inner independent boundary assembles only that boundary;
marking the delegate assembles the parent and grandparent; marking the
parent does not assemble the grandparent. The separate callback test also
confirms that an unchanged independent boundary does not rerun the delegate
or change the published tree.

The cached arrangement is reused for unrelated node-only updates. A dirty
host of a promoted group can still require rebuilding semantic child lists
so that the group stays at the correct level; the test is not a general
claim about rebuild locality for every possible route change. The exact
boundary test and 32 neighboring mounted, scaling and semantic tests passed.


## Value routing and retained bounds

The pinned MergeSemantics test routes its value-only fragment by inspecting
`configuration.value` and merges the two label fragments in group order.
Incular exposes the selected value from the mounted configuration and
publishes it on the enclosing merged node. The retained geometry test
resizes an independently published sibling group from 200 to 400 pixels
without replacing its semantic node. Conflicting values and arbitrary
action-bearing configurations are not covered by these comparisons.
