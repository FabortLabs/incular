//! Text with instructions for the voice that reads it.

use super::packet::Packet;
use incular_accessibility::StringAttribute;
use std::ops::Range;

/// How to read a part of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechSpanKind {
    /// Letter by letter.
    SpellOut,
    /// In the voice of a BCP-47 language tag.
    Locale(String),
    /// As a link to an address.
    Link(String),
}

/// Offsets count UTF-16 units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeechSpan {
    pub range: Range<usize>,
    pub kind: SpeechSpanKind,
}

/// A text a screen reader says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpokenText {
    pub text: String,
    pub spans: Vec<SpeechSpan>,
}

impl SpokenText {
    pub(super) fn new(
        text: &str,
        attributes: &[StringAttribute],
        link: Option<&str>,
        locale: Option<&str>,
    ) -> Self {
        let mut spans: Vec<_> = attributes
            .iter()
            .map(|attribute| SpeechSpan {
                range: attribute.range().clone(),
                kind: match attribute {
                    StringAttribute::SpellOut { .. } => SpeechSpanKind::SpellOut,
                    StringAttribute::Locale { locale, .. } => {
                        SpeechSpanKind::Locale(locale.clone())
                    }
                },
            })
            .collect();
        let whole = 0..text.encode_utf16().count();
        let not_empty = |value: &&str| !value.is_empty();
        if let Some(link) = link.filter(not_empty) {
            spans.push(SpeechSpan {
                range: whole.clone(),
                kind: SpeechSpanKind::Link(link.to_owned()),
            });
        }
        if let Some(locale) = locale.filter(not_empty) {
            spans.push(SpeechSpan {
                range: whole,
                kind: SpeechSpanKind::Locale(locale.to_owned()),
            });
        }
        Self {
            text: text.to_owned(),
            spans,
        }
    }

    pub(super) fn plain(text: &str) -> Self {
        Self::new(text, &[], None, None)
    }

    /// The texts that say something, separated by commas.
    pub(super) fn join(parts: impl IntoIterator<Item = Self>) -> Option<Self> {
        parts
            .into_iter()
            .filter(|part| !part.text.is_empty())
            .reduce(|mut joined, part| {
                joined.text.push_str(", ");
                let offset = joined.text.encode_utf16().count();
                joined.text.push_str(&part.text);
                joined
                    .spans
                    .extend(part.spans.into_iter().map(|span| SpeechSpan {
                        range: span.range.start + offset..span.range.end + offset,
                        ..span
                    }));
                joined
            })
    }

    pub(super) fn encode(this: Option<&Self>, packet: &mut Packet) {
        packet.text(this.map(|spoken| spoken.text.as_str()));
        let Some(spoken) = this else {
            return;
        };
        packet.count(spoken.spans.len());
        for span in &spoken.spans {
            packet.count(span.range.start);
            packet.count(span.range.end);
            let (kind, value) = match &span.kind {
                SpeechSpanKind::SpellOut => (0, None),
                SpeechSpanKind::Locale(tag) => (1, Some(tag.as_str())),
                SpeechSpanKind::Link(address) => (2, Some(address.as_str())),
            };
            packet.int(kind);
            packet.text(value);
        }
    }
}
