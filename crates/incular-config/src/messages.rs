//! The texts of an application in one language, as `translations!` in the
//! `incular` facade generates them.

use std::{
    collections::HashMap,
    fmt::{self, Display, Write as _},
    rc::Rc,
};

use icu_decimal::{
    DecimalFormatter,
    input::{Decimal, SignDisplay},
};
use icu_plurals::{PluralCategory, PluralRules};
use incular_messages::{Cases, Kind, Part, Parts, Signature, method_name, plain_text};

use crate::{Formats, Locale, LocaleResolver};

/// A number in a translated text. Integers and floats convert into it.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageNumber(Result<Decimal, f64>);

impl MessageNumber {
    /// `value` rounded to this many digits after the separator, for an amount
    /// such as 5.50. What rounds to zero has no minus.
    #[must_use]
    pub fn with_digits(value: f64, digits: usize) -> Self {
        Self::from(value).rounded(digits)
    }

    /// A share of one in hundredths, rounded like [`Self::with_digits`].
    pub(crate) fn percentage(share: f64, digits: usize) -> Self {
        let hundredths = Self::from(share).0.map(|mut number| {
            number.absolute.multiply_pow10(2);
            number.absolute.trim_start();
            number
        });
        Self(hundredths).rounded(digits)
    }

    /// Goes by the digits that the number prints with: 1.005 becomes 1.01,
    /// though the nearest float is a little less.
    fn rounded(self, digits: usize) -> Self {
        // No float prints with more digits than this, far from the limit.
        let end = -i16::try_from(digits).unwrap_or(i16::MAX);
        Self(self.0.map(|mut number| {
            // `round` takes half to the even neighbour; people go up.
            if number.absolute.digit_at(end - 1) >= 5 {
                number.absolute.expand(end);
            } else {
                number.absolute.trunc(end);
            }
            number.absolute.pad_end(end);
            number.with_sign_display(SignDisplay::Negative)
        }))
    }

    pub(crate) fn write(&self, output: &mut String, formatter: Option<&DecimalFormatter>) {
        match (&self.0, formatter) {
            (Ok(number), Some(formatter)) => write!(output, "{}", formatter.format(number)),
            (Ok(number), None) => write!(output, "{number}"),
            (Err(number), _) => write!(output, "{number}"),
        }
        .expect("writing to a string");
    }

    pub(crate) fn category(&self, rules: Option<&PluralRules>) -> PluralCategory {
        match (&self.0, rules) {
            (Ok(number), Some(rules)) => rules.category_for(number),
            _ => PluralCategory::Other,
        }
    }
}

macro_rules! integers {
    ($($integer:ty),*) => {$(
        impl From<$integer> for MessageNumber {
            fn from(value: $integer) -> Self {
                Self(Ok(Decimal::from(value)))
            }
        }
    )*};
}

integers!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

impl From<f64> for MessageNumber {
    /// The digits that `value` prints with. Infinity and "not a number" have
    /// none, and print as Rust writes them.
    fn from(value: f64) -> Self {
        Self(value.to_string().parse().map_err(|_| value))
    }
}

impl From<f32> for MessageNumber {
    fn from(value: f32) -> Self {
        Self(value.to_string().parse().map_err(|_| f64::from(value)))
    }
}

/// The value of an argument.
#[derive(Clone, Copy)]
pub enum MessageArgument<'a> {
    Text(&'a dyn Display),
    Number(&'a MessageNumber),
    /// The name of a `select` case.
    Choice(&'a str),
}

/// The texts of `translations!` in every language it names. The first language
/// is the one that the others are checked against.
#[derive(Debug)]
pub struct MessageSet {
    /// The methods of the messages, in the order of the texts, and whether
    /// each takes arguments. The text of one without is not a pattern.
    pub names: &'static [(&'static str, bool)],
    pub languages: &'static [&'static str],
    /// The texts by language. A language that loads from an asset has none.
    pub texts: &'static [Option<&'static [&'static str]>],
    /// The folder of the assets with the other languages.
    pub folder: &'static str,
    /// The same folder on the computer that compiled a debug build.
    pub source: Option<&'static str>,
}

impl MessageSet {
    /// The language to show for these preferences, best first.
    ///
    /// # Panics
    ///
    /// Panics if a language is not a language tag. `translations!` checks that.
    #[must_use]
    pub fn resolve(&self, preferred: &[Locale]) -> usize {
        let languages = 0..self.languages.len();
        let supported: Vec<_> = languages.map(|index| self.locale(index)).collect();
        LocaleResolver::best_match(preferred, &supported)
            .and_then(|found| supported.iter().position(|locale| locale == found))
            .unwrap_or(0)
    }

    /// The locale whose numbers go with a language: the first of these with a
    /// region or settings of its own that is written like the language. The
    /// texts of `es` have the numbers of Mexico for someone there.
    #[must_use]
    pub fn regional(&self, language: usize, preferred: &[&Locale]) -> Locale {
        LocaleResolver::regional(self.locale(language), preferred.iter().copied())
    }

    /// The locale of a language.
    #[must_use]
    pub fn locale(&self, language: usize) -> Locale {
        self.languages[language]
            .parse()
            .expect("translations! checks language tags")
    }

    /// The texts of a language that the program contains.
    #[must_use]
    pub fn embedded(&self, language: usize) -> Option<MessageLanguage> {
        self.texts[language].map(|texts| MessageLanguage::new(self.locale(language), texts, None))
    }

    /// The texts of a language that was loaded, by the key they have in the
    /// file. A text that is missing or takes other arguments than the first
    /// language's stays in the first language, and its name is returned.
    ///
    /// # Panics
    ///
    /// Panics if the program does not contain the first language, which
    /// `translations!` always does.
    #[must_use]
    pub fn loaded(
        &self,
        language: usize,
        texts: impl IntoIterator<Item = (String, String)>,
    ) -> (MessageLanguage, Vec<&'static str>) {
        let base = self.texts[0].expect("the first language is embedded");
        let mut found: HashMap<_, _> = texts
            .into_iter()
            .filter_map(|(key, text)| Some((method_name(&key)?, text)))
            .collect();
        let mut wrong = Vec::new();
        let texts = self.names.iter().zip(base).map(|(&(name, takes), base)| {
            let base = if takes { base } else { "" };
            let text = found.remove(name).and_then(|text| adopt(base, text));
            if text.is_none() {
                wrong.push(name);
            }
            text
        });
        let texts = texts.collect();
        let language = MessageLanguage::new(self.locale(language), base, Some(texts));
        (language, wrong)
    }
}

/// `text` if it fits where the program expects `base`.
fn adopt(base: &str, text: String) -> Option<Box<str>> {
    let base = Signature::of(base).ok()?;
    let signature = Signature::of(&text).ok()?;
    if !base.mismatches(&signature).is_empty() {
        return None;
    }
    Some(if signature.arguments.is_empty() {
        plain_text(&text).into()
    } else {
        text.into()
    })
}

type Loaded = Rc<[Option<Box<str>>]>;

/// The texts of an application in one language.
pub struct MessageLanguage {
    locale: Locale,
    base: &'static [&'static str],
    /// Loaded texts by index; `None` where the first language steps in.
    loaded: Option<Loaded>,
    /// For the plural rules of the texts.
    rules: Rc<Formats>,
    /// For the digits and separators of the user's region.
    numbers: Rc<Formats>,
}

impl MessageLanguage {
    fn new(locale: Locale, base: &'static [&'static str], loaded: Option<Loaded>) -> Self {
        let formats = Formats::for_locale(&locale, false);
        Self {
            locale,
            base,
            loaded,
            rules: formats.clone(),
            numbers: formats,
        }
    }

    /// The same texts with the numbers of another region.
    #[must_use]
    pub fn with_region(&self, regional: &Locale) -> Self {
        Self {
            locale: self.locale.clone(),
            base: self.base,
            loaded: self.loaded.clone(),
            rules: self.rules.clone(),
            numbers: Formats::for_locale(regional, false),
        }
    }

    #[must_use]
    pub const fn locale(&self) -> &Locale {
        &self.locale
    }

    /// The text of a message without arguments.
    #[must_use]
    pub fn text(&self, message: usize) -> &str {
        let loaded = self.loaded.as_ref();
        loaded
            .and_then(|texts| texts[message].as_deref())
            .unwrap_or(self.base[message])
    }

    /// The text of a message with these arguments.
    #[must_use]
    pub fn format(&self, message: usize, arguments: &[(&str, MessageArgument<'_>)]) -> String {
        let pattern = self.text(message);
        let mut output = String::with_capacity(pattern.len() + 16);
        self.write(&mut output, pattern, None, arguments);
        output
    }

    fn write(
        &self,
        output: &mut String,
        pattern: &str,
        count: Option<&MessageNumber>,
        arguments: &[(&str, MessageArgument<'_>)],
    ) {
        // A pattern was checked before it got here, so mistakes write nothing.
        for part in Parts::new(pattern, count.is_some()).flatten() {
            let (name, kind) = match part {
                Part::Text(text) => {
                    output.push_str(text);
                    continue;
                }
                Part::Count => {
                    if let Some(count) = count {
                        self.numbers.write_number(output, count);
                    }
                    continue;
                }
                Part::Argument { name, kind } => (name, kind),
            };
            let argument = arguments.iter().find(|(known, _)| *known == name);
            let Some(&(_, argument)) = argument else {
                continue;
            };
            match (kind, argument) {
                (Kind::Plural(cases), MessageArgument::Number(number)) => {
                    let case = self.plural(&cases, number, Formats::cardinal);
                    self.write(output, case, Some(number), arguments);
                }
                (Kind::Ordinal(cases), MessageArgument::Number(number)) => {
                    let case = self.plural(&cases, number, Formats::ordinal_category);
                    self.write(output, case, Some(number), arguments);
                }
                (Kind::Select(cases), MessageArgument::Choice(choice)) => {
                    let case = find(&cases, choice).or_else(|| find(&cases, "other"));
                    self.write(output, case.unwrap_or_default(), None, arguments);
                }
                (_, MessageArgument::Text(text)) => {
                    write!(output, "{text}").expect("writing to a string");
                }
                (_, MessageArgument::Choice(text)) => output.push_str(text),
                (_, MessageArgument::Number(number)) => self.numbers.write_number(output, number),
            }
        }
    }

    /// The pattern for `number`: its own case such as `=0`, that of its
    /// plural category, or `other`.
    fn plural<'a>(
        &self,
        cases: &Cases<'a>,
        number: &MessageNumber,
        category: fn(&Formats, &MessageNumber) -> PluralCategory,
    ) -> &'a str {
        let Ok(exact) = &number.0 else {
            return find(cases, "other").unwrap_or_default();
        };
        // 0.00 is 0 here, though it may be another plural category.
        let mut value = exact.clone();
        value.absolute.trim_end();
        let exact = cases.clone().flatten().find_map(|(case, pattern)| {
            let case: u64 = case.strip_prefix('=')?.parse().ok()?;
            let mut case = Decimal::from(case);
            case.absolute.trim_end();
            (case == value).then_some(pattern)
        });
        if let Some(exact) = exact {
            return exact;
        }
        let case = match category(&self.rules, number) {
            PluralCategory::Zero => "zero",
            PluralCategory::One => "one",
            PluralCategory::Two => "two",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
            PluralCategory::Other => "other",
        };
        find(cases, case)
            .or_else(|| find(cases, "other"))
            .unwrap_or_default()
    }
}

impl fmt::Debug for MessageLanguage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MessageLanguage")
            .field("locale", &self.locale)
            .field("loaded", &self.loaded.is_some())
            .finish_non_exhaustive()
    }
}

fn find<'a>(cases: &Cases<'a>, name: &str) -> Option<&'a str> {
    let mut cases = cases.clone().flatten();
    cases.find_map(|(case, pattern)| (case == name).then_some(pattern))
}
