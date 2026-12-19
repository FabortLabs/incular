//! Boundaries from Core Foundation's `CFStringTokenizer`, which macOS, iOS
//! and Apple's other platforms ship with their own dictionaries.

use objc2_core_foundation::{
    CFRange, CFString, CFStringTokenizer, kCFStringTokenizerUnitLineBreak,
    kCFStringTokenizerUnitWordBoundary,
};

use super::Unit;

pub(super) fn boundaries(text: &str, unit: Unit) -> Option<Vec<usize>> {
    let options = match unit {
        // Unlike `kCFStringTokenizerUnitWord`, word boundary tokens include
        // the spaces and punctuation between words.
        Unit::Word => kCFStringTokenizerUnitWordBoundary,
        // Each token runs from one line break opportunity to the next.
        Unit::Line => kCFStringTokenizerUnitLineBreak,
    };
    let string = CFString::from_str(text);
    let range = CFRange {
        location: 0,
        length: string.length(),
    };
    // SAFETY: the range covers exactly the string. A null allocator selects
    // the default one, and a null locale lets the tokenizer pick the
    // language from the text, as the documentation allows for both.
    let tokenizer = unsafe { CFStringTokenizer::new(None, Some(&string), range, options, None) }?;
    // Token ranges count UTF-16 code units. Tokens may leave gaps, so both
    // ends of every token are boundaries.
    let mut utf16 = Vec::new();
    while !tokenizer.advance_to_next_token().is_empty() {
        let token = tokenizer.current_token_range();
        let (Ok(start), Ok(length)) = (
            usize::try_from(token.location),
            usize::try_from(token.length),
        ) else {
            continue;
        };
        utf16.extend([start, start + length]);
    }
    Some(super::utf8_offsets(text, utf16))
}
