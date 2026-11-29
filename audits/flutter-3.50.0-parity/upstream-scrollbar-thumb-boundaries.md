# RawScrollbar thumb overscroll follows both platform and physics

Pinned `widgets/scrollbar_test.dart:906,953,1026` passed,
including Linux, macOS, Windows and Fuchsia clamping variants,
and Android and iOS bouncing variants. A real touch drag starts
at (797, 45) on the six-pixel thumb and moves ten pixels upward.
Clamping physics keep the offset at zero on every target; desktop
and Fuchsia also clamp the thumb when the viewport itself can
bounce. On Android and iOS with bouncing physics the offset drops
past −66, the thumb shrinks from 90 to 80 logical pixels, and a
release settles the overscroll. The composed native bouncing
and always-scrollable options express the allowed boundary.

Before the fix the retained thumb always clamped, even for those
mobile views. It now applies the attached position's physics
without starting a spring during the owned press. A separate
existing test also caught track paging starting a frame late:
the Runtime now admits a held track page before sampling scroll
animations at the deadline. Forty-five focused input, cursor,
paint and padding tests passed. Default transparent track ink
and explicitly enabled borders are unchanged.
