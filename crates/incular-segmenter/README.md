# incular-segmenter

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | ICU word and line segmenters with compressed dictionaries unpacked on first use. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; Windows, macOS, iOS, Android and the web segment with the host by default. |

ICU's compiled word and line segmenters link about 3.8 MB of dictionaries
for Chinese and Japanese, Burmese, Khmer, Lao and Thai. With the
`compressed-dictionaries` feature this crate links them DEFLATE-compressed,
about 2.3 MB, and unpacks a dictionary the first time a text in its script
is segmented. A text in other scripts never unpacks one. Without the feature
it uses ICU's compiled dictionaries. Incular's patched `parley_engine` turns
the feature on, so text layout and word boundaries share one copy.

```rust
use incular_segmenter::{Dictionaries, word_segmenter};

let text = "สวัสดีครับ hello";
let breaks: Vec<usize> = word_segmenter(Dictionaries::for_text(text))
    .segment_str(text)
    .collect();
assert_eq!(breaks.first(), Some(&0));
```

The segmenters' breaks match ICU's `new_dictionary` segmenters for the
same text.

The default `chinese-japanese-dictionary` feature links the Chinese and
Japanese dictionary, 1.46 MB of the compressed 2.3 MB. Built with
`compressed-dictionaries` but not this feature, a word ends after every Han
character, as UAX #29's rules do without a dictionary, and kana runs stay one
word. Line breaking never uses that dictionary. Incular's `desktop` and
`mobile` features turn it on, and `desktop-minimal` leaves it out.
