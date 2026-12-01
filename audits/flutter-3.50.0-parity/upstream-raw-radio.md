# Design-system-neutral RawRadio

## Mounted effects and spoken hints

Pinned `widgets/raw_radio_test.dart:54,104,140,171` passed. A tap on an
explicitly disabled radio leaves its registry unchanged. The original
zero-size scene includes Directionality and a Text visual; the native
mounted radio also lays out to exactly zero without crashing.

Both Apple targets publish an explicit selected state, including false.
An unselected radio has the localized hint; a selected radio has no
duplicate spoken hint. All six targets publish the checked state.
Android, Fuchsia, Linux, and Windows omit the independent selected flag
and hint. The pinned authored probe verifies both states on six platform
variants, plus a localized French hint. Native coverage exercises the
portable semantic nodes, including the translated label from a scoped
application catalog. It does not claim speech output from OS screen
readers. With no catalog override, Incular uses the standard English
label rather than requiring a Flutter-specific localization delegate.

Eighteen native checks passed across RawRadio, mounted RadioGroup,
and retained semantic inspection.
