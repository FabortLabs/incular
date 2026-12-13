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

## Registry membership and validation

The pinned original control and missing-registry cases are lines 16 and
80. The native explicit registry records the actual mounted radio and
exposes its focus node, value, enabled state, and tristate configuration.
A pointer activation writes the controlled value; updating the registry
value rebuilds the same focus node and selects the radio without a second
registration. Replacing the registry or removing the radio retires the
old membership. Disabled clients remain registered, but their focus and
navigation remain ineligible.

An enabled radio with neither an explicit nor inherited registry reports
the same reason before its visual mounts in debug. Unlike Dart's
constructor assertion, Rust resolves mounted inheritance before deciding
whether the registry is missing. Incular's direct controlled callback is
a valid existing alternative, and a disabled radio needs no registry.

Two older fixtures accidentally used i32 radio values in a u32 group;
they now exercise the intended real group. All 32 selected native raw
radio, scope, semantics-role, and public facade checks passed.
