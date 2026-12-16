//! The lazily unpacked segmenters break exactly where ICU's compiled
//! dictionary segmenters do.

use icu_segmenter::{
    LineSegmenter, WordSegmenter,
    options::{
        LineBreakOptions, LineBreakStrictness, LineBreakWordOption, WordBreakInvariantOptions,
    },
};
use incular_segmenter::{Dictionaries, line_segmenter, word_segmenter};

const SAMPLES: &[&str] = &[
    "ภาษาไทยสำหรับค้นหาภาพยนตร์และรายการโทรทัศน์",
    "ພາສາລາວແມ່ນພາສາທີ່ໃຊ້ໃນປະເທດລາວ",
    "ភាសាខ្មែរគឺជាភាសាផ្លូវការនៃប្រទេសកម្ពុជា",
    "မြန်မာဘာသာစကားသည်မြန်မာနိုင်ငံ၏ရုံးသုံးဘာသာစကားဖြစ်သည်",
    "千と千尋の神隠し。日本語の映画とテレビ番組を探します。",
    "你好世界。浏览电影和电视剧，发现新的精彩故事。",
    "Mixed: ภาษาไทย, 日本語のテキスト and ភាសាខ្មែរ in one paragraph.",
    "Plain English words, numbers 1,234.5 and e-mail@example.com.",
    "한국어 문장은 띄어쓰기로 단어를 나눕니다.",
    "العربية تكتب من اليمين إلى اليسار",
];

fn assert_word_parity(text: &str) {
    let expected: Vec<usize> = WordSegmenter::new_dictionary(WordBreakInvariantOptions::default())
        .segment_str(text)
        .collect();
    let actual: Vec<usize> = word_segmenter(Dictionaries::for_text(text))
        .segment_str(text)
        .collect();
    assert_eq!(actual, expected, "word breaks differ in {text:?}");
}

fn assert_line_parity(text: &str, options: LineBreakOptions<'_>) {
    let expected: Vec<usize> = LineSegmenter::new_dictionary(options)
        .segment_str(text)
        .collect();
    let actual: Vec<usize> = line_segmenter(options, Dictionaries::for_text(text))
        .segment_str(text)
        .collect();
    assert_eq!(actual, expected, "line breaks differ in {text:?}");
}

#[test]
fn samples_break_like_the_compiled_dictionary_segmenters() {
    let mut loose = LineBreakOptions::default();
    loose.strictness = Some(LineBreakStrictness::Loose);
    loose.word_option = Some(LineBreakWordOption::KeepAll);
    for text in SAMPLES {
        assert_word_parity(text);
        assert_line_parity(text, LineBreakOptions::default());
        assert_line_parity(text, loose);
    }
}

/// Runs of consecutive code points cover every character ICU routes to a
/// dictionary: a run whose dictionary was not loaded would come back as one
/// unbroken segment instead of words.
#[test]
fn every_code_point_run_breaks_like_the_compiled_dictionary_segmenters() {
    let mut run = String::new();
    for start in (0..=0x10_FFFF_u32).step_by(128) {
        run.clear();
        run.extend((start..start + 128).filter_map(char::from_u32));
        if run.is_empty() {
            continue;
        }
        assert_word_parity(&run);
        assert_line_parity(&run, LineBreakOptions::default());
    }
}

#[test]
fn text_without_dictionary_scripts_needs_none() {
    for text in [
        "",
        "ASCII only",
        "Ünïcödé café",
        "한국어",
        "العربية",
        "emoji 🎉",
    ] {
        assert_eq!(Dictionaries::for_text(text), Dictionaries::NONE, "{text:?}");
    }
    assert_eq!(Dictionaries::for_text("ไทย"), Dictionaries::THAI);
    assert_eq!(Dictionaries::for_text("ລາວ"), Dictionaries::LAO);
    assert_eq!(Dictionaries::for_text("ខ្មែរ"), Dictionaries::KHMER);
    assert_eq!(Dictionaries::for_text("မြန်မာ"), Dictionaries::BURMESE);
    assert_eq!(
        Dictionaries::for_text("日本 ไทย"),
        Dictionaries::CHINESE_JAPANESE.union(Dictionaries::THAI)
    );
}
