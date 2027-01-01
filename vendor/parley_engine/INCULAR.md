# Incular patch

This is `parley_engine` 0.12.0 from crates.io, archive SHA-256
`b74c0d373e462e504ad4436710a39f099e18e848e1ee711f70cd2dcd5a69b290`.
The upstream dual-license texts are retained.

There are five source changes.

The first is the classification in `shape/cluster.rs` that routes
Flutter's breakable Unicode space separators through Parley's hanging-space
layout branch. The source text, glyphs, advances, break opportunities, and
word-spacing classes are unchanged. The three non-breaking spaces do not
enter that branch. Revisit the patch when upgrading Parley or when its
layout exposes an appropriate separator policy.

The second keeps the ICU word segmenter and the last line segmenter on
the `Analyzer` (`SegmenterCache` in `analysis.rs`), so `analyze_text`
no longer builds them for every paragraph. Building them was about half
of `analyze_text`'s cost when many short texts change at once. The
segmenters are the same borrowed compiled data, so break opportunities
are unchanged. Drop the patch if upstream caches them itself.

The third is the `complex-scripts` feature in `Cargo.toml` and
`analysis.rs`. It takes the word and line segmenters from
`incular-segmenter`, whose dictionaries are compressed in the binary and
unpacked the first time a paragraph needs them, instead of from ICU's
compiled dictionary data. `analyze_text` asks only for the dictionaries
that the paragraph's scripts use, so Latin text keeps the segmenters
without dictionaries. Break opportunities are the same as ICU's compiled
dictionary segmenters. Without the feature the analyzer uses ICU's
segmenters without dictionaries. Drop the patch if upstream can take
dictionaries from a data provider.

The fourth is in `calculate_coverage` (`shape/cluster.rs`): a font without
a non-breaking space, or without another of the spaces that HarfBuzz
replaces with U+0020, still counts as covering it. Otherwise the character
came from a fallback font and got that font's width, while Flutter keeps
the first font. Drop the patch if upstream does the same.

The fifth is in the same function: a font without the zero-width joiner or
non-joiner still counts as covering it, except in an emoji sequence. HarfBuzz
hides a joiner that the font lacks. Otherwise the letter before the joiner
came from a fallback font. Drop the patch if upstream does the same.
