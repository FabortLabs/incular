# TickerMode merging, fallback and suspended frames

Pinned originals `widgets/ticker_mode_test.dart:317,336,354,372,406`
passed. A merge can opt in to forced frames without overriding a
disabled ancestor. An explicit true still cannot unmute that
ancestor; a local false can mute an enabled parent. Without any
scope the fallback is enabled with no forced frame requests.

The native fixtures check the actual scheduler ticker's forced
flag and whether animation time advances during a frame. An
authored runtime control additionally suspends the whole app:
a forced active ticker still draws there, but a muted forced
ticker cannot drive the suspension loop. Twenty-three focused
widget and runtime tests passed.
