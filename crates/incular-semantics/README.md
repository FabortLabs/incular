# incular-semantics

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Platform-neutral semantic nodes, roles, labels, state and actions. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; screen-reader projection belongs to accessibility. |

Renderer- and platform-neutral semantic values and the retained semantic tree
for Incular. This crate owns generational semantic node IDs, roles, state,
bounds, supported actions, diagnostics, and the tree lifecycle. It depends only
on `incular-core` and has no widget, renderer, or native accessibility API
dependency.

Widgets derive these values from retained controls, runtimes resolve actions,
and `incular-accessibility` supplies the adapter-facing snapshot and request
contracts. Keeping those responsibilities separate lets native bridges evolve
without coupling semantic state to a particular platform or renderer.

`SemanticsTree::revision()` changes only for retained semantic graph changes
(node/root insertion, removal, property, structure, or geometry updates), not
for paint work alone. Native projections use it to skip unchanged semantic
frames without serializing or hashing the entire tree.
Projections can pair `changed_since(revision)` with
`detachments_since(nodes_removed)` to check recent removals. The latter
reads a bounded history of IDs shared by independent readers. When it returns
`None`, check every previously published ID against the live tree.
A projection that leaves out framework tags reads `exported_since` instead,
which skips nodes in which only tags changed. `exports_and_moves_since` also
says of which nodes nothing but the bounds changed, so what the projection
published of them before still holds.

Use `SemanticsLabelBuilder` for a small reusable label made from multiple
phrases. It skips empty parts, defaults to a space separator, and can mark
subsequent phrases whose reading direction differs from that of the label.
The usual `incular_config::TextDirection` value also works here.

`SemanticState::text_direction` carries the optional reading direction of a
retained node's label. Merged widget labels preserve opposing parts before
projection to the platform.
