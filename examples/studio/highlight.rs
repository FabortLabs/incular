//! A small syntax highlighter for the editor.
//!
//! [`HighlightedText`] hands the editor styled spans over the text it edits.
//! The editor keeps owning input, selection and the caret.

use super::theme::SyntaxColors;
use incular::prelude::*;
use incular::text::{InlineSpan, TextEditingController};
use incular::widgets::EditableTextController;

/// An editing controller that colors its text by token class.
pub struct HighlightedText {
    pub controller: TextEditingController,
    pub colors: SyntaxColors,
    pub language: Language,
}

impl EditableTextController for HighlightedText {
    fn editing_controller(&self) -> &TextEditingController {
        &self.controller
    }

    fn build_text_span(
        &self,
        _context: &incular::widgets::BuildContext<'_>,
        value: &TextEditingValue,
        style: &TextStyle,
        _with_composing: bool,
    ) -> TextSpan {
        let mut spans = Vec::new();
        let mut plain = 0;
        for (range, token) in tokens(&value.text, self.language) {
            if plain < range.start {
                spans.push(InlineSpan::from(TextSpan::new(
                    &value.text[plain..range.start],
                )));
            }
            let color = token.color(&self.colors);
            spans.push(InlineSpan::from(
                TextSpan::new(&value.text[range.clone()]).style(TextStyle::new().color(color)),
            ));
            plain = range.end;
        }
        spans.push(InlineSpan::from(TextSpan::new(&value.text[plain..])));
        TextSpan {
            children: spans,
            ..TextSpan::empty().style(style.clone())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    Toml,
}

impl Language {
    #[must_use]
    pub fn of(path: &str) -> Self {
        if path.ends_with(".toml") {
            Self::Toml
        } else {
            Self::Rust
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Toml => "TOML",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Keyword,
    Function,
    Type,
    String,
    Number,
    Comment,
    Punctuation,
}

impl Token {
    fn color(self, colors: &SyntaxColors) -> Color {
        match self {
            Self::Keyword => colors.keyword,
            Self::Function => colors.function,
            Self::Type => colors.type_name,
            Self::String => colors.string,
            Self::Number => colors.number,
            Self::Comment => colors.comment,
            Self::Punctuation => colors.punctuation,
        }
    }
}

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "false",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while",
];

/// The colored ranges of `text`, in order. Everything between them is plain.
fn tokens(text: &str, language: Language) -> Vec<(std::ops::Range<usize>, Token)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(first) = text[at..].chars().next() {
        let rest = &text[at..];
        let while_ = |accept: fn(char) -> bool| rest.find(|c| !accept(c)).unwrap_or(rest.len());
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '!';
        let line = || rest.find('\n').unwrap_or(rest.len());
        let (length, token) = match (language, first) {
            (Language::Rust, '/') if rest.starts_with("//") => (line(), Some(Token::Comment)),
            (Language::Toml, '#') => (line(), Some(Token::Comment)),
            (Language::Toml, '[') if at == 0 || text[..at].ends_with('\n') => {
                (line(), Some(Token::Type))
            }
            (_, '"') => (string_length(rest), Some(Token::String)),
            (Language::Rust, '\'') => match char_literal_length(rest) {
                Some(length) => (length, Some(Token::String)),
                None => (
                    1 + rest[1..].find(|c| !word(c)).unwrap_or(0),
                    Some(Token::Type),
                ),
            },
            (_, '0'..='9') => (
                while_(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_')),
                Some(Token::Number),
            ),
            (_, c) if word(c) && c != '!' => {
                let length = rest.find(|c| !word(c)).unwrap_or(rest.len());
                let name = &rest[..length];
                let next = rest[length..].chars().next();
                let token = if KEYWORDS.contains(&name) {
                    Some(Token::Keyword)
                } else if first.is_uppercase() {
                    Some(Token::Type)
                } else if language == Language::Rust && (next == Some('(') || name.ends_with('!')) {
                    Some(Token::Function)
                } else {
                    None
                };
                (length, token)
            }
            (_, c) if c.is_ascii_punctuation() => (
                while_(|c| c.is_ascii_punctuation() && !matches!(c, '"' | '\'' | '/' | '#' | '_'))
                    .max(1),
                Some(Token::Punctuation),
            ),
            _ => (first.len_utf8(), None),
        };
        if let Some(token) = token {
            found.push((at..at + length, token));
        }
        at += length;
    }
    found
}

/// The length of the string literal `rest` starts with, quotes included.
fn string_length(rest: &str) -> usize {
    let mut escaped = false;
    for (index, c) in rest.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return index + 1,
            _ => {}
        }
    }
    rest.len()
}

/// The length of a character literal, or `None` for a lifetime.
fn char_literal_length(rest: &str) -> Option<usize> {
    let mut chars = rest.char_indices().skip(1);
    let (_, first) = chars.next()?;
    if first == '\\' {
        chars.next()?;
    }
    chars
        .next()
        .filter(|(_, c)| *c == '\'')
        .map(|(index, _)| index + 1)
}
