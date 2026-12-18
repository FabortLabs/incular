//! Without the `chinese-japanese-dictionary` feature a word ends after every
//! Han character and kana runs stay together, and the other dictionaries
//! still apply. Run with `--no-default-features --features
//! compressed-dictionaries`.
#![cfg(all(
    feature = "compressed-dictionaries",
    not(feature = "chinese-japanese-dictionary")
))]

use incular_segmenter::{Dictionaries, word_segmenter};

fn breaks(text: &str) -> Vec<usize> {
    word_segmenter(Dictionaries::for_text(text))
        .segment_str(text)
        .collect()
}

#[test]
fn han_text_breaks_after_every_character() {
    // With the dictionary: 你好 | 世界 | 。
    assert_eq!(breaks("你好世界。"), [0, 3, 6, 9, 12, 15]);
    assert_eq!(breaks("hello 世界 ok"), [0, 5, 6, 9, 12, 13, 15]);
}

#[test]
fn kana_runs_stay_one_word() {
    assert_eq!(breaks("カタカナ語です"), [0, 12, 15, 18, 21]);
}

#[test]
fn thai_still_uses_its_dictionary() {
    // สวัสดี | ครับ
    assert_eq!(breaks("สวัสดีครับ"), [0, 18, 30]);
}
