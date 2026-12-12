# Reorderable sliver accessibility actions

The unchanged pinned Flutter registrations
`widgets/reorderable_list_test.dart:76,137` passed. A mounted first
row exposes its text and exactly the two ordered custom actions
"Move down" and "Move to the end" on one accessibility node.

Native exercises the same five text rows in the retained semantics
tree, dispatches the actual custom accessibility action through
`Runtime`, and observes one adjusted callback (0, 1) and real order
[1, 0, 2, 3, 4]. Moving the same node to the end preserves its
semantic identity and removes its now-invalid downward action.
Custom-action containers own compatible label text without
flattening independent child action boundaries.

A horizontal native control verifies direction changes relabel the
action in the same node (left in RTL, right in LTR), and the legacy
callback reports insertion index 2 rather than adjusted index 1.
Callbacks resolve the logical item's current position so an old
index cannot move the wrong row. Default English action labels are
covered; non-English widget localization catalogs aren't verified
by this slice. Native reorder, page, and custom semantics controls
passed.
