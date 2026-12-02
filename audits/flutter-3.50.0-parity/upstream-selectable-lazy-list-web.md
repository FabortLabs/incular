# Jump through a lazy list of selectable rows on desktop web

Flutter 3.50.0's unchanged `widgets/selectable_region_scroll_test.dart:11`
passed in Chromium for its three desktop overrides (Linux, macOS,
Windows). It mounts 200 lazily built three-line SelectableRegion rows
and pumps after a 5,000 logical pixel jump with no framework exception.
The browser could not fetch optional remote Roboto; the original has
no glyph-metric assertions and all three cases executed and passed.

The Incular WASM browser fixture mounts the same 200 lazily built
three-line selectable rows and installs the real DOM selection adapter.
It checks that row zero initially exists, jumps the actual controller
to 5,000, then verifies the exact final offset, that row zero is no
longer mounted, and that a different row has visible text geometry.
All three desktop target overrides ran inside Chromium, alongside the
existing DOM menu, range, touch and browser focus checks. These are
browser-host and scroll-layout checks, not pixel/font comparisons.

Reproduce the native comparison with
`native-probes/browser-selectable-region/run.sh PATH_TO_CHROME --no-sandbox`.
