# Widget identity through composition and layout builders

The public `UniqueKey` previously existed as an identity type but
could not be passed to `Widget::with_key`. It now works as a local
key, with a distinct namespace from numeric values and a one-line
inspector description. Reusing it retains an element, and constructing
a new one replaces that element.

A Container with no layout or paint effect had returned its child
directly. Applying a key to the Container then overwrote the child's
key. The no-op composition now keeps its own identity without drawing
or changing the incoming constraints. Both mounted directions in the
pinned Container/LayoutBuilder move retain the keyed element and render
object and remove it from the former parent. The keyed Container and
LayoutBuilder parents also retain their IDs. A keyed Expanded child
behind the no-op shell still receives its intended flex share.

The pinned initial-mount duplicate case now matches the complete
diagnostic after ignoring the identity hash. It names both Containers
and their local keys in declaration order, includes the GlobalKey
label, and rejects the mount before registering or mounting either
claimant. A later valid mount can reuse the same key. The exact
SliverList fixture also ran, but it manually invokes render-child
removal and recreation; that native lifecycle is still open.

Native coverage: `global_keys`, `tree_reconciliation`,
`flutter350_container_decoration`, `layout_padding_sizing`, and
`devtools` with the inspector feature enabled.
