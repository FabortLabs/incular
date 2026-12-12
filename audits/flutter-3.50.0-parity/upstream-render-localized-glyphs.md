# Rendering: localized glyph shaping

The six original `rendering/localized_fonts_test.dart` registrations
are Material 2/3 theme and Scaffold pixel goldens. Those exact visual
fixtures are excluded by the design-system scope. The underlying text
behavior is covered separately without Material or Cupertino.

The authored Flutter tests use the same small original TrueType font
as the native tests. For the same character (骨), the font's OpenType
`locl` table selects default, Japanese and simplified-Chinese glyphs
with advances 60, 70 and 90 at a 100 px size. Flutter confirmed the
explicit text style, mixed span styles, ambient localization changes
and explicit override. The font generator is included beside the font.

The native probes reproduced two failures: locale never reached the
shaper, and wiring the locale alone still let a single-style paragraph
reuse a layout cached for the wrong language. A retained widget also
needed to treat language changes as layout work, not just repaint.
Incular now sends the effective language to each run, includes language
in its layout and shaping keys, and fills missing paragraph and run
locales from the inherited scope without leaking a neighboring span's
locale. Actual painted glyph IDs prove that an ambient locale switch
reshapes without remounting, an explicit override wins, and an untagged
sibling stays neutral when there is no ambient locale.

This is an authored comparison; it adds no paired registration credit
for the excluded Material goldens.

## Direct TextPainter locale

Changing the native painter's independent locale keeps its source span
unchanged and invalidates the measured result only when the setting
changes. Under the same constraints and with one warm shaping engine,
Japanese, Chinese and no override select actual glyphs with paragraph
widths 70, 90 and 60, respectively. The end caret and the tight selection
end follow those widths. Repeating the same locale preserves the cached
layout. An explicit span language still wins; changing the paragraph
fallback affects only untagged text.

The pinned authored Flutter probe passed the same width, caret,
selection and fallback checks. All four native font-probe cases and the
64 focused TextPainter controls passed. This follow-up does not add
paired upstream registrations.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe render_localized_fonts_test.dart
cargo test --locked --offline -j1 -p incular-text \
  --test flutter350_localized_glyphs --test flutter350_text_style_contracts -- --test-threads=1
cargo test --locked --offline -j1 -p incular-text \
  --test flutter350_localized_glyphs --test flutter350_text_painter -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_localized_text_rendering -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_retained_paragraph_geometry \
  the_paragraph_locale_setter_updates_the_existing_retained_text -- --exact --test-threads=1
```
