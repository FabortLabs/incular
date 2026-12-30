//! Fonts for the PDF writer, and the characters behind their glyphs.
//!
//! A glyph run holds no text, only glyphs. A PDF needs the characters too, so
//! that its text can be selected, searched and read aloud. They are read back
//! from the font: its character map covers most glyphs, and its substitution
//! table those that a shaper put in place of others, such as an "fi" ligature
//! or the joined forms of Arabic letters.

use incular_assets::{FontHandle, FontId, FontLocation};
use krilla::text::{Font, Tag as PdfTag};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size as FontSize},
    raw::{
        TableProvider,
        tables::gsub::{SingleSubst, SubstitutionSubtables},
    },
};
use std::{collections::HashMap, sync::Arc};

/// Substitutions can feed each other, as when a ligature is made of joined
/// forms. Fonts nest few of them.
const SUBSTITUTION_PASSES: usize = 3;

/// The font a run's glyphs are written with.
#[derive(Clone)]
pub(crate) struct PdfFont {
    /// `None` when the font may not be embedded, or the writer cannot do it.
    pub font: Option<Font>,
    /// How far lines reach above and below their baseline, for text of size 1.
    pub ascent: f32,
    pub descent: f32,
    characters: Arc<HashMap<u16, String>>,
}

impl PdfFont {
    /// The characters `glyph` stands for.
    pub(crate) fn characters(&self, glyph: u16) -> &str {
        self.characters
            .get(&glyph)
            .map_or("\u{fffd}", String::as_str)
    }
}

/// The fonts of one document. Each is embedded once.
#[derive(Default)]
pub(crate) struct Fonts {
    instances: HashMap<(FontId, FontLocation), Option<PdfFont>>,
    characters: HashMap<FontId, Arc<HashMap<u16, String>>>,
}

impl Fonts {
    /// `None` when the font is damaged.
    pub(crate) fn get(&mut self, handle: &FontHandle) -> Option<PdfFont> {
        let key = (handle.id(), handle.location().clone());
        if let Some(known) = self.instances.get(&key) {
            return known.clone();
        }
        let font = self.load(handle);
        self.instances.insert(key, font.clone());
        font
    }

    fn load(&mut self, handle: &FontHandle) -> Option<PdfFont> {
        let bytes: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(handle.bytes().clone());
        let face = FontRef::from_index(handle.bytes(), handle.face_index()).ok()?;
        let metrics = face.metrics(FontSize::new(1.), LocationRef::default());
        let mut font = PdfFont {
            font: None,
            ascent: metrics.ascent,
            descent: -metrics.descent,
            characters: Arc::default(),
        };
        if !may_embed(&face) {
            return Some(font);
        }
        font.font = Font::new_variable(
            bytes.into(),
            handle.face_index(),
            &axis_values(&face, handle.location().coordinates()),
        );
        font.characters = self
            .characters
            .entry(handle.id())
            .or_insert_with(|| Arc::new(characters(&face)))
            .clone();
        Some(font)
    }
}

/// What the maker of the font allows. Of several marks the mildest counts, as
/// older fonts carry more than one.
fn may_embed(face: &FontRef) -> bool {
    const RESTRICTED: u16 = 0x2;
    const PREVIEW_AND_PRINT: u16 = 0x4;
    const EDITABLE: u16 = 0x8;
    const BITMAPS_ONLY: u16 = 0x200;
    let marks = face.os2().map_or(0, |table| table.fs_type());
    let usage = marks & (RESTRICTED | PREVIEW_AND_PRINT | EDITABLE);
    usage != RESTRICTED && marks & BITMAPS_ONLY == 0
}

/// The axis values, in the font's own units, that normalize to `coordinates`.
///
/// Runs carry normalized values, and the writer wants the others. A font may
/// bend the way between the two, but never back, so halving finds the value.
fn axis_values(face: &FontRef, coordinates: &[i16]) -> Vec<(PdfTag, f32)> {
    let axes = face.axes();
    axes.iter()
        .zip(coordinates)
        .enumerate()
        .filter(|(_, (_, wanted))| **wanted != 0)
        .map(|(index, (axis, &wanted))| {
            let normalized = |value: f32| {
                axes.location([(axis.tag(), value)])
                    .coords()
                    .get(index)
                    .map_or(0, |coordinate| coordinate.to_bits())
            };
            let (mut low, mut high) = (axis.min_value(), axis.max_value());
            for _ in 0..24 {
                let middle = f32::midpoint(low, high);
                if normalized(middle) < wanted {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            (PdfTag::new(&axis.tag().to_be_bytes()), high)
        })
        .collect()
}

fn characters(face: &FontRef) -> HashMap<u16, String> {
    let mut known = HashMap::new();
    let mut variants = Vec::new();
    // The map is in order of characters, and the first that shares a glyph is
    // mostly the common one, such as a hyphen.
    for (character, glyph) in face.charmap().mappings() {
        let (Some(character), Ok(glyph)) =
            (char::from_u32(character), u16::try_from(glyph.to_u32()))
        else {
            continue;
        };
        if is_variant(character) {
            variants.push((glyph, character));
        } else {
            known.entry(glyph).or_insert_with(|| character.to_string());
        }
    }
    for _ in 0..SUBSTITUTION_PASSES {
        if !add_substitutes(face, &mut known).unwrap_or(false) {
            break;
        }
    }
    for (glyph, character) in variants {
        known.entry(glyph).or_insert_with(|| character.to_string());
    }
    known
}

/// Characters that look like another one and are seldom what was written:
/// control characters, special spaces, phonetic letters, ready-made ligatures
/// and joined forms, and those a font keeps for itself.
const fn is_variant(character: char) -> bool {
    matches!(
        character,
        '\0'..='\u{1f}'
            | '\u{7f}'..='\u{a0}'
            | '\u{ad}'
            | '\u{250}'..='\u{2ff}'
            | '\u{1d00}'..='\u{1dbf}'
            | '\u{2000}'..='\u{200f}'
            | '\u{202f}'
            // Radicals, which share glyphs with ideographs.
            | '\u{2e80}'..='\u{2fdf}'
            | '\u{205f}'
            | '\u{e000}'..='\u{f8ff}'
            | '\u{fb00}'..='\u{fdff}'
            | '\u{fe70}'..='\u{feff}'
            | '\u{f0000}'..
    )
}

/// Adds glyphs that stand for ones already `known`. Says whether it found any.
fn add_substitutes(
    face: &FontRef,
    known: &mut HashMap<u16, String>,
) -> Result<bool, skrifa::raw::ReadError> {
    let before = known.len();
    let mut add = |glyph: u16, sources: &[u16]| {
        if known.contains_key(&glyph) {
            return;
        }
        let text: Option<String> = sources
            .iter()
            .map(|source| known.get(source).map(String::as_str))
            .collect();
        if let Some(text) = text {
            known.insert(glyph, text);
        }
    };
    for lookup in face.gsub()?.lookup_list()?.lookups().iter().flatten() {
        match lookup.subtables()? {
            SubstitutionSubtables::Single(tables) => {
                for table in tables.iter().flatten() {
                    match table {
                        SingleSubst::Format1(table) => {
                            for source in table.coverage()?.iter() {
                                let source = source.to_u16();
                                let delta = table.delta_glyph_id();
                                add(source.wrapping_add_signed(delta), &[source]);
                            }
                        }
                        SingleSubst::Format2(table) => {
                            let substitutes = table.substitute_glyph_ids();
                            for (source, glyph) in table.coverage()?.iter().zip(substitutes) {
                                add(glyph.get().to_u16(), &[source.to_u16()]);
                            }
                        }
                    }
                }
            }
            SubstitutionSubtables::Ligature(tables) => {
                for table in tables.iter().flatten() {
                    let sets = table.ligature_sets();
                    for (first, set) in table.coverage()?.iter().zip(sets.iter()) {
                        for ligature in set?.ligatures().iter().flatten() {
                            let sources: Vec<u16> = std::iter::once(first.to_u16())
                                .chain(
                                    ligature
                                        .component_glyph_ids()
                                        .iter()
                                        .map(|glyph| glyph.get().to_u16()),
                                )
                                .collect();
                            add(ligature.ligature_glyph().to_u16(), &sources);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(known.len() > before)
}
