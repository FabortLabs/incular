# AnimatedSwitcher disposal, custom transitions, and child state

Four unchanged registrations in `widgets/animated_switcher_test.dart`
passed on pinned Flutter 3.50.0, and all four mounted Rust cases pass.

- **Disposal:** replacing the switcher after 50 ms leaves no animation
  frame scheduled. This also holds when the switcher actually has an
  incoming and outgoing animation at the moment of removal.
- **Custom transitions:** the layout builder mounts a real column and
  receives keyed transition subtrees. The transition builder receives an
  animation and uses a mounted SizeTransition, whose height moves from
  100 to 50 as an outgoing child reverses through the midpoint. The
  layout wrapper and transition keys remain stable.
- **Retained state:** the three keyed stateful children keep their actual
  identities through overlapping transitions. At the original sample
  the three opacities are 0.4, 0.4, and 0.1. Settling removes the first
  two entries and keeps the same third state.
- **Isomorphic update:** replacing unkeyed text "1" with text "2" changes
  the actual published labels without starting a fade. There is one
  mounted transition at opacity 1 before and after the replacement.
