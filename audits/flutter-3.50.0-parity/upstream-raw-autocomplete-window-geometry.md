# RawAutocomplete popup after host window resize

All four selected originals passed on the pinned Flutter Linux tester.
They use neutral widgets and compare the popup to the actual field and
screen bounds, not to a platform-specific text font. Native drives live
window-size and constraints changes on the same mounted field and list.
To isolate that layout contract, the native fixture fixes its editor to
24 logical pixels and each option to 48, with 32 horizontal insets as in
Flutter. The native rectangles are asserted exactly for those inputs.

| Original | Native behavior |
| --- | --- |
| :2452, landscape → portrait | The field width contracts from 1856 to 1006; the popup keeps the same (32,24) start and 672 height, and all 14 rows remain visible. |
| :2521, portrait → short landscape | The popup width follows the field to 1856. Its top is still (32,24), its bottom is exactly screen y=580, and 12 rows intersect the viewport. |
| :2596, downward minimum height | At 1920×48, the popup moves to (32,0) and fills the 48px height. It covers the field to retain one visible option without changing the field's width or height. |
| :2691, upward minimum height | The popup follows the centered field's top as portrait switches to 580px landscape height. At 90px height, the popup occupies y=0..48, overlaps the field starting at y=33 and still shows exactly one row. |

Native counts actual keyed option bounds intersecting the popup; it does
not mistake cached offscreen children for visible rows. These registrations
pair the original relative geometry and visible-option behavior, not
typography or platform window-manager behavior. All 14 focused native
geometry tests passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  'screen size options when screen changes landscape to portrait' \
  'screen size options when screen changes portrait to landscape and overflows' \
  'screen size screen changes portrait to landscape and overflows' \
  'screen size when opening up screen changes portrait to landscape and overflows'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_raw_autocomplete_geometry -- --test-threads=1
```

## Directionality, frame updates, and query results

Both pinned RTL/width registrations (:505 and :568) expanded into three
runs each. Up, down and most-space variants all passed. The native mounted
options view aligns a 100px RTL list exactly to the field's right edge.
An expanding list takes the field's actual width; when space is tied
around a centered field, most-space opens downward like Flutter.

The downward popup follows a retained field from center to the top in
the first requested frame (:1143), retaining both the real element and
focus. The separate async control (:3233) returns different results when
the user comes back to `ele`: the first result contains chameleon and
elephant, and the second successfully opens with the exact alternate
option even after Escape and an intervening `eleo` request. No request
can substitute its payload just because the text was seen before.
The focused native geometry and async targets passed 26 tests.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  'correct options alignment for RTL in direction OptionsViewOpenDirection.up' \
  'correct options alignment for RTL in direction OptionsViewOpenDirection.down' \
  'correct options alignment for RTL in direction OptionsViewOpenDirection.mostSpace' \
  'options width matches field width with open direction OptionsViewOpenDirection.up' \
  'options width matches field width with open direction OptionsViewOpenDirection.down'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  'options width matches field width with open direction OptionsViewOpenDirection.mostSpace' \
  'options follow field when it moves' 'optionsBuilder does not have to be a pure function'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_raw_autocomplete_geometry --test flutter350_raw_autocomplete_async -- --test-threads=1
```

## Physical option taps, viewport edges, and split anchors

All eight variants of four pinned registrations passed unchanged on the
Flutter Linux tester. All 23 native geometry tests passed with the command
above (only the geometry target was needed for this set).

| Original | Native behavior matched |
| --- | --- |
| :268, tap to select | Under up, down and most-space, an actual mouse press and release focuses the mounted editor and supplies all 14 choices. A physical tap on the third visible option closes the popup and writes `chameleon` into the editor's controller. The native test does not call the selection callback directly. |
| :348, not enough room | After typing the equivalent controller query `go`, the native popup has three rows below or above the field where space permits. Pointing out of the viewport instead preserves one 48px row at the corresponding screen edge, overlapping the 24px field. Moving the same mounted field from bottom to top rechecks both cases, including most-space flipping naturally, with 32px horizontal insets. |
| :1061, split field down | An independently mounted editor acquires its shared focus, opening the popup at the lower-left edge of its full-width, zero-height autocomplete anchor. |
| :1101, split field up | In an end-aligned column with the anchor before the editor, the popup ends at the upper-left edge of that zero-height anchor. |

The geometry comparison uses fixed-size native fixtures, not equal text
metrics. The split-field fixture uses the public native split-field API,
which also takes an explicit submit controller; the assertion concerns
the no-builder anchor, not implicit callback lookup.
