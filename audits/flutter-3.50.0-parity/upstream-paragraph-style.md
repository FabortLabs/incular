# Paragraph directions and scaled style

Both pinned `painting/text_style_test.dart:305,606` pass. The public
paragraph style preserves the supplied LTR/RTL base direction and defaults
to 14 logical pixels without turning unspecified typography into explicit
family, weight, or style overrides. The value derived from 10 × 2.5
equals the one derived from an explicit 25 at normal scale.

The independent authored Flutter fixture also scales a forced strut from
12 to 30. With the pinned test font, both scaled and explicit settings
shape the same two-line paragraph at width 100 with matching height,
preferred line height and alphabetic baseline. The focused native test
uses the same strut scaling in the production TextPainter. The additional
fixture is not counted as an upstream registration.
