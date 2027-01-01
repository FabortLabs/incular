# incular-text

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Font selection, shaping, metrics, text layout and editing values. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; controller observation consolidates in C/G. |

Renderer-independent font selection, OpenType shaping, Unicode line breaking,
metrics, baselines, and a bounded logical text-layout cache. Parley,
Fontique, and HarfRust are the single authority for discovery, fallback, bidi,
and shaping. This crate emits font handles plus positioned glyph runs; it does
not own GPU state or rasterize glyphs. Layout cache keys use metric inputs, not
foreground color or display DPI: a 16 logical-pixel paragraph remains a 16
logical-pixel paragraph at all window scales. `incular-wgpu` independently
rasterizes the resulting glyph IDs at physical DPI and caches those physical
mask variants, preserving logical layout across DPI changes.

The renderer uses each logical glyph run to request DPI-aware physical
grayscale masks, made from the font's Skrifa outlines, and color bitmaps for
glyphs such as emoji. Raster cache identity is owned by the renderer; shaping,
advances, clusters, logical baselines, wrapping, and caret geometry remain here.
Scroll and compositor transforms are renderer placement only and never alter the
shaped text.

## Word selection and line breaking

Word boundaries in Chinese, Japanese, Thai, Lao, Khmer and Burmese, and
dictionary line breaks in Thai, Lao, Khmer and Burmese, come from the
platform where it has a segmenter, so the dictionaries stay out of the
binary:

| Platform | Segmenter |
| --- | --- |
| Windows 10 version 1903 and later | Windows ICU (`icu.dll`) |
| macOS, iOS | Core Foundation's `CFStringTokenizer` |
| Android 7.0 (API level 24) and later | `android.icu.text.BreakIterator` |
| Web | The browser's word segmenter |
| Linux and other native targets | ICU4X dictionaries linked into the app |

The `bundled-dictionaries` feature links the ICU4X dictionaries on Windows,
Apple platforms and Android too, for identical breaks everywhere or for
systems without a segmenter. Where a platform can't segment a text, words
follow Unicode's rules without a dictionary and those scripts wrap only at
spaces and punctuation.

## Font resolution and fallback

`TextEngine` owns one Parley `FontContext` and reusable `LayoutContext`.
Fontique discovers system and registered application fonts; Parley resolves
generic, named, and supplied fallback families, applies coverage-aware fallback,
and shapes/bidi-reorders/runs line breaking in one layout pass. Each physical
face produces a renderer-neutral glyph run with a stable byte-plus-collection
face `FontId`. Registration advances the collection generation and invalidates
the bounded layout cache. This crate shapes color glyphs like any others;
`incular-wgpu` draws those in `COLR`, `sbix` and `CBDT` tables as images.

## Paragraph bounds and overflow

`TextEngine::intrinsic_widths` measures the width with all or no ordinary soft
line breaks, without laying out a viewport or adding widget padding.

`Text` and `RichText` expose `soft_wrap`, `max_lines`, and `TextOverflow`
without leaking Parley layout types. The same `TextLayoutOptions` reaches the
retained widget tree. `Clip` restricts retained paint to the laid-out bounds,
`Visible` preserves the full logical layout, and `Ellipsis` shapes U+2026 with
Parley after grapheme-safe truncation, including mixed-direction text.

Use `TextEditingDelta::try_apply` or `TextEditingController::try_apply_delta`
when malformed offsets need to be reported. A reversed, out-of-range, or
misaligned UTF-8 replacement range does not edit the value or run formatters.

Use `TextScaler::try_clamp(min, max)` to cap or floor a linear scale before
laying out text. Invalid bounds return `TextScaleBoundsError`. No scaling
and a linear factor of one are equal as scaling policies.

For packaged fonts, use `FontFamily::packaged(package, name)` and register
the bytes under that family’s `name()` via `register_application_font_as`.
`TextStyle` can use the same package keys for the primary family and an
ordered fallback list.

Use `FontLoader` to register several asynchronously supplied faces under
a shared family. Queue bytes or asset futures and await `load` once;
registration uses their declaration order, not completion speed.
