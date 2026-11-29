# Scoped TickerMode propagates force-frames separately from muting

Five pinned `widgets/ticker_mode_test.dart` originals passed.
Nested enabled gates use AND: a child cannot turn its tickers
back on when an ancestor is disabled. Real native controllers
receive the original four-tick combinations. The independent
force-frames values use OR, so either enabled scope can request
forced frames without changing the mute state.

Incular now exposes both effective values and applies the forced
flag to actual retained scheduler tickers. The native single-
and multiple-ticker widgets keep the same child build throughout
false → true → false changes. A separate observer sees a scope's
enabled=false and forceFrames=true together without treating it
as unmuted. Twenty focused TickerMode, visibility and suspended
application scheduler tests passed. Incular uses retained
controllers rather than Dart's ticker-provider mixins.
