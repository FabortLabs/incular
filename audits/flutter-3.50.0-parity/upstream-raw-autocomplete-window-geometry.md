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
