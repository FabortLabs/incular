# Original centered and background text goldens

Reference: Flutter 3.50.0 framework commit `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/text_golden_test.dart`. The replay runs the two
unchanged Flutter registrations and compares their generated PNGs with actual
200×100 WGPU readbacks from the corresponding retained Incular widget trees.
It uses the pinned Flutter checkout's Ahem font. The Incular capture uses the
OpenGL backend and requires a real adapter; a missing adapter is not a pass.

`bash audits/flutter-3.50.0-parity/replay-original-text-goldens-linux.sh`

| Original capture | Exact pixels | Pixels differing by more than 1 byte | Maximum channel error | Sum of absolute channel errors |
| --- | ---: | ---: | ---: | ---: |
| Centered | 19,930 / 20,000 | 70 | 98 | 6,860 |
| Centered.wrap | 19,622 / 20,000 | 378 | 98 | 32,088 |
| Background | 19,860 / 20,000 | 140 | 18 | 1,680 |

All differences are confined to the last painted row of each text line:
y=13 for the single-line captures, y=13, 27, and 41 for the wrapped capture.
For the single centered line, all 70 affected Flutter pixels are solid red
(255,0,0,255), versus (157,98,0,255) in Incular on green. For the span
background case all 19,860 pixels outside the two affected foreground segments
agree exactly, including the independent background paints and their overlap
with the rest of the translucent glyphs. Both registrations are paired
mismatches; successful capture is not a parity pass.
