# PageView layout options, controller handoff and pre-layout commands

All eleven pinned originals selected here pass. Rust boundary target passes 3/3; controller-edges target passes five and intentionally fails one.

## Boundary geometry

- :1173 now matches the actual viewport paint coverage; see the dedicated recheck below.
- :1207 and :1223 now pair for the observed configuration and the original
  no-exception regression; see the empty/end-padding recheck below.
- :1304 matches. Controller attach and detach callbacks fire exactly once on mount and explicit removal, respectively.

## Retained controllers

- :1384 and :1413 match. An added controller can drive pages 0, 1, 2; rebuilding without an external controller is safe and shows page 0 when no prior selection was made.
- :1392 and :1404 now compare rejection after swapping or removing the
  controller, and verify that all three pages remain controllable only by
  the live attachment.
- :1572 partial mismatch. Flutter's first child build reads a null page while content dimensions are unavailable, then sees a number after rebuild. Incular's child builder already reads Some(0) on the first invocation and still reads Some(0) after rebuilding. Rust schedules an equivalent descriptor rebuild programmatically instead of tapping the fixture button.
- :1624 and :1650 now use an actual mounted Navigator underlay and
  compare attachment before its first layout.

Run cargo test --locked -p incular-runtime --test flutter350_upstream_page_boundary_layout and cargo test --locked -p incular-runtime --test flutter350_upstream_page_controller_edges.

## Attachment validation and PageView cache options

This section records the state before the later opt-in cache changes.

All thirteen selected originals passed on the pinned reference. The extended controller-edge binary has seven passes and two intentional failures.

- :1463 and :1490 partially match the safety boundary: both frameworks prevent the command from ambiguously driving two live views. Flutter allows both attachments but asserts when animate/jump is invoked. Incular rejects the second live attachment earlier with DuplicateScrollAttachment at layout. No matching assertion-message contract is claimed.
- :1515 and :1548 partially mismatch: Flutter rejects a request on a controller never attached to any PageView. Incular deliberately queues it; a subsequently attached view is already on page 2 before the next explicit command. The unrelated view stays on page 0. Once attached both support commands normally. These rows flag the deferred behavior for a compatibility decision rather than requiring the Dart exception type.
- :1701 and :1763 partial match: the cold default PageView mounts only page 0 and exposes only its label, where Flutter's default false setting does the same. The true branch, where a full adjacent page is mounted and exposed semantically, is not configurable on the Rust PageView.
- :1678, :1730 and :1794 are reference-only. Explicit, changing, and inconsistent ScrollCacheExtent/allowImplicitScrolling combinations are not exposed in the Rust descriptor.
- :1818, :1847, :1884 and :1914 are reference-only. The Flutter cases check reveal from a mounted implicit-cache neighbor or physics-wrapper updates. Incular's ordinary Scrollable ensureVisible path and default zero-cache PageView do not exercise these contracts.

## Independent shared-controller positions

Pinned :1463 and :1490 now pair. Both live PageViews lay out at
800 × 300 with independent scroll positions. Jump and animate
reject the ambiguous group with “Multiple PageViews are attached to
the same PageController.” They leave both offsets and displayed
pages unchanged. The checked Rust methods return a typed error;
the existing bool and completion helpers report an unsuccessful
command without changing either position.

The authored pinned `shared_page_controller_position_lifetime_test.dart`
checks a direct move of the lower view, removal of the upper view,
a shared-controller jump after only the lower view remains, and
re-adding the upper view at page zero. The retained lower view keeps
its same position and mounted page. Each new viewport claims its
own metric lease; ordinary scroll controllers still enforce one
metric writer per position. The legacy raw handle remains available
for compatibility, while `positions()` exposes all live PageView
positions. Twenty-six targeted native cases passed; only the two
unchanged registrations earn credit.

## Precision-width raster control (separate from the Flutter text golden)

The pinned Flutter source test at :1253 uses a pre-recorded text golden that is not present in the local SDK checkout. The original remains open. An independently authored Flutter probe uses the original logical viewport width of 411.42857142857144 and same 300ms ease animation to page 2, replacing the font-dependent text with a 60×22 solid marker on a black 512×192 frame. Its native Windows wgpu counterpart uses the nearest representable f32 width. Both pass; interior, inclusive near-inside edge, and immediately outside samples match at device ratio 1. This confirms representative geometry/paint at that width, not text or golden equivalence.

Run Flutter with run-reference-probe.ps1 -Test page_view_fractional_width_raster_test.dart. Set INCULAR_DESKTOP_LIVE_TESTS=1 and run cargo test --locked -p incular-desktop --test flutter350_page_fractional_width_raster -- --nocapture.

After the live PageView position handoff repair, a previously unattached
controller's queued command no longer replaces the already visible page
when it takes over a retained viewport. Incular still accepts the
unattached request rather than raising Flutter's assertion, so the
`:1515` and `:1548` dispositions remain partial mismatches. Fresh mounts
still support Incular's pre-layout command API.

## Default implicit reveal is not an explicit scroll

An authored paired probe uses a 400px viewport and fraction 0.625. The
neighbor occupies x=250..500 and still contributes a semantic label.
Flutter leaves the default PageView at offset 0 for show-on-screen;
Incular previously moved to 100px. The repaired runtime leaves the
inner page stationary while still letting an ordinary vertical ancestor
reveal the target (100px in the paired nested fixture). The ordinary
single-scroll reveal regression remains green.

In the pinned Flutter opt-in control, the same reveal moves immediately
to 100px and snapping then settles back to 0. That is a different
behavior than never moving. Incular's opt-in API and cache defaults are
not covered by this default-path repair. Authored checks add no original
registration to the coverage ledger.

## Opt-in cache and implicit reveal

PageView now separates the implicit reveal policy from the actual cache
extent. The effective default is zero viewport lengths when disabled
and one viewport length when enabled. Explicit viewport multiples
are resolved at layout; pixel values stay fixed when the viewport
resizes. A mismatched explicit value/flag pair is rejected in debug.

Exact pinned registrations `:1678`, `:1701`, `:1730`, `:1763`,
`:1794`, `:1818` and `:1847` have matching behaviors. The tests check
which keyed pages actually mount, which semantic labels are present,
the retained page when the setting changes, the rejection paths, and
the actual final offset after an explicit or default cached reveal.
The authored pixel/viewport comparison resizes from 400px to 200px:
a fixed 300px cache grows from two materialized pages to three, while
a one-viewport cache still retains two.

A partly visible fractional page also matches both phases of the pinned
opt-in comparison: immediate movement to 100px, then a spring back to
0; the default continues not to move. At :1884, the unchanged Flutter
registration reads a distinct physics instance after switching from
false to true. The native counterpart reads a changed physics value on
the same live position, its previously captured value stays false,
and the newly cached neighbor reveals to page 1. Rust uses values
rather than Dart wrapper allocations. These checks compare portable
semantics and do not verify native screen-reader focus behavior.

### Rebuilding with an unchanged implicit policy

Pinned :1914 keeps the same Dart physics instance. Incular stores its
physics as a value rather than a Dart-style wrapper. The paired native
control rebuilds the mounted PageView twice and verifies the same live
position lease, unchanged effective physics and revision, no spurious
metrics notification, and the same cached neighbor element. A
supplemental pinned and native comparison rebuilds midway through the
original drive: the offset stays 100 px on the rebuild, reaches 200 px
at 500 ms and 400 px at completion, with one Start and one End. This
covers reuse under unchanged inputs, not pointer identity of a Rust
physics value. The changed case at :1884 separately verifies that the
new physics no longer has the old value or policy.

### Visibility of a retained semantic page

An authored paired check verifies the distinction between being cached
and being visible: offscreen page 1 is still present in the semantics
tree, but hidden. A reveal makes it visible and marks the now-offscreen
page 0 hidden. Incular retains both semantic identities while modifying
their bounds and visibility; an explicit hidden flag is not cleared
by geometry updates. Portable and AccessKit projection fixtures pass.
This does not reproduce a native screen reader session.

## First page read before content dimensions

Pinned essential assertions at `:1572` pass on both sides. The first
mounted child builds the null branch even though internal provisional
metrics already picked that child. Reading after layout returns page 0.
Tapping the rendered trigger rebuilds the same view and shows the
non-null branch. The existing zero-extent, controller-handoff, gesture,
cache, and lifecycle fixtures still pass. A separate lease test verifies
a stale attachment cannot expose a new viewport's provisional page.

## PageController attachment callbacks

The pinned `:1304` original and authored replacement test both pass.
Rebuilding with the same controller produces no extra callbacks. A
swap detaches the outgoing controller before announcing the incoming
one and retains the selected page. Removing the view detaches the
replacement, and remounting starts from the controller's initial page.
The native lease test covers duplicate claims, stale detach, and
intentional silent tree teardown. The Rust callback receives its
ScrollController handle; it does not expose a Dart ScrollPosition.


## Page commands require a live client

Both pinned exact detached-controller originals (:1515 and :1548)
now pair at the command boundary. A detached controller rejects both
operations and cannot move another viewport or change its own initial
selection on later attachment. Once a PageView attaches, the same
commands work and land on page 2. Flutter's debug API asserts;
Incular's existing boolean API returns false without mutating state.

The attachment records whether it drives page geometry independently
of whether the new viewport has published a usable extent. Commands
issued by the actual attach callback before initial metrics still
select the first laid-out target, and an attached zero-width view
still retains the latest target for resize. A shared ScrollController
driving a ListView does not become a page client. Handoffs, changes of
viewport kind, and prior metric ownership are covered by focused tests.

Incular keeps an opt-in `queue_initial_page` for intentional pre-attach
configuration and precedence over PageStorage. Use `with_initial_page`
for a regular initial default. The pre-layout Flutter originals
:1624/:1650 remain partial because they use a covered Navigator page;
the Rust fixture now makes the calls before metrics, but after real
attachment. Four pinned originals and 77 focused Rust cases passed.

## Actual viewport clip at the page boundary

Pinned :1173 passed. With exactly one page filling the viewport,
Incular recorded no clip despite exposing the default HardEdge
configuration. Flutter's fixed-extent sliver conservatively keeps
the clip if the last laid-out item reaches the target paint index.
The retained PageView sliver now uses the same comparison, including
equality, and keeps the existing overflow checks.

The native test locates the actual descendant viewport, not its
stateful wrapper, verifies its typed configuration and stable
identity, and compares the issued coverage on the exact 800×600
rectangle. The default publishes HardEdge and an update publishes
AntiAlias. An additional native control checks that save-layer
coverage requests isolation and that disabling clipping emits none.
All three focused PageView boundary cases passed. This compares the
retained paint command boundary, not exact edge rasterization pixels.

## Empty end padding and fractional width

The pinned :1207 and :1223 originals passed. A typed retained
fill-viewport query verifies that `padEnds` is true by default and
false after an explicit override, even on the same viewport with
zero materialized pages. The ordinary nonempty half-page fixture
still shifts its painted start from x=200 to x=0.

At the nearest representable Incular width to 392.72727272727275
and at the single-precision value on either side, all 366-page
fixtures mount page 152, jump to page 365 and lay it out at the
specified width without an exception. This pairs the original
failure-mode check, not the exact f64 arithmetic of Flutter.

The supplemental pinned clip control and native control both
distinguish an empty viewport and a short unpadded half page from
a full page exactly at the paint boundary. Only the full page
retains the conservative clip. All five boundary and nine implicit
cache tests passed, with no additional credit for the authored
control.

## Controller handoff and covered layout

All four pinned originals passed. For :1392 and :1404 a removed
controller has no client or page. Its attempts to jump to each of
three positions return false and leave the actual visible page unchanged.
The live controller drives all three pages. Rust's typed rejection
is the equivalent control for the Dart debug assertion.

The :1624 and :1650 test places the editor-independent PageView below
a real opaque Navigator route. The covered route has a live attachment
but no viewport dimensions and emits no paint. Both a jump and a 50ms
bounce-in request succeed while covered without reporting a completed
layout. Removing the cover shows only page 1, and the controller then
reports page 1. The supplemental pinned Flutter probe confirms the
same attachment and first-layout conditions.

Retained route entries now skip hidden measurement while allowing
constraint-independent builders to mount. A cold builder that needs
actual constraints still waits, and the normal Visibility/Offstage
measurement behavior is unchanged. All eleven controller, six
navigation-focus and one route-paint checks passed.

### Replacing a controller while the route stays covered

The separate authored Flutter and native controls combine the
controller-swap and covered-route behaviors. Controller A queues page 1
before layout while B has a different initial page (2). A detaches and
B attaches while the route is still covered. B's page remains unset
until dimensions exist, and the first visible frame paints page 1.
An explicit page 2 request from B before reveal replaces that pending
target. A warm control also swaps while covered and keeps the previous
measured page and dimensions before reveal.

The cold native control originally landed on B's default page 2.
The retained viewport now carries the startup page when attaching
a replacement, or publishes the earlier measured geometry if the
fraction is unchanged, without measuring the covered route. Visible
controller replacement and attachment conflicts keep their existing
paths. Three authored Flutter cases, twelve native controller cases
and six nearby navigation-focus tests passed. No original registration
credit is added for these combinations.

### Published bounds and reveal geometry

A later visibility change correctly clipped a partial page's published
accessibility bounds but accidentally used that clipped rectangle for
ShowOnScreen too. In the 400 × 200 control the node should expose a
150 × 200 rectangle starting at x = 250; its retained layout still
occupies 250 × 200. The reveal must see the full target: with implicit
scrolling enabled it moves 100px immediately, then returns to zero.
With the flag disabled it still leaves the page alone, and a nested
vertical ancestor can reveal the child by moving 100px itself.

The runtime now retains separate reveal geometry only for viewport-
clipped nodes. Explicit paint clips still affect both rectangles.
Both pinned Flutter probe controls and all 56 focused native tests
passed, including oversized rows in both axes and directions, clipped
portal semantics, and the default and opt-in page cases. These are
regression controls, not additional original-suite credit.

## Last page at the fractional Pixel 6 width

The unchanged `:1253` reaches its golden assertion, but the checkout
does not contain `page_view_no_stretch_precision_error.png`. This is
a partial comparison, not a claim that Incular matched the upstream
golden bitmap. The pinned
[`page_precision_reference_test.dart`](reference-probes/test/page_precision_reference_test.dart)
checks the same three pages, 411.42857142857144px width, 300ms ease
animation, disabled overscroll decoration, and styled double-underlined
text. At rest, page 2 fills the viewport and the text is centered under
a translation-only transform.

The native frame test covers the nearest f32 width and both adjacent
representable widths. It checks the final page rectangle, text center,
the retained transform, visible red glyphs, two yellow underline
stripes, and absence of a non-translation paint transform. It found
a separate numeric defect: a fully settled PageController sometimes
reported 1.9999999 instead of 2. Normalizing the logical read at the
nearest representable pixel avoids changing the physical offset or
hiding fractional motion. Native paint commands are not WGPU bitmap output.

## The original fractional text scene exposed an unrequested scrollbar

The unchanged `page_view_test.dart:1253` produced a local 800 × 600
reference PNG on pinned Flutter and matched it on a second run. This
recreates the original text, weight, color, and double underline; the
official remote golden was not fetched.

Incular settled exactly on page 2, but the animated raster differed
from the same static third page by 824 pixels. Every extra pixel was
in a translucent scrollbar thumb along the bottom of the viewport.
The neutral PageView now disables its own inherited automatic
scrollbar, as Flutter's `copyWith(scrollbars: false)` does. A
controller-scoped override leaves other scrollables' policies intact.
An explicit PageView behavior can still enable the thumb.

The regression drives the mounted page animation at the original
411.42857142857144 logical width (nearest native f32), then compares
all 480,000 pixels with a static page. They are now identical. A
separate actual render opts into the scrollbar and confirms it is
still possible. The complete cross-renderer image was also compared:
476,197 pixels match exactly; the 3,803 differing pixels include
text antialiasing, underline coverage, and a separately observed
extra trailing-space underline segment. This is a paired difference
for the original, not a claim of byte-identical text rendering.

### Trim only trailing breakable whitespace from text decorations

The same original revealed a separate text bug: after wrapping
`Third Page`, Incular's first underline was 48 px too long because
it followed the selectable range through the wrap separator.
The fix bounds decoration paint to the logical line's last
non-hanging character. It does not remove whitespace from caret
or selection geometry and does not remove interior or nonbreaking
spaces from decorations.

A [pinned Flutter probe](reference-probes/test/text_decoration_trailing_spaces_test.dart)
and native wgpu regression check actual yellow ink for wrapping,
hard breaks, explicit trailing spaces, leading/interior space,
all-space lines, NBSP, em space and an RTL paragraph. The RTL case
matches the 60 px decoration extent relative to its own glyphs,
but its line origin remains 20 px different in the unbounded-text
setup. The authored probe adds no upstream registration credit.

The unchanged fractional PageView and its static native control
still match all 480,000 pixels. Both engines now cover the same
21,314 pixel locations in the original frame; 3,611 pixels still
differ in their RGBA values. Both focused Vulkan checks passed.

### Keep the RTL box origin when text does not wrap

The above RTL differential was traced to alignment against the visible
60 px advance instead of the intrinsic 80 px paragraph width. For the
mixed-direction source `A A `, pinned Flutter puts the visible glyphs
at x=20–80 for RTL Start/Right and x=10–70 for Center. Left correctly
stays at 0–60. The trailing space is still selectable at the adjacent
20 px span on the left.

The unbounded renderer path now realigns against the natural text
width when there is a hanging RTL suffix. The native geometry test
exactly matches the wrapped and unwrapped cases, with and without
the space, for all four alignments. The wgpu fixture now matches the
absolute underline start and end as well as the glyph-relative
extent. The [pinned authored geometry probe](reference-probes/test/rtl_hanging_space_alignment_test.dart)
and all three focused native tests passed; no new upstream
registration is counted.
