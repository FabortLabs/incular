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

The unchanged :1111 fixture passed. The native 100-pixel viewport now
also calls its actual child manager directly twice within one layout
phase, without a frame pump or a new descriptor. Each removal empties
the viewport's active slot. The temporarily detached global key can be
claimed again without a duplicate-key error; each re-creation leaves
exactly one active child, a live render object, and the original scroll
attachment. Finishing the layout phase preserves the retained tree
invariants. This covers the original's manual same-frame operations,
using Incular's viewport-scoped child manager rather than a Dart
SliverMultiBoxAdaptorElement.

The separate mounted control still tests two complete frame-to-frame
delegate removals and re-creations. An unclaimed key is disposed at the
end of each removal frame; each re-addition mounts and paints a new
child. All six focused keyed-sliver controls passed.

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

### Expanded and tight Flexible

An authored 800-pixel row gives its first child 700 pixels under
Expanded and still gives it 700 under a tight Flexible, but switching
the descriptor replaces the locally keyed child in Flutter. A subsequent
fit change on the same Flexible preserves the child while shrinking
it to 40 pixels and shifting its sibling to x=40.

Incular previously retained the child on both changes. It now records
the actual descriptor independently of the fit, recognizes each writer
in an incompatible Stack parent-data error, and exposes Expanded's
fixed tight fit as read-only. The three authored pinned cases and 27
focused native identity, parent-data, inspector and memory checks
passed. These authored comparisons do not add registration credit.
