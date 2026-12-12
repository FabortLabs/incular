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
desktop window manager. OS-level placement of the auxiliary window
is a separate capability.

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

## Attached view ownership and owner teardown

Pinned `widgets/view_test.dart:405` passed. The anchored view now has
a real parent entry in the native Application registry and is listed
both among the active renderable views and as an immediate child of
its actual owner. Removing the anchor removes both entries and closes
the child. Closing the owner directly retires its own child before
the owner's native close, releases the retained anchor even if a
controller survives, and leaves an unrelated visible window alone.
Incular tracks this relationship in its window registry rather than
with Dart PipelineOwner objects. All 17 focused native controls
passed, including separate view painting/input and stale IDs.

## Default desktop host and retained child updates

A desktop Application now supplies ViewAnchor a native host by
default. A standalone tree still remains detached and can acquire the
host later when adopted without remounting. An explicitly supplied
host still takes precedence.

An authored native case declaratively changes the side content from
white to green and checks the actual recorded commands in the same
side window. It does not create another window on rebuild and closes
when its anchor is removed. The first attempt found that creation used
the inherited host but updates still called the unsupported fallback;
the regression now exercises both paths. All 61 focused native
runtime, widget shell, lookup, and teardown tests passed.
