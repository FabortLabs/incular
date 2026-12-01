# Original inline widget alignment goldens

Replay the six unchanged Flutter 3.50.0 registrations at framework commit
`ab2912035e160d9cad6306df307576da6128ebdb`, with the exact embedded tester
font. The Incular scenes mount the same `WidgetSpan` alignments, span text,
colored boxes, checkbox fixture bounds, and nested child. The fixture
checkboxes are plain test geometry, not a design-system implementation.
Each comparison reads all 80,000 pixels from the original PNG and production
WGPU (OpenGL) boundary. A missing renderer is an error.

`bash audits/flutter-3.50.0-parity/replay-original-inline-text-linux.sh`

| Alignment | Yellow outer child bounds (right/bottom exclusive), Flutter | Exact pixels | >1 byte | Total error |
| --- | --- | ---: | ---: | ---: |
| Mixed defaults | (188,0)–(238,55) | 79,776 | 224 | 24,752 |
| Baseline | (188,0)–(238,55) | 79,776 | 224 | 24,752 |
| Above baseline | (188,0)–(238,55) | 79,776 | 224 | 24,752 |
| Below baseline | (188,44)–(238,99) | 79,776 | 224 | 24,752 |
| Top | (188,32)–(238,87) | 79,776 | 224 | 24,752 |
| Middle | (188,13)–(238,68) | 79,552 | 448 | 53,288 |

For the first five alignments the colored child and the checkbox fixtures
agree exactly; the 224 differences are two 112-pixel edge rows of the
embedded 14 px text. For middle alignment, Incular additionally blends
the top and bottom edges of the yellow box and its red child where the
Flutter golden has fully colored or background pixels. The black and white
checkbox edge samples also differ at this fractional position. The peak
channel error is 142 in all six images. These are paired mismatches, not
byte-perfect matches.
