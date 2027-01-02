//! Where a percent sign goes. ICU4X has no stable formatter for it yet, so this
//! has the patterns of CLDR 48, which differ in little.

use crate::Locale;

const NO_BREAK_SPACE: char = '\u{a0}';
const NARROW_NO_BREAK_SPACE: char = '\u{202f}';
const LEFT_TO_RIGHT_MARK: char = '\u{200e}';
const ARABIC_LETTER_MARK: char = '\u{61c}';
const ARABIC_PERCENT_SIGN: char = '\u{66a}';

/// Languages with a space before the sign, in order.
const SPACED: [&str; 32] = [
    "be", "br", "bua", "ca", "ce", "cs", "cv", "da", "de", "dsb", "es", "fi", "fo", "fr", "gl",
    "hr", "hsb", "lb", "lt", "mk", "nb", "nds", "nn", "no", "qu", "ro", "ru", "sk", "sl", "sv",
    "tk", "tt",
];

/// `number`, which the formatter of `locale` wrote, with a percent sign.
pub(crate) fn with_sign(locale: &Locale, mut number: String) -> String {
    let language = locale.id.language.as_str();
    let region = locale.id.region.map(|region| region.as_str().to_owned());
    let region = region.as_deref();
    let digit = number.char_indices().find(|(_, it)| it.is_numeric());
    let (start, digit) = digit.unwrap_or((0, '0'));
    match digit {
        '\u{660}'..='\u{669}' => number.extend([ARABIC_PERCENT_SIGN, ARABIC_LETTER_MARK]),
        '\u{6f0}'..='\u{6f9}' => number.push(ARABIC_PERCENT_SIGN),
        // The sign of a negative number stays in front.
        _ => match language {
            "tr" => number.insert(start, '%'),
            "ku" if region != Some("IQ") => number.insert(start, '%'),
            "eu" | "blo" => number.insert_str(start, "%\u{a0}"),
            "ar" => number.extend([LEFT_TO_RIGHT_MARK, '%', LEFT_TO_RIGHT_MARK]),
            "oc" => number.extend([NARROW_NO_BREAK_SPACE, '%']),
            _ if has_space(language, region) => number.extend([NO_BREAK_SPACE, '%']),
            _ => number.push('%'),
        },
    }
    number
}

fn has_space(language: &str, region: Option<&str>) -> bool {
    match (language, region) {
        ("en", Some("AT" | "DE" | "DK" | "FI" | "NO" | "SE")) => true,
        ("de", Some("CH" | "LI")) | ("fr", Some("CH")) => false,
        // Spanish in the Americas has none.
        ("es", region) => matches!(region, None | Some("ES" | "EA" | "IC" | "GQ" | "PH")),
        _ => SPACED.contains(&language),
    }
}
