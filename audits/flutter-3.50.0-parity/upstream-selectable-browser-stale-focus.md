# Selection menu ownership after focus leaves a region

Pinned Chromium replay: unchanged
`widgets/selectable_region_context_menu_test.dart:161`, :238,
and :362 pass in all four desktop-style web platform variants.
The cases respectively check that stale right clicks are ignored,
that only the active delegate can be detached, and that detachment
still happens after disabling the browser menu. They use the
original fake DOM platform-view registry.

Flutter's `SelectableRegion._handleFocusChanged` detaches its browser
delegate whenever it loses focus, even if browser menus are now
disabled. It clears retained selection only while resumed. An
inactive app preserves its retained selection, but does not preserve
the DOM menu owner.

The Incular native negative control confirmed that before the change
an active selection region could lose primary focus but keep
`How are you` selected. The same test in the inactive lifecycle
already preserved the selected text correctly.

Incular intentionally does not use Flutter's persistent DOM platform
view as its selectable surface. It projects a range temporarily for
the browser Copy menu. The corresponding browser test makes a real
right-click selection, changes retained focus, and checks whether a
late DOM contextmenu can still open for the old region. These are
different host mechanisms, not an assertion of identical DOM
composition or internal delegate objects.

The fix checks the effective retained focus ancestry, not just the
clicked paragraph. Moving from one control to another inside a region
keeps the selection. Leaving the region while resumed clears the
retained range; leaving while inactive retains the range. Both remove
the region's DOM projection, even after the browser menu was
disabled. Removing a retired Alpha region does not remove Beta's
projected DOM text after Beta has taken over. A new right click can
establish its own menu owner.

All eight focused native tests passed. The Chromium probe also
passed with actual DOM range ownership on Fuchsia, Linux, macOS,
and Windows policies, plus the existing mobile and outside-page
controls. It checks that a late contextmenu event cannot rearm
the old projection; it does not claim that already-visible native
browser chrome can be closed by the framework.

The late menu, owner handoff and toggle outcomes
were observed through the actual DOM projection. The focused full-file
comparison below records the persistent platform view and public
attach/detach mechanism as differences, not native APIs.

## Browser menu setup, toggles and teardown

All 12 unchanged registrations ran on pinned Chromium in the four
desktop-style target variants (48 tests passed). The :117 words test
also printed one uncaught exception notice from the fake Flutter
platform view per variant, while its selection event assertions passed.
The reference harness used the pinned web package version 1.1.1.

- **66, 89, 421:** Incular doesn't mount the permanent full-size DOM
  view or its stylesheet. Programmatic focus alone creates no node.
  Right-click temporarily creates one aria-hidden, pointer-inert span;
  repeating the action creates no duplicates or stylesheet. Synthetic
  presses for all five buttons are not intercepted by that span, unlike
  Flutter's permanent view. The canvas retains its own input policy.
- **117, 161, 238, 292, 318, 362, 391:** real right-click selects
  the word and establishes the DOM selection. Blur and disposal clear
  the projection even when native menus are toggled off; detaching a
  retired region doesn't disturb a new owner. Flutter observes an eager
  attach/detach delegate and dispatches an internal SelectWord event.
  The native tests observe the actual browser range and temporary menu
  ownership rather than reproducing that service or DOM topology.
- **196 and 447:** an actual right-click event on a disconnected old
  projection is harmless and cannot rearm the canvas. Rebuilding a live
  region while repeatedly toggling the browser option preserves its
  mounted label. With the option enabled a real click selects “are”;
  Linux's fallback when disabled shows Select All without a Copy action
  for a collapsed range. The new tests compare the safe outcomes, not
  browser-managed native menu chrome.

The WASM replay also exposed a separate real regression in already
covered Fuchsia selection handle drags: applying a fade outside a
caller-supplied Positioned inserted Opacity between it and its Stack.
The fade now wraps the artwork inside that Positioned, retaining the
handle's placement and key. The Chromium probe again passes actual
long-press and both handle drags. All 23 focused native handle tests
passed, including actual mounted rectangles and both endpoint fades.
