# Ticker ownership survives scope changes and covered routes

Five pinned `widgets/ticker_mode_test.dart` originals passed.
Changing enabled mutes or unmutes live single- and multiple-ticker
widgets without rebuilding them. Replacing the TickerMode ancestor
keeps the globally keyed ticker owner's element and applies its new
ancestor's mute policy. The original pinned reparenting cases assert
retained state and muting, not a build count.

The authored `ticker_scope_pure_builder_test.dart` additionally reuses
the exact same globally keyed Builder while replacing its local-keyed
TickerMode ancestor. Its live ticker changes mute policy without another
build when the Builder does not read TickerMode. If it calls
`TickerMode.of`, the retained Builder instead receives exactly one new
build at each effective change and reads `true, false, true`. Two
Incular assertions previously required a needless rebuild of the pure
Builder, contrary to the pinned reference; the focused native tests now
exercise both cases without changing the scheduler or skipping a check.
The two authored Flutter probes and all 20 focused native ticker tests passed.

A mounted Navigator shows a new opaque route and hides the old one.
Both old ticker owners stay mounted and stop advancing without a
new build, while only the new route's glyphs paint. Twenty-eight
focused ticker and Navigator tests passed.
