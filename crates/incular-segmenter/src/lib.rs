//! ICU word and line segmenters whose dictionaries stay compressed until a
//! text needs them.
//!
//! ICU's compiled segmenters link about 3.8 MB of word dictionaries: one for
//! Chinese and Japanese, and one each for Burmese, Khmer, Lao and Thai. With
//! the `compressed-dictionaries` feature this crate links them
//! DEFLATE-compressed (about 2.3 MB) instead and unpacks a dictionary the
//! first time a text in its script is segmented, so an application whose
//! text never uses these scripts never unpacks any. Without the feature the
//! segmenters use ICU's compiled dictionaries.
//!
//! Incular's patched `parley_engine` turns the feature on, so text layout and
//! word boundaries share one compressed copy. An unpatched `parley_engine`
//! links ICU's compiled dictionaries itself, and the default then shares
//! those instead of adding a second copy.
//!
//! The default `chinese-japanese-dictionary` feature links the Chinese and
//! Japanese dictionary, 1.46 MB of the 2.3 MB. Built with
//! `compressed-dictionaries` but not this feature, a word ends after every
//! Han character, as UAX #29's rules do without a dictionary, and kana runs
//! stay one word. Line breaking never uses that dictionary, so lines break
//! the same either way.
//!
//! [`Dictionaries::for_text`] says which dictionaries a text needs, and
//! [`word_segmenter`] and [`line_segmenter`] return a segmenter with exactly
//! those loaded. Its breaks match ICU's full dictionary segmenter
//! (`new_dictionary`) on that text: segmentation consults a dictionary only
//! for runs in its own script.

#[cfg(feature = "compressed-dictionaries")]
mod dictionaries;

use icu_segmenter::{
    LineSegmenter, LineSegmenterBorrowed, WordSegmenter, WordSegmenterBorrowed,
    options::{LineBreakOptions, WordBreakInvariantOptions},
};

/// A set of ICU word dictionaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Dictionaries(u8);

impl Dictionaries {
    /// No dictionaries.
    pub const NONE: Self = Self(0);
    /// The Chinese and Japanese dictionary.
    pub const CHINESE_JAPANESE: Self = Self(1);
    /// The Burmese dictionary.
    pub const BURMESE: Self = Self(1 << 1);
    /// The Khmer dictionary.
    pub const KHMER: Self = Self(1 << 2);
    /// The Lao dictionary.
    pub const LAO: Self = Self(1 << 3);
    /// The Thai dictionary.
    pub const THAI: Self = Self(1 << 4);
    /// The Burmese, Khmer, Lao and Thai dictionaries, the ones line breaking
    /// uses.
    pub const SOUTHEAST_ASIAN: Self = Self(0b1_1110);
    /// Every dictionary.
    pub const ALL: Self = Self(0b1_1111);

    /// The dictionaries segmenting `text` can consult. The script ranges are
    /// whole Unicode blocks, a superset of the characters ICU routes to each
    /// dictionary, so a text never lacks one it needs.
    #[must_use]
    pub fn for_text(text: &str) -> Self {
        // Every character these scripts use is U+0E01 or above, three or
        // four bytes in UTF-8, so its first byte is 0xE0 or above.
        if !text.bytes().any(|byte| byte >= 0xE0) {
            return Self::NONE;
        }
        let mut found = Self::NONE;
        for character in text.chars() {
            found = found.union(Self::for_char(character));
            if found == Self::ALL {
                break;
            }
        }
        found
    }

    const fn for_char(character: char) -> Self {
        match character as u32 {
            0x0E00..=0x0E7F => Self::THAI,
            0x0E80..=0x0EFF => Self::LAO,
            0x1000..=0x109F | 0xA9E0..=0xA9FF | 0xAA60..=0xAA7F => Self::BURMESE,
            0x1780..=0x17FF => Self::KHMER,
            0x2E80..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x1_6FE0..=0x1_6FFF
            | 0x1_B000..=0x1_B16F
            | 0x1_F200
            | 0x2_0000..=0x3_FFFF => Self::CHINESE_JAPANESE,
            _ => Self::NONE,
        }
    }

    /// Both sets together.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The dictionaries in both sets.
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Whether every dictionary in `other` is in this set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// A UAX #29 word segmenter with `dictionaries` loaded.
///
/// Without dictionaries this is ICU's compiled segmenter for non-complex
/// scripts. Otherwise, with `compressed-dictionaries`, the first call for a
/// set unpacks its dictionaries and builds the segmenter, which later calls
/// share, and without it this is ICU's compiled dictionary segmenter.
#[must_use]
pub fn word_segmenter(dictionaries: Dictionaries) -> WordSegmenterBorrowed<'static> {
    const OPTIONS: WordBreakInvariantOptions = WordBreakInvariantOptions::default();
    if dictionaries.is_empty() {
        return WordSegmenter::new_for_non_complex_scripts(OPTIONS);
    }
    backend::word_segmenter(dictionaries)
}

/// A UAX #14 line segmenter for `options` with the Southeast Asian
/// dictionaries in `dictionaries` loaded. Line breaking never consults the
/// Chinese and Japanese dictionary.
///
/// Without Southeast Asian dictionaries this is ICU's compiled segmenter for
/// non-complex scripts. Otherwise, with `compressed-dictionaries`, the first
/// call for a combination builds the segmenter, which later calls share, and
/// without it this is ICU's compiled dictionary segmenter.
#[must_use]
pub fn line_segmenter(
    options: LineBreakOptions<'_>,
    dictionaries: Dictionaries,
) -> LineSegmenterBorrowed<'static> {
    let dictionaries = dictionaries.intersection(Dictionaries::SOUTHEAST_ASIAN);
    if dictionaries.is_empty() {
        return LineSegmenter::new_for_non_complex_scripts(options);
    }
    backend::line_segmenter(options, dictionaries)
}

/// ICU's compiled dictionary segmenters, which consult each dictionary only
/// for runs in its own script, so they break like a segmenter with just the
/// requested ones.
#[cfg(not(feature = "compressed-dictionaries"))]
mod backend {
    use icu_segmenter::{
        LineSegmenter, LineSegmenterBorrowed, WordSegmenter, WordSegmenterBorrowed,
        options::{LineBreakOptions, WordBreakInvariantOptions},
    };

    use super::Dictionaries;

    pub(super) fn word_segmenter(_: Dictionaries) -> WordSegmenterBorrowed<'static> {
        WordSegmenter::new_dictionary(WordBreakInvariantOptions::default())
    }

    pub(super) fn line_segmenter(
        options: LineBreakOptions<'_>,
        _: Dictionaries,
    ) -> LineSegmenterBorrowed<'static> {
        LineSegmenter::new_dictionary(options)
    }
}

/// Segmenters built over the compressed dictionaries.
#[cfg(feature = "compressed-dictionaries")]
mod backend {
    use std::sync::{Mutex, OnceLock};

    use icu_locale_core::LanguageIdentifier;
    use icu_segmenter::{
        LineSegmenter, LineSegmenterBorrowed, WordSegmenter, WordSegmenterBorrowed,
        options::{
            LineBreakOptions, LineBreakStrictness, LineBreakWordOption, WordBreakInvariantOptions,
        },
    };

    use super::{Dictionaries, dictionaries::Provider};

    pub(super) fn word_segmenter(dictionaries: Dictionaries) -> WordSegmenterBorrowed<'static> {
        const OPTIONS: WordBreakInvariantOptions = WordBreakInvariantOptions::default();
        static WORDS: [OnceLock<WordSegmenter>; 32] = [const { OnceLock::new() }; 32];
        WORDS[usize::from(dictionaries.0)]
            .get_or_init(|| {
                let mut segmenter =
                    WordSegmenter::new_for_non_complex_scripts(OPTIONS).static_to_owned();
                segmenter
                    .load_dictionary_unstable(&Provider(dictionaries))
                    .expect("packed dictionaries load");
                segmenter
            })
            .as_borrowed()
    }

    pub(super) fn line_segmenter(
        options: LineBreakOptions<'_>,
        dictionaries: Dictionaries,
    ) -> LineSegmenterBorrowed<'static> {
        type Key = (
            Option<LineBreakStrictness>,
            Option<LineBreakWordOption>,
            Option<LanguageIdentifier>,
            Dictionaries,
        );
        // Each combination is built once and kept for the process. There are
        // only a few: strictness and word options are small enums, and callers
        // pass one content locale or none.
        static LINES: Mutex<Vec<(Key, &'static LineSegmenter)>> = Mutex::new(Vec::new());
        let key: Key = (
            options.strictness,
            options.word_option,
            options.content_locale.cloned(),
            dictionaries,
        );
        let mut lines = LINES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, segmenter)) = lines.iter().find(|(cached, _)| *cached == key) {
            return segmenter.as_borrowed();
        }
        let mut segmenter = LineSegmenter::new_for_non_complex_scripts(options).static_to_owned();
        segmenter
            .load_dictionary_unstable(&Provider(dictionaries))
            .expect("packed dictionaries load");
        let segmenter: &'static LineSegmenter = Box::leak(Box::new(segmenter));
        lines.push((key, segmenter));
        segmenter.as_borrowed()
    }
}
