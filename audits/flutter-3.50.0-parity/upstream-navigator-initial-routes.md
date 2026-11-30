# Navigator initial named routes

Pinned Flutter cases in `packages/flutter/test/widgets/navigator_test.dart`
and their native fixture in
`crates/incular-runtime/tests/flutter350_navigator_named_settings.rs`:

- :2734 starts at `/A/B/C` without a registered `/A/B`. The gap is
  requested but does not trigger unknown-route recovery. Root, A and
  ABC are committed in order before observers run. Only ABC is visible;
  popping from ABC's mounted context reveals A and removes ABC while
  leaving the original root mounted offstage.
- :2765 requests the same destination with only root, A and AB
  registered. It reports Flutter's debug warning through the shared
  framework handler, discards every provisional page, and rebuilds
  and commits only the visible root. The named WidgetsApp path and its
  [mounted report fixture](upstream-navigator-named-retention.md#initial-generation)
  now match too.
- :2851 and :2877 distinguish a null route generator with no fallback
  from a fallback that also returns null. The native error has the
  same ordered summary, description, and typed NavigatorState
  diagnostics property, same paragraph wrapping and indentation, and
  the actual navigator's opaque identity. Both leave history and
  revision untouched.
- The positive fallback control proves only the required root uses the
  unknown-route factory. A subsequent initialization fails before
  calling either factory or changing the live route.

All four listed pinned cases and all eight focused native fixtures
passed. The reference run also passed :2905; its overlay-entry
opacity comparison is tracked separately.
