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

All three originals stay partial: no corresponding persistent
Flutter platform-view element or public attach/detach delegate is
present in Incular. The late menu, owner handoff and toggle outcomes
were observed directly through the actual DOM projection instead.
