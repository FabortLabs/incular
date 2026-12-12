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

The Android originals remain reference-only at this boundary.
The browser host supports built-in tag and registered factory allocation
above the WGPU canvas. Remaining browser gaps are recorded per case. AndroidViewSurface's engine
TextureLayer/PlatformViewLayer split remains independent.

## Hosted tag lifecycle

The focused [live browser test](check-web-html-view.py) uses Incular's
actual WGPU canvas and portable PlatformViewLink. Before host support,
Chromium renders the canvas but never creates the node or acknowledges
the view. With the bridge, the browser installs a real DIV, reports
one creation callback, changes its layout box from 200 × 100 to 100 × 50
without replacing the node, and disconnects that same node on unmount.

The Web host places the clipped DOM slot above the canvas; no different
renderer is used. It cannot sandwich the node between canvas layers,
and this fixture does not cover native focus, opaque/transparent input,
hidden tags, or a public raw-element callback. The authored host probe
therefore adds no upstream registration credit.

## Public tag constructor

Pinned Flutter's five `HtmlElementView.fromTagName` originals cover
the default visible tag, invisible tag, raw DOM callback, opaque
default input, and transparent input. Incular's public browser
constructor reserves the same constrained space and gives the host
the tag, visibility and input policy. Its creation callback receives
the actual element before insertion, and its ID callback runs once.

The live Chromium control retains a centered 200 × 100 DIV while
resizing to 100 × 50, removes it, then allocates an invisible SCRIPT
and a visible TABLE with transparent input. The raw callback mutates
an attribute on each detached element, which is read back from the
same inserted node. The SCRIPT stays connected with no visible size.
The TABLE retains its browser-default table display; no forced generic
block mode is applied. The fixture issues real mouse events over an
underlying green tap target: default opaque keeps the count at zero,
while transparent reaches the widget once.

The app-facing callback and these two hit outcomes pair. The tag
construction rows remain differences because Incular uses its own
typed browser host request, not Flutter's visible/invisible factory
registry names or encoded parameter map. Above-canvas placement is
still not full layer interleaving. The tag fixture does not establish
render identity across tree moves or accessibility placement.

## Registered view factory lifecycle

Chromium mounts one real registered DIV with the reserved ID and absent
creation parameters. It delivers one callback, changes the CSS bounds
from 200 × 100 to 100 × 50 without remounting, then replaces that node
with a SECTION from a different factory at the next ID. Two views using
the same factory then independently receive the exact JSON string
"foobar" and number 123. Removing the widget tree disconnects both.

Duplicate registrations leave the original factory intact. A separate
authored case attempts to use one DOM node for two live view IDs. The
second request is rejected without stealing the first node, and the
same node can be reused after the first view releases it. A browser
weak set tracks that ownership without scanning all views. Factory
callbacks execute outside the registration map borrow.

These comparisons cover the original registered creation, creation
callback, parameters, resize, type change and disposal outcomes. Rust
accepts JSON values for creation parameters rather than arbitrary Dart
objects. Global-key retention and accessibility placement are compared
separately below; browser layer interleaving is still open.

## Keyed identity and browser accessibility

The unchanged Flutter tree-retention and semantics registrations
(:211 and :243) passed in Chrome. In Incular's live browser fixture,
a GlobalKey moves a registered DIV from the center (300, 250) of an
800 × 600 viewport to the bottom right (600, 500) without changing its
platform ID or DOM object and without repeating the creation callback.

The embedded leaf appears at (600, 500), sized 200 × 100, with the exact
registered view ID and no physical semantic child. The web projection
links to the mounted DOM slot using ARIA ownership; the native element
keeps its physical parent and browser placement. Chromium's computed
accessibility tree places the registered native region under that
virtual owner. Removing the widget clears its visible node and semantic
projection. Flutter exposes a local zero-origin rectangle and a separate
translation matrix in its test, whereas the Rust browser path publishes
the resolved window-space rectangle. That representation remains a
paired difference, not an exact Flutter transform API claim.

## Creation before layout

The pinned authored `html_view_zero_layout_test.dart` starts with
tight zero-size constraints and uses the real Flutter widget with a
controlled platform-view method handler. Flutter sends one Create and
delivers its ID before the view measures any nonempty pixels. Growing to
100 × 100 does not issue a second Create; removal disposes the same ID.

The native baseline rendered the page but withheld the browser callback
while the view was empty. The public HTML widget now requests layoutless
creation through the existing controller path. Chromium receives the
actual DOM element at zero size; widening attaches that same object at
100 × 100 without another callback, and unmount disconnects it. Other
portable platform-view controllers keep their existing default of
waiting for useful layout. This authored case adds no upstream count.

## A scrolling page can move the embedded canvas

The live [embedded-scroll check](check-web-html-embed-scroll.py) hosts
the app in a page-owned 600 × 400 canvas inside a scrolling div,
with a real 200 × 100 HTML view. The browser moves the canvas without
changing the app's window-local layout. In the old host a scroll
moved the canvas to y=20 but left its HTML slot at the prior page
position. The HTML overlay is not part of the canvas itself.

The host now remeasures each affected canvas once on external scroll
or resize, keeps the existing DOM node, and intersects the runtime's
visible rectangle with the viewport and browser scroll clips. When
the visible part is exactly y=30 through 60, the host exposes a
30-pixel slot: mouse hits reach the DOM only inside it. Scrolling
farther hides the same connected node, and returning restores it
without another creation callback. The semantic overlay follows the
canvas's same page-space movement. The scene still uses wgpu WebGPU.
This authored host check adds no original registration credit.

## Initial keyboard focus without page scrolling

An embedded canvas still receives keyboard input immediately. In the
live Chromium page, it is the active element and a real KeyA event
arrives at it before any click. The former Winit focus call moved the
enclosing scroller from 0 to 70 px during startup. The browser adapter
now focuses the canvas with preventScroll, preserving the enclosing
scroll offset while the same key still reaches the app. This authored
host regression does not add an upstream registration.


## Native HTML-view fallback

The exact pinned `widgets/platform_view_test.dart:4389` passed. A Flutter
native app can construct the HTML view; building it reports an
UnimplementedError. Incular formerly gated the entire descriptor out of
native compilation. The native build now accepts the same registered
descriptor. Construction and conversion are silent; mounting it reports
one typed unsupported-widget diagnostic and keeps the error in the
100 × 100 slot without changing the neighboring render. Neither mounting
nor removing the unsupported widget sends platform-view commands or runs
its creation callback. A second idle frame does not repeat the error.

The native report is a Rust framework diagnostic, not a Dart
UnimplementedError. APIs that receive real raw DOM elements remain
browser-only. The unchanged pinned case and six focused native web-crate
checks passed. The browser example was also rebuilt for wasm32 with
only the WebGPU backend and run in Chromium with ANGLE Vulkan. The
existing live fixture passed creation, resize, raw detached callbacks,
opaque/transparent hit behavior, keyed retention, accessibility,
registered factory parameters, zero-to-nonzero layout, and disposal.
This rechecks existing browser claims; it adds no upstream credit.

## Custom rectangular ancestor clips

The authored [pinned Flutter probe](reference-probes/test/embedded_custom_rect_clip_test.dart)
mounts a real 200 × 120 PlatformViewSurface with a test controller. Its
PlatformViewLayer keeps the same view ID and uncut layout. The retained
ancestor clip moves from (20, 10) to (60, 10), opens completely when
clipping is disabled, and restores the first 100 × 100 window. The
same render object remains mounted throughout.

Before the fix, Incular's host received an uncut 200 × 120 visible
rectangle even though the retained compositor had committed the
custom ClipRect. The placement now intersects that committed
rectangle in window coordinates, without calling the clipper again.
The layout and host ID remain unchanged; disabling the clip returns
to the previous layout-bound placement. The 45 focused platform-view
checks and six placement checks passed on Linux. A separate live reclip
changes the host rectangle from the paint notification, invokes the
clipper only once, and emits neither another request nor another clip
calculation during the following quiet frame.

The Chromium WebGPU fixture retained the same mounted HTML node and
creation count while moving, disabling, and restoring the clip. Two
browser screenshot samples changed from DOM blue / canvas green to
green / blue, then blue / blue with clipping disabled, and back to the
first pair. Chromium's actual DOM hit test returned the embedded node
only at the corresponding visible points. The earlier creation, resize,
factory, accessibility placement, and disposal checks also passed.

This comparison concerns a rectangular ancestor clip. It does not
verify curved native masks, overflow beyond the ancestor layout, or
Android's separate asynchronous texture resize and composition
behavior. These authored checks add no upstream registration credit.
