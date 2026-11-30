# One shortcut with several candidate intents

Pinned `widgets/shortcuts_test.dart:1223` (`Shortcuts Shortcuts support multiple intents`)
passed unchanged. Native `space_scrolls_the_primary_view_until_a_focused_activate_action_takes_priority` uses a real mounted
WidgetsApp, a primary ListView and a focusable colored child:

1. With focus outside the button, Space scrolls the real primary viewport
   by 448 pixels; the button's state does not change.
2. PageUp returns to zero, then Tab transfers primary focus to the actual
   button. It remains at its initial color.
3. Two Space presses alternate the button's paint color without moving
   the viewport.

`PrioritizedIntents` can contain intents from different Rust command types.
Selection uses the current focused action context each time. An authored
native control verifies that a disabled candidate yields to the next
enabled candidate, but an enabled candidate that returns Ignored does not
start another action in the same group. Existing scopes and key-event
dispatchers are still used. The neutral native app uses its normal keyboard
defaults for PageUp and Tab; the prioritized Space mapping is explicit.

- Native: `cargo test --locked --offline -j1 -p incular-runtime --test flutter350_prioritized_intents -- --test-threads=1`.
