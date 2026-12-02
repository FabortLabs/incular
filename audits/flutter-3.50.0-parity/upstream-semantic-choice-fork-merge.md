# Selected and checked semantics across forks and merges

The six unchanged pinned `widgets/semantics_{1,2,3,4,7,8}_test.dart`
registrations passed. Before the native repair, all six mounted
counterparts exposed wrong node structure or dropped their choice flags.

A plain semantic boundary can now absorb an otherwise compatible label,
selected state or checked state. Two declarations of the same choice
flag conflict even when both values agree; those children stay separate.
The branch scan respects existing semantic boundaries, excluded branches,
and interactive child roles. When a branch is reintroduced, its retained
geometry and published state update without replacing the outer node.
Forced MergeSemantics instead combines selected and checked flags.
The extra pinned and native probes confirm that mixed takes precedence
over checked and unchecked, and selected takes precedence over unselected,
independently of traversal order.

- **1 and 2:** the selected row forks into two 800 × 10 children; hiding one
  promotes the survivor back onto the unchanged full-size boundary. When
  both reappear, the same labels, state and positions return. Native
  AccessKit intentionally issues fresh IDs 4 and 5 instead of reusing the
  retired IDs 2 and 3 as Flutter does. Retired IDs cannot route actions.
- **3 and 4:** compatible checked/label combinations retain the right
  published node IDs through add, relabel, detach and merge; an unchanged
  rebuild emits no native update.
- **7:** both forced merge shapes retain checked flags, labels and
  full bounds when relabeled. The two native roots use compact IDs 1
  and 2. Flutter uses 1 and 4 because it allocates IDs for merged-away
  descendants.
- **8:** reversing inner merge order preserves the checked state and
  label on the same published ID, without a duplicate update.

All seven focused native cases and 36 adjacent semantic checks passed.
