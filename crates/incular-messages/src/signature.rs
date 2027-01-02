use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use crate::{Cases, Kind, Part, Parts, PatternError};

/// What a caller passes for an argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Argument {
    /// Anything that can be written as text.
    Text,
    Number,
    /// One of these cases of a `select`.
    Choice(BTreeSet<String>),
}

/// The arguments of a pattern by name, and the plural cases it covers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    pub arguments: BTreeMap<String, Argument>,
    /// The argument and the cases of each `plural`.
    pub plurals: Vec<(String, BTreeSet<String>)>,
    /// The argument and the cases of each `selectordinal`.
    pub ordinals: Vec<(String, BTreeSet<String>)>,
}

/// Why a translation does not take the arguments of the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mismatch {
    /// The translation has an argument that callers do not pass.
    Unknown(String),
    /// The translation leaves out what callers pass.
    Missing(String),
    /// The translation counts or chooses by something that is not a number or
    /// a choice.
    Kind(String),
    /// The translation has a case that callers cannot choose.
    UnknownCase { argument: String, case: String },
}

impl fmt::Display for Mismatch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(name) => write!(formatter, "uses `{{{name}}}`, which nobody passes"),
            Self::Missing(name) => write!(formatter, "does not use `{{{name}}}`"),
            Self::Kind(name) => write!(formatter, "uses `{{{name}}}` as another kind of argument"),
            Self::UnknownCase { argument, case } => {
                write!(
                    formatter,
                    "has the case `{case}` of `{argument}`, which nobody passes"
                )
            }
        }
    }
}

const PLURAL_CASES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

impl Signature {
    /// Reads the whole pattern.
    ///
    /// # Errors
    ///
    /// The first mistake in it.
    pub fn of(pattern: &str) -> Result<Self, PatternError> {
        let mut signature = Self::default();
        signature.read(pattern, false)?;
        Ok(signature)
    }

    fn read(&mut self, pattern: &str, in_plural: bool) -> Result<(), PatternError> {
        for part in Parts::new(pattern, in_plural) {
            let Part::Argument { name, kind } = part? else {
                continue;
            };
            match kind {
                Kind::Text => self.add(name, Argument::Text)?,
                Kind::Number => self.add(name, Argument::Number)?,
                Kind::Plural(cases) => {
                    self.add(name, Argument::Number)?;
                    let cases = self.read_plural(name, cases)?;
                    self.plurals.push((name.to_owned(), cases));
                }
                Kind::Ordinal(cases) => {
                    self.add(name, Argument::Number)?;
                    let cases = self.read_plural(name, cases)?;
                    self.ordinals.push((name.to_owned(), cases));
                }
                Kind::Select(cases) => {
                    let names = self.read_cases(name, cases, false)?;
                    self.add(name, Argument::Choice(names))?;
                }
            }
        }
        Ok(())
    }

    fn read_plural(
        &mut self,
        name: &str,
        cases: Cases<'_>,
    ) -> Result<BTreeSet<String>, PatternError> {
        let names = self.read_cases(name, cases, true)?;
        let is_case = |case: &str| {
            PLURAL_CASES.contains(&case)
                || case
                    .strip_prefix('=')
                    .is_some_and(|number| number.parse::<u64>().is_ok())
        };
        if let Some(wrong) = names.iter().find(|case| !is_case(case)) {
            return Err(PatternError(format!(
                "has the case `{wrong}` for the number `{name}`; use `=0`, `zero`, `one`, `two`, \
                 `few`, `many` or `other`"
            )));
        }
        Ok(names)
    }

    fn read_cases(
        &mut self,
        name: &str,
        cases: Cases<'_>,
        plural: bool,
    ) -> Result<BTreeSet<String>, PatternError> {
        let mut names = BTreeSet::new();
        for case in cases {
            let (case, pattern) = case?;
            // As in ICU, `#` counts only in a plural's own cases. A choice
            // nested in one writes `{count}`.
            self.read(pattern, plural)?;
            if !names.insert(case.to_owned()) {
                return Err(PatternError(format!("has the case `{case}` twice")));
            }
        }
        if names.contains("other") {
            Ok(names)
        } else {
            Err(PatternError(format!("needs the case `other` for `{name}`")))
        }
    }

    fn add(&mut self, name: &str, argument: Argument) -> Result<(), PatternError> {
        let Some(known) = self.arguments.get_mut(name) else {
            self.arguments.insert(name.to_owned(), argument);
            return Ok(());
        };
        match (&mut *known, argument) {
            (_, Argument::Text) | (Argument::Number, Argument::Number) => {}
            (Argument::Text, argument) => *known = argument,
            (Argument::Choice(known), Argument::Choice(cases)) => known.extend(cases),
            _ => {
                return Err(PatternError(format!(
                    "uses `{name}` both as a number and as a choice"
                )));
            }
        }
        Ok(())
    }

    /// Whether `translation` can take the arguments of this message.
    #[must_use]
    pub fn mismatches(&self, translation: &Self) -> Vec<Mismatch> {
        let mut found = Vec::new();
        for (name, argument) in &translation.arguments {
            match (self.arguments.get(name), argument) {
                (None, _) => found.push(Mismatch::Unknown(name.clone())),
                // Any argument can be written as text.
                (Some(_), Argument::Text) | (Some(Argument::Number), Argument::Number) => {}
                (Some(Argument::Choice(known)), Argument::Choice(cases)) => {
                    found.extend(cases.difference(known).map(|case| Mismatch::UnknownCase {
                        argument: name.clone(),
                        case: case.clone(),
                    }));
                }
                (Some(_), _) => found.push(Mismatch::Kind(name.clone())),
            }
        }
        let missing = self.arguments.keys();
        found.extend(
            missing
                .filter(|name| !translation.arguments.contains_key(*name))
                .map(|name| Mismatch::Missing(name.clone())),
        );
        found
    }
}

/// The cases that the grammar of a language needs and `cases` lacks. `=1` does
/// for `one` in a language that says "one" of 1 alone.
#[must_use]
pub fn missing_plurals(language: &str, cases: &BTreeSet<String>) -> Vec<&'static str> {
    let one_is_more = matches!(
        language,
        "be" | "bn"
            | "bs"
            | "fa"
            | "fil"
            | "fr"
            | "gu"
            | "hi"
            | "hr"
            | "hy"
            | "is"
            | "kn"
            | "lt"
            | "lv"
            | "mk"
            | "pa"
            | "pt"
            | "ru"
            | "si"
            | "sl"
            | "sr"
            | "uk"
    );
    let has = |case: &str| cases.contains(case);
    let needed = integer_plurals(language)
        .unwrap_or_default()
        .iter()
        .copied();
    needed
        .filter(|case| match *case {
            "zero" if language != "lv" => !has("zero") && !has("=0"),
            "one" if !one_is_more => !has("one") && !has("=1"),
            "two" if language != "sl" => !has("two") && !has("=2"),
            case => !has(case),
        })
        .collect()
}

/// The plural cases that whole numbers up to a million need in a language,
/// besides `other`, from CLDR 48. `None` for a language that is not listed.
#[must_use]
pub fn integer_plurals(language: &str) -> Option<&'static [&'static str]> {
    Some(match language {
        "id" | "ja" | "ko" | "lo" | "ms" | "my" | "th" | "vi" | "yue" | "zh" => &[],
        "af" | "bg" | "bn" | "ca" | "da" | "de" | "el" | "en" | "es" | "et" | "eu" | "fa"
        | "fi" | "fil" | "fr" | "gl" | "gu" | "hi" | "hu" | "hy" | "is" | "it" | "ka" | "kk"
        | "kn" | "ky" | "mk" | "ml" | "mn" | "mr" | "nb" | "ne" | "nl" | "nn" | "no" | "pa"
        | "pt" | "si" | "sq" | "sv" | "sw" | "ta" | "te" | "tr" | "ur" | "uz" => &["one"],
        "bs" | "cs" | "hr" | "lt" | "ro" | "sk" | "sr" => &["one", "few"],
        "be" | "pl" | "ru" | "uk" => &["one", "few", "many"],
        "lv" => &["zero", "one"],
        "he" => &["one", "two"],
        "sl" => &["one", "two", "few"],
        "ga" => &["one", "two", "few", "many"],
        "ar" | "cy" => &["zero", "one", "two", "few", "many"],
        _ => return None,
    })
}

/// The cases of a `selectordinal` that the grammar of a language needs and
/// `cases` lacks. `=1` does for `one` where that is 1 alone.
#[must_use]
pub fn missing_ordinals(language: &str, cases: &BTreeSet<String>) -> Vec<&'static str> {
    let one_is_more = matches!(language, "bn" | "ca" | "en" | "hu" | "mk" | "ne" | "sv");
    let has = |case: &str| cases.contains(case);
    let needed = ordinals(language).iter().copied();
    needed
        .filter(|&case| !has(case) && (case != "one" || one_is_more || !has("=1")))
        .collect()
}

/// The cases that ranks up to a thousand need in a language besides `other`,
/// from CLDR 48. Empty for a language without any, or that
/// [`integer_plurals`] does not list.
#[must_use]
pub fn ordinals(language: &str) -> &'static [&'static str] {
    match language {
        "fil" | "fr" | "ga" | "hu" | "hy" | "lo" | "ms" | "ne" | "ro" | "sv" | "vi" => &["one"],
        "be" | "uk" => &["few"],
        "it" | "kk" => &["many"],
        "ka" | "sq" => &["one", "many"],
        "ca" | "en" | "mr" => &["one", "two", "few"],
        "mk" => &["one", "two", "many"],
        "bn" | "gu" | "hi" => &["one", "two", "few", "many"],
        "cy" => &["zero", "one", "two", "few", "many"],
        _ => &[],
    }
}
