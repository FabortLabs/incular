//! The fonts that tests with exact text geometry register.
//!
//! Flutter's fonts are not kept in this repository.
//! `python scripts/fetch-test-fixtures.py` puts the files they come from
//! under `.tmp/flutter`. A test that needs one fails when it is missing: a
//! test that returned early instead would pass without checking anything.

use skrifa::{FontRef, MetadataProvider};
use std::collections::BTreeMap;
use std::path::Path;

/// The Flutter checkout, or the part of it that the fixture script fetches.
const FLUTTER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.tmp/flutter");

/// `flutter_tester`'s default font. Most of its glyphs are squares of one em
/// that reach 0.75 em above the baseline and 0.25 em below it.
#[must_use]
pub fn flutter_test() -> Vec<u8> {
    let source = String::from_utf8(flutter_file("engine/src/flutter/runtime/test_font_data.cc"))
        .expect("test_font_data.cc is text");
    // The engine embeds the font as a C array: `kFlutterTestFont[] = {0x00, …};`.
    let (_, array) = source
        .split_once("kFlutterTestFont[] = {")
        .expect("test_font_data.cc holds the FlutterTest font");
    let (bytes, _) = array.split_once('}').expect("the font's array ends");
    bytes
        .split(',')
        .map(|byte| {
            u8::from_str_radix(byte.trim().trim_start_matches("0x"), 16)
                .expect("the array holds hexadecimal bytes")
        })
        .collect()
}

/// [`flutter_test`] that also draws `characters`, each as the full square.
///
/// `flutter_tester` has no system fonts, so a character that FlutterTest
/// lacks takes its missing glyph, which is one em wide. Incular looks for the
/// character in the system's fonts first, where its width differs between
/// machines. Naming the characters here gives them Flutter's width. A zero
/// width joiner (U+200D) keeps its zero width.
#[must_use]
pub fn flutter_test_with(characters: &str) -> Vec<u8> {
    let mut font = flutter_test();
    let mut glyphs = character_map(&font);
    let square = glyphs[&u32::from('a')];
    let zero_width = glyphs[&u32::from('\u{feff}')];
    for character in characters.chars() {
        let glyph = if character == '\u{200d}' {
            zero_width
        } else {
            square
        };
        glyphs.insert(character.into(), glyph);
    }
    replace_character_map(&mut font, &glyphs);
    font
}

/// [`flutter_test`] without glyphs for `characters`.
#[must_use]
pub fn flutter_test_without(characters: &str) -> Vec<u8> {
    let mut font = flutter_test();
    let mut glyphs = character_map(&font);
    glyphs.retain(|&character, _| !characters.chars().any(|c| u32::from(c) == character));
    replace_character_map(&mut font, &glyphs);
    font
}

/// Flutter's copy of the Ahem font, which its tests select by name. Its
/// squares reach 0.8 em above the baseline and 0.2 em below it.
#[must_use]
pub fn ahem() -> Vec<u8> {
    flutter_file("packages/flutter_tools/static/Ahem.ttf")
}

/// Roboto Slab with a `wght` axis, from the Flutter engine's tests.
#[must_use]
pub fn roboto_slab() -> Vec<u8> {
    flutter_file("engine/src/flutter/testing/resources/RobotoSlab-VariableFont_wght.ttf")
}

/// Inter, the web target's default font. It is part of this repository. Use
/// it where a check needs real letter shapes or proportional widths that do
/// not depend on the machine's fonts.
#[must_use]
pub fn inter() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../incular-web/fonts/Inter-Regular.ttf"
    );
    std::fs::read(path).expect("Inter is in the repository")
}

fn flutter_file(path: &str) -> Vec<u8> {
    let path = Path::new(FLUTTER).join(path);
    std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}. Run `python scripts/fetch-test-fixtures.py`",
            path.display()
        )
    })
}

fn character_map(font: &[u8]) -> BTreeMap<u32, u32> {
    let face = FontRef::new(font).expect("the font parses");
    face.charmap()
        .mappings()
        .map(|(character, glyph)| (character, glyph.to_u32()))
        .collect()
}

/// Points the font's `cmap` record at a new table, appended to the file.
/// The checksums go stale; no shaper or rasterizer here reads them.
fn replace_character_map(font: &mut Vec<u8>, glyphs: &BTreeMap<u32, u32>) {
    let mut table = Vec::new();
    let groups = glyphs.len() as u32;
    // Version 0 with one subtable: Windows, full Unicode, 12 bytes in.
    for value in [0_u16, 1, 3, 10] {
        table.extend(value.to_be_bytes());
    }
    table.extend(12_u32.to_be_bytes());
    // Format 12: its length, no language, then (first, last, glyph) groups.
    table.extend([0, 12, 0, 0]);
    for value in [16 + 12 * groups, 0, groups] {
        table.extend(value.to_be_bytes());
    }
    for (&character, &glyph) in glyphs {
        for value in [character, character, glyph] {
            table.extend(value.to_be_bytes());
        }
    }

    font.resize(font.len().next_multiple_of(4), 0);
    let offset = font.len() as u32;
    let record = font[12..]
        .as_chunks::<16>()
        .0
        .iter()
        .position(|record| &record[..4] == b"cmap")
        .expect("a font has a character map");
    let record = 12 + 16 * record;
    font[record + 8..record + 12].copy_from_slice(&offset.to_be_bytes());
    font[record + 12..record + 16].copy_from_slice(&(table.len() as u32).to_be_bytes());
    font.append(&mut table);
}
