# Incular patch

This is `skrifa` 0.44.0 from crates.io, archive SHA-256
`819ab7d62b1d3e72d9d9dea5650bac30424f9111364bb94928dbf5ecad1baa68`.
The upstream dual-license texts are retained; the packaging-only files
(`Cargo.lock`, `Cargo.toml.orig`, `scripts/`) are dropped.

The only source change adds `Target::GrayscaleV35`, FreeType's v35
TrueType interpreter with `FT_LOAD_TARGET_NORMAL`. Flutter's engine
builds FreeType without `TT_CONFIG_OPTION_SUBPIXEL_HINTING`, so every
Flutter text raster comes from v35, while skrifa only implements v40.
Under the new target:

- `Target::is_v35` is true and `is_smooth` false, so the existing
  non-smooth branches keep backward-compatibility mode off
  (`engine/dispatch.rs`, `glyf/hint/instance.rs`) and `GETINFO` reports
  no ClearType bits;
- `MPS` pushes the integer ppem (`engine/data.rs`), as FreeType's
  `Ins_MPS` does when subpixel hinting is inactive;
- `GETINFO` reports interpreter version 35 and sets the grayscale result
  bit 12 for selector bit 5 (`engine/misc.rs`).

Revisit the patch when upgrading skrifa or when it gains a v35 mode.
