# Scrollable platform response

The exact originals at `widgets/scrollable_test.dart:499,525` passed
on all six target-platform variants of Flutter
`ab2912035e160d9cad6306df307576da6128ebdb`. The focused native
runtime tests repeat the same platform policy matrix.

- A vertical wheel over overflowing content with disabled user
  scrolling leaves the position at zero and reports exactly one
  `allowPlatformDefault = true` response.
- With Shift held, the same vertical wheel is accepted by a
  horizontal view and reports exactly one `false` response. Once
  Shift is released, the vertical signal cannot move that view and
  reports exactly one `true` response. Both positions are observed.

Native hosts with a discrete wheel signal can now receive the result
through `Runtime::handle_pointer_scroll_with_platform_response`.
This API reports both outcomes, unlike the older fallback-only
distance adapter. It shares the production scroll arbitration and
the same live, inherited modifier policy as standard input ingress.
No particular OS fallback action is emulated or claimed.

Both focused cases passed, with 16 neighboring input and modifier
regressions also passing.
