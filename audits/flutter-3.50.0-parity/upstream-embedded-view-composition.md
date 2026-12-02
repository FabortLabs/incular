# Browser and Android embedded-view composition

All 13 unchanged `widgets/html_element_view_test.dart` registrations
passed on pinned Flutter in headless Chromium. The fixture uses a
test platform-view registry inside the browser, with real DOM elements
for the tag-name cases. It checks creation and parameters, callback
delivery, resize, factory replacement, disposal, retention through a
tree change, semantics, invisible views, and opaque versus transparent
hit behavior. Font-fetch warnings did not prevent the assertions
from running. The ordinary sandbox did not allow Chromium's local
socket operations; the successful run used the Cloud machine's
local headless test process.

Four more pinned VM cases in `widgets/platform_view_test.dart` passed.
AndroidViewSurface starts with its texture branch, uses its view
branch when requested initially, and switches branches after a
simulated creation callback requests view composition. These are
controlled framework tests, not an Android emulator or a real device.
A non-web Flutter app can construct HtmlElementView, but mounting it
raises Flutter's target-specific unimplemented error.

All 17 registrations remain reference-only. Incular's browser
adapter uses WGPU canvases and has no HtmlElementView descriptor or
host DOM view factory/placement. Its portable platform-view runtime
can lay out placeholder geometry and emit host commands, but that is
not AndroidViewSurface's engine TextureLayer/PlatformViewLayer split
or a real DOM node. No native rendering result is claimed for any
of these contracts and there is no renderer substitution.
