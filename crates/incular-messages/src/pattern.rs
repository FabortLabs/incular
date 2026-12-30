use std::{borrow::Cow, fmt};

/// What is wrong with a pattern, in words for the person who writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternError(pub(crate) String);

impl PatternError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for PatternError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for PatternError {}

/// A piece of a pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Text(&'a str),
    Argument {
        name: &'a str,
        kind: Kind<'a>,
    },
    /// `#`: the number that the plural around it counts.
    Count,
}

/// How an argument is written into the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    /// `{name}`
    Text,
    /// `{size, number}`
    Number,
    /// `{count, plural, …}`
    Plural(Cases<'a>),
    /// `{rank, selectordinal, …}`
    Ordinal(Cases<'a>),
    /// `{role, select, …}`
    Select(Cases<'a>),
}

/// Reads the parts of a pattern in order, without allocating.
///
/// An apostrophe is itself, except that `'{'`, `'}'` and, in a plural, `'#'`
/// quote what they enclose, and `''` is always one apostrophe.
#[derive(Clone, Debug)]
pub struct Parts<'a> {
    rest: &'a str,
    in_plural: bool,
    quoted: bool,
}

impl<'a> Parts<'a> {
    /// `in_plural` says whether `#` stands for a number, as it does in a case
    /// of a plural.
    #[must_use]
    pub const fn new(pattern: &'a str, in_plural: bool) -> Self {
        Self {
            rest: pattern,
            in_plural,
            quoted: false,
        }
    }

    fn take_text(&mut self, end: usize, skip: usize) -> Part<'a> {
        let text = &self.rest[..end];
        self.rest = &self.rest[end + skip..];
        Part::Text(text)
    }

    fn next_quoted(&mut self) -> Option<Part<'a>> {
        // A quote that nobody closes runs to the end, as in ICU.
        let Some(end) = self.rest.find('\'') else {
            return Some(self.take_text(self.rest.len(), 0));
        };
        if self.rest[end + 1..].starts_with('\'') {
            return Some(self.take_text(end + 1, 1));
        }
        self.quoted = false;
        Some(self.take_text(end, 1)).filter(|part| *part != Part::Text(""))
    }

    fn next_plain(&mut self) -> Result<Option<Part<'a>>, PatternError> {
        for (index, byte) in self.rest.bytes().enumerate() {
            let special = match byte {
                b'\'' if self.rest[index + 1..].starts_with('\'') => {
                    return Ok(Some(self.take_text(index + 1, 1)));
                }
                b'\'' => opens_quote(&self.rest[index + 1..], self.in_plural),
                b'#' => self.in_plural,
                b'{' | b'}' => true,
                _ => false,
            };
            if !special {
                continue;
            }
            if index > 0 {
                return Ok(Some(self.take_text(index, 0)));
            }
            return match byte {
                b'\'' => {
                    self.rest = &self.rest[1..];
                    self.quoted = true;
                    Ok(None)
                }
                b'#' => {
                    self.rest = &self.rest[1..];
                    Ok(Some(Part::Count))
                }
                b'{' => {
                    let inside = braces(&mut self.rest, self.in_plural)?;
                    argument(inside).map(Some)
                }
                _ => Err(PatternError::new(
                    "has a `}` without its `{`; write `'}'` for a brace in the text",
                )),
            };
        }
        Ok(Some(self.take_text(self.rest.len(), 0)))
    }
}

impl<'a> Iterator for Parts<'a> {
    type Item = Result<Part<'a>, PatternError>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.rest.is_empty() {
            let part = if self.quoted {
                Ok(self.next_quoted())
            } else {
                self.next_plain()
            };
            match part {
                Ok(Some(part)) => return Some(Ok(part)),
                Ok(None) => {}
                Err(error) => {
                    self.rest = "";
                    return Some(Err(error));
                }
            }
        }
        None
    }
}

/// The cases of a plural or a choice: `one {…} other {…}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cases<'a> {
    rest: &'a str,
    plural: bool,
}

impl<'a> Iterator for Cases<'a> {
    /// The case's name and its pattern.
    type Item = Result<(&'a str, &'a str), PatternError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.rest = self.rest.trim_start();
        if self.rest.is_empty() {
            return None;
        }
        let end = self
            .rest
            .find(|character: char| character == '{' || character.is_whitespace())
            .unwrap_or(self.rest.len());
        let name = &self.rest[..end];
        self.rest = self.rest[end..].trim_start();
        if name.is_empty() || !self.rest.starts_with('{') {
            self.rest = "";
            return Some(Err(PatternError::new(format!(
                "needs a text in braces for each case, such as `{} {{…}}`",
                if name.is_empty() { "other" } else { name }
            ))));
        }
        let pattern = braces(&mut self.rest, self.plural);
        if pattern.is_err() {
            self.rest = "";
        }
        Some(pattern.map(|pattern| (name, pattern)))
    }
}

/// The text of a pattern without arguments, with its quotes resolved. Stops at
/// the first argument.
#[must_use]
pub fn plain_text(pattern: &str) -> Cow<'_, str> {
    if !pattern.contains('\'') {
        return Cow::Borrowed(pattern);
    }
    Parts::new(pattern, false)
        .map_while(|part| match part {
            Ok(Part::Text(text)) => Some(text),
            _ => None,
        })
        .collect::<String>()
        .into()
}

fn opens_quote(after: &str, in_plural: bool) -> bool {
    after.starts_with(['{', '}']) || (in_plural && after.starts_with('#'))
}

/// Takes `{…}` from the start of `rest`, and returns what is inside.
fn braces<'a>(rest: &mut &'a str, in_plural: bool) -> Result<&'a str, PatternError> {
    let text = *rest;
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut bytes = text.bytes().enumerate();
    while let Some((index, byte)) = bytes.next() {
        match byte {
            b'\'' if text[index + 1..].starts_with('\'') => {
                bytes.next();
            }
            b'\'' if quoted => quoted = false,
            b'\'' => quoted = opens_quote(&text[index + 1..], in_plural),
            b'{' if !quoted => depth += 1,
            b'}' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    *rest = &text[index + 1..];
                    return Ok(&text[1..index]);
                }
            }
            _ => {}
        }
    }
    Err(PatternError::new(
        "has a `{` without its `}`; write `'{'` for a brace in the text",
    ))
}

fn argument(inside: &str) -> Result<Part<'_>, PatternError> {
    let mut fields = inside.splitn(3, ',').map(str::trim);
    let name = fields.next().unwrap_or_default();
    if !is_name(name) {
        return Err(PatternError::new(format!(
            "has `{{{inside}}}`, which is not an argument such as `{{name}}`; write `'{{'` for a \
             brace in the text"
        )));
    }
    let (format, cases) = (fields.next(), fields.next());
    let cases_of = |plural| match cases {
        Some(rest) if !rest.is_empty() => Ok(Cases { rest, plural }),
        _ => Err(PatternError::new(format!(
            "gives `{name}` no cases, such as `other {{…}}`"
        ))),
    };
    let kind = match format {
        None => Kind::Text,
        Some("number") if cases.is_none() => Kind::Number,
        Some("plural") => Kind::Plural(cases_of(true)?),
        Some("selectordinal") => Kind::Ordinal(cases_of(true)?),
        Some("select") => Kind::Select(cases_of(false)?),
        Some(_) => {
            return Err(PatternError::new(format!(
                "has `{{{inside}}}`; an argument is `{{{name}}}`, or has the format `number`, \
                 `plural`, `selectordinal` or `select`"
            )));
        }
    };
    Ok(Part::Argument { name, kind })
}

/// The first argument that an apostrophe before it turns into text, as the one
/// of `l'{name}` does. Text such as `'{name}'` is quoted on purpose.
#[must_use]
pub fn swallowed_argument(pattern: &str) -> Option<&str> {
    pattern.match_indices("'{").find_map(|(index, _)| {
        let before = pattern[..index].bytes().rev();
        let is_open = before.take_while(|&byte| byte == b'\'').count() % 2 == 0;
        let (name, after) = pattern[index + 2..].split_once('}')?;
        (is_open && is_name(name) && !after.starts_with('\'')).then_some(name)
    })
}

fn is_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
