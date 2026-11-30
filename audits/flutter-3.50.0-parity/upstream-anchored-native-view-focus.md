# Native activation from an anchored auxiliary view

Pinned `widgets/view_test.dart:809` passed. Incular previously
exercised only nested descriptors in a single tree. The new
Application auxiliary host mounts the anchored View in an actual
separate retained window, preserving its controller and identity.
A widget in that window takes primary focus, and the only outgoing
native activation command addresses the child window. The surrounding
window does not request activation. The child becomes platform-focused
only once the host acknowledges it.

The native test also verifies creation options, scaled metrics without
echoing a resize, and teardown through the same window registry and
command queue when the anchor disappears. All 14 focused native tests
passed. The test uses the application backend boundary, not a live
desktop window manager. Native hosts are supplied to ViewAnchor
explicitly; OS anchoring and parent return focus are separate.

## Returning from the auxiliary window

Pinned `:854` also passed. After native acknowledgment of focus in
the anchored child, an explicit request on the surrounding parent's
mounted focus node queues one native activation for the parent alone.
Repeating the same request while acknowledgment is pending queues
nothing. An ordinary native blur keeps the parent's logical node;
requesting that already-remembered node during a later child
activation still returns host focus to the parent. The new path is
limited to an actual owned and focused auxiliary window. Reparenting
and native acknowledgments are not themselves activation requests.
All 25 focused native controls passed.
