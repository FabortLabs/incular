# Widget-to-view focus requests

All four unchanged originals in `widgets/view_test.dart:672–854`
passed. Flutter requests forward native activation when a widget
first takes primary focus inside its view. It does not echo native
blur or an unrelated host view event, and nested views must never
cause their surrounding view to be pulled to the front.

Incular's `View` now exposes the mounted view ownership to the focus
dispatcher. A transition into a different view emits an addressed
`ViewEvent::FocusRequested` (forward), separate from the incoming
focus acknowledgement. It does not assume the platform accepted it.
An adapter that already confirmed focus does not receive another
request. Moving between two widgets within one view does not
reactivate that view.

The comparisons use retained widgets and the actual application
incoming focus dispatch, observing the controller at its host
boundary. The nested fixture mounts separate View descriptors in
one retained tree. Incular's `ViewAnchor` sends side-view content
to an auxiliary host instead of nesting that render tree, so tests
of the nested owner selection are not proof of default native
ViewAnchor activation on Win32 or other compositors.

:672 and :717 pair at the controller boundary. The latter replays
the mounted activation, platform blur, unrelated view event, and
explicit refocus, including primary-focus listener deltas of
1, 1, 0, and 1. :809 and :854 remain partial: the nested test verifies
the exact owner request each way, but not the auxiliary-host path
of the original ViewAnchor fixture.
