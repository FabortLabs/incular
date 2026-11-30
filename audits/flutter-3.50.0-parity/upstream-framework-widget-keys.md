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

The exact Flutter duplicate case ran. Native now rejects reuse of the
same global key beneath two differently keyed Containers, before
mounting either child. It reports the shared key but does not include
both parent descriptions; this is a partial match. The exact SliverList
fixture also ran, but it manually invokes render-child removal and
recreation; that native lifecycle is still open.

Native coverage: `global_keys`, `tree_reconciliation`,
`flutter350_container_decoration`, `layout_padding_sizing`, and
`devtools` with the inspector feature enabled.
