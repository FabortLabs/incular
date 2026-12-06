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

## Expanded and toggled fragments

A pinned Flutter probe merges a collapsed fragment and a toggled-on
fragment into one boundary with the two labels and both declared
states. Duplicate expansion declarations or duplicate toggle
declarations instead remain separate children. Explicit false is a
declaration, not the absence of the flag.

The native baseline left compatible fragments separate. Incular now
checks both flags in the existing conflict scan and retains them on
the merged node, including after a geometry-only resize. A retained
boundary forks when a second child declares the same flag, then
merges again without replacing itself once the states are compatible.
Forced merging still uses its previous true-over-false ordering.
Three authored pinned cases and 37 focused native semantics tests
passed. This comparison adds no original registrations.

## Explicitly optional fields

The pinned supplemental probe updates one semantic node through
unspecified, required, explicitly optional, and unspecified again.
An optional field has the presence flag without the true-value flag.
It keeps that distinction when merged with a separate toggle
annotation, under both implicit and forced merging.

The native bool alone previously lost the distinction. The existing
effective required property now has a separate declaration flag.
Retained and detached diagnostics preserve both pieces; existing
callers that set the public bool to true still declare a required
field. The AccessKit projection reports required only for true.
The Web projection uses an absent attribute for unspecified and
the literal true or false for an explicit declaration. These authored
comparisons do not add an original registration.

Three pinned probe cases and 43 focused native tests passed. The Web
crate also checked successfully for wasm32; this is build evidence,
not a browser or screen-reader run.

## Declared enablement on a plain boundary

The pinned supplemental fixture starts with one explicitly disabled
fragment and an unrelated toggle fragment, and publishes a single
disabled boundary with both labels. Adding a second declared
enablement produces two independently announced children. Removing
that second declaration joins the children again, and changing the
first declaration to true enables the boundary without replacing it.

The Incular baseline left the disabled fragment outside the otherwise
merged label. The same limited conflict scan now accepts explicit
enablement, while continuing to respect action, role and focus
boundaries. An unspecified flag does not override a declared disabled
state. This check does not add an original registration.

The pinned probe and all 38 focused native semantics tests passed.
