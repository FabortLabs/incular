# Router: post-frame reporting, explicit history, and redirects
Pinned Flutter: `packages/flutter/test/widgets/router_test.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Compared behavior |
| --- | --- |
| 601, URL reporting | Exactly one implicit report after each frame for initial startup, a delegate URL update, an identical URL with changed state, and a handled back request. The native tests inspect the mounted label and assert that no report leaks out before the frame. |
| 672, explicit navigation and neglect | A real tap changes the URL with neglect, then forces a navigate report to the same route without changing delegate state. The explicit modes last for one frame only. |
| 757, neglected change still updates provider | The ignored navigation intent replaces the history entry but still updates both the displayed route and the provider. |
| 814, same-location state change | A real tap updates the route's state with the same URI and emits a single implicit report. |
| 1463, operating-system route redirect | The host asks for `/doesNotExist`; the parser selects `/404`, which renders and is the only reported destination. |

The native regression also verifies coalescing two changes into the latest
report, and cancellation when a router is removed while its descriptor
remains referenced. A scoped history handle can be captured in Rust event
callbacks without retaining a borrowed BuildContext.

The linked WebAssembly probe uses the actual BrowserRouteInformationProvider
in headless Chromium. It checks implicit push, semantic query replacement
with original spelling, explicit neglect across URLs, explicit push to an
identical URL, and Back restoring the earlier state at that same URL.

Verification: five original Flutter tests, six focused native cases, 21
related native regressions, and the Chromium probe passed.

```sh
bash audits/flutter-3.50.0-parity/native-probes/browser-router-history/run.sh /path/to/chrome
```
