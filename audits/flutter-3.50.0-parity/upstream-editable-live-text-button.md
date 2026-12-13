# Live Text action on the selection toolbar

The pinned original `widgets/editable_text_test.dart:142` passed. In the
native counterpart a neutral editable field uses a custom toolbar with
one Live Text action. It is absent before the toolbar opens. A real
touch hold opens selection, the visible button takes a real touch at
its laid-out center, and the supplied Live Text handler runs exactly
once. This case exercises action delivery, not camera/OCR availability.

The pinned channel-failure case at :207 also passed. The native built-in
action is offered only to a focused, unobscured, editable iOS client
with a collapsed selection and a Live Text host. The test activates
the actual menu item, observes the JSON method
`TextInput.startLiveTextInput` with null arguments on `flutter/textinput`,
and returns a mock host failure. The runtime reports a single error
with the same operation context without editing or unfocusing the field.
A stale action cannot start capture once the selection is noncollapsed.
No camera is opened by this test; the embedder provides the actual backend.
