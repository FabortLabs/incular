# Named Navigator replacements and secondary animation

All five unchanged Flutter 3.50.0 registrations in
`widgets/navigator_test.dart` passed. Their native counterparts live in
`crates/incular-runtime/tests/flutter350_navigator_replacement_secondary.rs`.
They use real mounted named routes and send pointer down/up to the
transformed center of the actual 16-pixel text, not to a stale position
from before the animation.

- :1094 replaces root with A and A with B. Only each new page remains
  visible and the replaced stack entries do not mount again.
- :1126 checks A's secondary animation moves after B's push, holds
  at 1.0 during C's replacement, and follows C after root is removed
  via a tap at 200 ms. After settling, changing C's controller
  immediately changes A's secondary animation to the same value.
- :1191 removes B via its own onscreen tap at 200 ms, while A and B
  are both present. The original root returns with primary animation
  1.0 and secondary animation 0.0; neither replacement route remains.
- :1244 verifies the same nested fractional slides: at 16 ms the
  root's actual global x moves left while A enters, then A settles
  farther left and moves left again as B replaces it.
- :2194 taps through A, B and C, then replaces the offstage B with D.
  The observer sees only the expected replace after the earlier
  pushes with their actual predecessors; C remains the active page.

All five focused native fixtures passed without another production fix.
