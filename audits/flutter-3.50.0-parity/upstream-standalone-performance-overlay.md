# Standalone performance overlay

The unchanged Flutter 3.50.0 smoke test,
`widgets/performance_overlay_test.dart:9`, passed after pumping the
default widget and then the all-enabled one. The Incular runtime test
drives the same default-to-all-enabled update at the application root,
with no external directionality or manual installation. The default
does not paint a panel or subscribe to metrics. The all-enabled widget
paints the actual host panel and subscribes; switching back releases
that subscription and removes the panel. The existing explicit
installation path still paints and reuses its retained layer after
relocation. All ten focused overlay/diagnostics tests passed.

An additional pinned Flutter probe checks the mask and geometry:
the default is mask 0 and 800 × 0 under loose constraints; the same
render object receives mask 15 on a live update without invalidating its
cached zero height. A cold mount of the enabled overlay is 800 × 160.
This is evidence about Flutter's current layout lifecycle, not a claim
that Incular's diagnostic panel has equivalent geometry or engine
graphs. Incular currently exposes only the default and all-enabled modes
for this widget, not the independent graph/statistics bits.
