# Input focus for UIKit and AppKit views

Seven pinned originals from `widgets/platform_view_test.dart` passed
with Flutter's fake embedders, including the UIKit error case listed
under the Android group. The framework waits for host creation before
attaching the Darwin view's focus node. When the host focuses an
embedded view, Flutter moves focus from the previously focused
widget. When framework focus enters the embedded widget, it selects
the view as the host text-input client. Darwin does not send Android's
`clearFocus` on ordinary focus loss.

The Incular host boundary uses typed notifications and commands
rather than assuming a UIKit/AppKit binary messenger. Placing a native
view in WGPU, drawing its contents and granting AppKit/UIKit focus
require host implementations; these are separate from the widget
contract under test.

For teardown, the Dart tests also inspect ChangeNotifier's
debug-only disposed marker through a held reference. Rust retains a
detached handle while the test holds a clone, so the teardown
comparison must check no late host event can refocus or bind the
disposed native view, without claiming the same debug API.

The owned UiKitView and AppKitView now send layoutless Create
first, with no Place or focus node until the host acknowledges.
Mounted tests complete both directions of focus transfer and verify
the exact addressed SetTextInputClient command, without a redundant
ClearFocus on returning to a normal widget. The UIKit mock error
preserves the failure and the context `while setting the platform
view client`. Replacing the factory detaches the old focus node and
mounts a fresh one only after the replacement is acknowledged.

The two pairs of input-focus/client-selection registrations and the
UIKit error registration pair at the same fake-host boundary as
Flutter. The two disposal registrations remain partial for the held
debug marker; disposal, detach and stale-event rejection pass.
