# Semantic validation and custom action diagnostics

Pinned `semantics/semantics_test.dart:831,848` passed. The diagnostic
now reports whether a collected node is explicitly valid or invalid,
and whether it has empty bounds. The native control verifies that
the existing legacy invalid flag takes precedence and that an
unspecified result produces no validation detail.

The custom action marker now includes the actual registered labels
in order. The native control uses the original three labels and
also verifies bounded output stops within the label list without
changing the retained tree revision. Overrides provide a hint for
an existing action, not a new custom menu entry. Both native tests
failed before the richer diagnostics and all 20 focused semantics
and custom-action tests passed after.

Pinned :492 (the detached node dump without a transform) also passed.
Incular stores final rectangles rather than detached transform metadata;
the exact detached diagnostics have not been credited.

## Blocked actions stay visible to diagnostics only

Pinned `semantics_test.dart:807` passed. The translated control keeps its
20×30 bounds at (60,20) and reports long press, scroll-up and show-on-screen
as blocked. The retained portable action list contains only the independent
accessibility-focus notification. Native dispatch rejects all three user
actions and still calls the focus notification. Unblocking the mounted
node restores all three callbacks and removes the debug markers without a
new semantic identity. The existing block/merge tests and ordinary action
inventory passed. The surrounding dump is native format, not Dart's text
layout.

## Identity at the Flutter allocation limit

Pinned `semantics/semantics_test.dart:928` passed. It keeps 65,535
framework IDs live, removes ID 1400, and expects the next object to
reuse that exact numeric ID. The native test holds the same number of
live nodes and reuses the retired node's storage slot. The generational
identity changes deliberately: neither a lookup, an update, nor
another removal through the old ID reaches the replacement. Incremental
observers see the replacement only. The adjacent AccessKit test confirms
that a delayed action for the old native ID cannot hit the replacement.
Both focused native checks passed. This is a deliberate paired
difference: Incular does not reproduce the Flutter engine's 16-bit
numeric reuse contract. A delayed action cannot hit a replacement node.

## Selectable child order in semantic dumps

Pinned `semantics/semantics_test.dart:580` passed. The additional pinned
`semantic_dump_child_order_test.dart` exercises two overlapping nodes
whose explicit traversal keys reverse their paint order. Default
diagnostics list traversal order; the inverse hit-test variant lists
paint order.

Incular exposes the two orders through the mounted tree and
application diagnostics. It reuses the permutation already used by
point dispatch, without storing a second tree or changing what native
adapters receive. The native test verifies both orderings at the root
and within a semantic container, including changing sort keys, actually
swapping paint order, and dispatching the resulting topmost action.
The three adjacent rendering pipeline checks passed as well. Text
format and generational identifiers are native, not Flutter's dump
syntax.

## Configuration and transformed diagnostics

Pinned :703 and :970 passed. The mounted native diagnostic control
publishes the reference local 20×30 rectangle at translated world
(60,20), checked=false, selected=true and Button independently, with
RTL, ordinal order 1, long press, scroll-up and show-on-screen. Scaling
the same retained node by 10 publishes (500,100) with size 200×300,
while keeping its identity. Native reports the active label in its
own diagnostics, not Dart's detached-owner/STALE formatting or
unflattened matrix data.

The configuration control checks unset values before mounting and
simultaneously publishes the independent Button, Link and TextField
flags, explicit enable/check/focus and selected state. A direct
`Semantics::on_scroll_to_offset` callback now works independently
of a built-in scroll controller. Its real mounted action advertises
only while configured, delivers both coordinates without narrowing
their f64 values, rejects nonfinite input, and stops dispatching
after removal on the same node. These registrations remain partial:
the native tests exercise descriptor values and real action dispatch,
not the full Dart configuration object's callback getter identities.
Three focused configuration and 15 adjacent action dispatch tests
passed.

## Ownerless trees with no transform

The unchanged pinned :492 registration and the native detached
accessibility draft now match the entire three-node dump. All three
transforms are genuinely absent; each local rectangle remains readable.
The exact text includes the stale/owner markers, creation IDs,
indentation and child order. This draft uses a separate identity domain
and does not reserve native accessibility handles or add transform
storage to mounted nodes. Foreign children, repeated siblings, and
multiple parents are rejected before changing the draft.

### Geometry and the fresh-node defaults

The pinned `:703` original and the native geometry slice verify that a
fresh empty node prints only its bounds and invisibility by default.
An actual (10, 10) translation changes the displayed bounds from
(50,10)–(70,40) to (60,20)–(80,50); a uniform 10× scale retains the local
rectangle and reports the factor. Both nodes retain the untransformed
local bounds and their exact affine entries in the serialized 4×4
geometry. The adjacent 27 native tests passed. The original remains
partial until the full hidden-property, flag, action, and data-dump
assertions are matched.

### Complete detached diagnostic inventory

The same `:703` original now pairs in full. The native draft exposes
the minimal default dump and the complete hidden-property dump from
real default state. A translated node reports its merge boundary,
actions in engine bit order, independent checked/selected/button
flags, label, RTL, and ordinal key. Its data dump retains the local
rectangle and matrix. A scaled node reports the 10× factor and keeps
its exact local data. The ordinal key identifier is a value-derived
native token, not an address; the original ignores this field.

The public draft consumes the actual portable flags/actions and permits
optional local transforms. It leaves the size or memory layout of the
mounted node unchanged. All 31 focused semantics tests passed.

### Configured properties and actual callback identity

The unchanged pinned `:970` registration passed. The native configuration
checks every original initial flag and absent action, then sets the
independent Button, Link and TextField flags, checked/selected and
tri-state enable/focus, boundary, merge and paint-block policies.
The same 12 action callbacks and one custom callback are returned by
identity after registration. Dispatch goes through those actual
callbacks, including the exact f64 scroll coordinates and extended
selection booleans. Changing a cloned configuration does not alter
the original object or the still-shared callback identities.

The declaration keeps the callback objects on the UI side; publishing
the same configuration to a real retained node exposes actions and
custom identifiers without exporting Rust closures. Merge and paint
blocking remain framework policy, rather than platform action data.
All 31 targeted native semantics tests passed.
