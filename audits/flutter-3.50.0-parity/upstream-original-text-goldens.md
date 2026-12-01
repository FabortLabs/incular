# Original centered and background text goldens

Reference: Flutter 3.50.0 framework commit `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/text_golden_test.dart`. The replay runs the two
unchanged Flutter registrations and compares their generated PNGs with actual
200×100 WGPU readbacks from the corresponding retained Incular widget trees.
It extracts the tester's default embedded **FlutterTest** face directly from
the pinned engine. The OpenGL backend requires a real WGPU adapter; a missing
adapter is not a pass.

`bash audits/flutter-3.50.0-parity/replay-original-text-goldens-linux.sh`

| Original capture | Exact pixels | Pixels differing by more than 1 byte | Maximum channel error | Sum per-pixel maximum channel error |
| --- | ---: | ---: | ---: | ---: |
| Centered | 19,860 / 20,000 | 140 | 157 | 17,850 |
| Centered.wrap | 19,482 / 20,000 | 518 | 157 | 61,348 |
| Background | 19,720 / 20,000 | 280 | 29 | 5,040 |

Centered and Background differ only on rows y=0 and 14, with half-coverage
glyph edges in Incular instead of Flutter's full/empty edge rows. The wrapped
image also differs on rows y=14, 28, and 42 at line transitions. The centered
glyph interiors and the independent translucent background paints away from
those rows agree exactly. See [editable selection paint](upstream-editable-selection-paint.md#why-the-last-glyph-rows-differ)
for the separately reproduced TrueType interpreter difference at 42 device
pixels per em. Both registrations remain paired mismatches; successful capture
is not a parity pass.

The first comparison used the tool's similarly monospaced static Ahem face
and is superseded by these exact-face captures. Ahem has different vertical
metrics and cannot establish raster parity with FlutterTest.
