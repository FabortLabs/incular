# Retained ViewAnchor ownership

The pinned Flutter attach/detach and two nested focus originals
(`widgets/view_test.dart:405,809,854`) passed again. This slice
improves the retained anchor lifecycle and does not count those
native pipeline or nested focus cases as paired.

With a concrete host seam, removing an anchor now releases its side
view exactly once even if an application still retains the controller.
A remount can reattach. Replacing the view identity closes the old
handle before opening another; changing metrics updates the existing
handle, and disposing the view releases the handle. An identical
host-rejection outcome no longer publishes another change or triggers
another build, while an explicit later retry is still possible.

The original native controls reproduced the leaked active handle and
three notifications for an unchanged failure. All 44 focused native
anchor, application-shell, and view lookup tests passed.
