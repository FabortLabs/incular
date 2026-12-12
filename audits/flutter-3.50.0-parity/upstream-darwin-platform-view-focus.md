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
Flutter.

## Owned focus disposal with live clones

The unchanged Flutter UIKit :2399 and AppKit :3275 tests assert that
a held reference reports alive before the widget is removed and
disposed after removal. The Incular baseline detached and disposed
the native view but kept its owned focus node alive as long as a test
held a clone. Both mounted native regressions initially failed on the
missing disposal event.

The native view now creates its owned node only once host creation
succeeds, disposes it with the view, and makes every retained clone
incapable of requesting focus. The debug object registry reports
Created and then Disposed for the same identity, with no duplicate
when the last clone drops. The fixture also verifies one native
Dispose, no late focus or text client command, and an independent
control: a normal widget that borrows an app-owned FocusNode can
detach and remount it without disposing it. Changing the Darwin
factory disposes the old node and introduces a fresh one only once
the new view is acknowledged.

Both pinned Flutter tests and 62 focused native tests passed. This
matches the ownership and lifecycle, not the spelling of Dart's
debug assertion or a real Apple embedder.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/platform_view_test.dart \
  'UiKitView FocusNode is disposed on UIView dispose' \
  'AppKitView FocusNode is disposed on UIView dispose'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_darwin_platform_view_focus --test flutter350_focus_lifecycle \
  --test flutter350_owned_focus_scopes --test flutter350_platform_view_controller_lifecycle \
  --test platform_views -- --test-threads=1
```
