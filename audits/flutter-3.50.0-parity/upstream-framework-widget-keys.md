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
SliverList fixture also ran; see [Recreating a sliver child](#recreating-a-sliver-child)
for its measured native lifecycle coverage and remaining boundary.

Native coverage: `global_keys`, `tree_reconciliation`,
`flutter350_container_decoration`, `layout_padding_sizing`, and
`devtools` with the inspector feature enabled.

## Recreating a sliver child

The unchanged :1111 fixture passed. A mounted 100-pixel Incular viewport
now tests the same GlobalKey through two real delegate removals and
re-creations. Each removal clears the registry and the old element; each
re-addition mounts exactly one new element and render object, paints the
text again, and preserves the original scroll attachment. All six focused
keyed-sliver tests passed. This is partial: Flutter invokes the element's
child manager directly within one frame, while the verified Incular
test applies each delegate update in a separate frame.

## Flex descriptor identity and direction changes

The authored pinned reference mounts a Row, a Column, then vertical
and horizontal generic Flex widgets. Row-to-Column and Column-to-Flex
each replace the locally keyed child, while both keep its globally
keyed sibling. Turning the same Flex from vertical to horizontal
keeps both children. The local 40 × 20 box moves between (0, 290)
and (380, 0) without resizing.

The native baseline reported Row as Flex and preserved local state
across the Row-to-Column change. Incular now preserves the three
descriptor identities without inserting render objects or changing
flex geometry. The actual centered boxes, global-key grafts, and
all four retained identity transitions pass. The same render
diagnostic remains RenderFlex in each case. One authored Flutter
case and 37 focused native widget/inspector/memory checks passed;
this is not an additional upstream registration.
