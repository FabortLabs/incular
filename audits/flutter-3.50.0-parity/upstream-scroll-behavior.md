# Pinned Flutter ScrollBehavior

Reference: `packages/flutter/test/widgets/scroll_behavior_test.dart`.
Native target: `cargo test -p incular-widgets --test scroll_behavior`.

## Inherited policy and decorators

The four original registrations passed, including all six platform
variants for the explicit scrollbar (:35). Native tests call the actual
`build_scrollbar` method without a controller; it is a no-op on mobile
and gives a precise programmer-error diagnostic only on enabled desktop
bars. With a controller it mounts a raw scrollbar render object. A
disabled bar does not require a controller, even on desktop.

Equivalent copies do not notify or rebuild an inherited reader (:84).
Switching from clamping/least-squares to bouncing/iOS velocity tracking
updates the reader and the existing scroll position, retains its
attachment, and preserves 600 px viewport and 400 px following extent
(:91). The native behavior can override the built-in velocity tracker
kind independently of platform and physics; it does not introduce
Dart-style subclassing.

Flutter Android defaults to glow without a design-system override
(:134). A real held drag paints one glow path and no stretch filter,
both with the automatic policy and when explicitly applying the
public decorator to a scroll view with automatic decoration disabled.
