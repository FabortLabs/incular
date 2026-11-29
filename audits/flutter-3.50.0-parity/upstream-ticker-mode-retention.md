# Ticker ownership survives scope changes and covered routes

Five pinned `widgets/ticker_mode_test.dart` originals passed.
Changing enabled mutes or unmutes live single- and multiple-ticker
widgets without rebuilding them. Replacing the TickerMode ancestor
keeps the globally keyed ticker owner's element and applies its new
ancestor's mute policy. The native context is refreshed once on
that change; the pinned reparenting cases assert retained state and
muting, not zero rebuilds across reparenting.

A mounted Navigator shows a new opaque route and hides the old one.
Both old ticker owners stay mounted and stop advancing without a
new build, while only the new route's glyphs paint. Twenty-eight
focused ticker and Navigator tests passed.
