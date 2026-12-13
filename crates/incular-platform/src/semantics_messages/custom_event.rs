//! Untyped Flutter-compatible application events.

use std::fmt;

use crate::message_codecs::MessageValue;

/// An application-defined accessibility event for a compatible embedder.
///
/// Its wire type identifies the event to the receiving platform. The
/// diagnostic name is separate, like a Dart event subclass's name.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomSemanticsEvent {
    event_type: String,
    diagnostic_name: String,
    data: Vec<(String, MessageValue)>,
}

impl CustomSemanticsEvent {
    /// Creates a custom event with an empty data map.
    #[must_use]
    pub fn new(event_type: impl Into<String>, diagnostic_name: impl Into<String>) -> Self {
        Self {
            event_type: event_type.into(),
            diagnostic_name: diagnostic_name.into(),
            data: Vec::new(),
        }
    }

    /// Adds or replaces a field without reordering the other fields.
    #[must_use]
    pub fn with_data(mut self, key: impl Into<String>, value: MessageValue) -> Self {
        let key = key.into();
        if let Some((_, previous)) = self.data.iter_mut().find(|(name, _)| *name == key) {
            *previous = value;
        } else {
            self.data.push((key, value));
        }
        self
    }

    pub(super) fn into_parts(self) -> (String, Vec<(MessageValue, MessageValue)>) {
        let data = self
            .data
            .into_iter()
            .map(|(key, value)| (MessageValue::String(key), value))
            .collect();
        (self.event_type, data)
    }
}

impl fmt::Display for CustomSemanticsEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_event(
            &self.diagnostic_name,
            self.data.iter().map(|(key, value)| (key.as_str(), value)),
            f,
        )
    }
}

pub(super) fn format_event<'a>(
    name: &str,
    fields: impl IntoIterator<Item = (&'a str, &'a MessageValue)>,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    let mut fields = fields.into_iter().collect::<Vec<_>>();
    // Dart's String comparator orders UTF-16 code units, not UTF-8 bytes.
    fields.sort_unstable_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
    write!(f, "{name}(")?;
    for (i, (key, value)) in fields.into_iter().enumerate() {
        if i != 0 {
            f.write_str(", ")?;
        }
        write!(f, "{key}: ")?;
        format_value(value, f, 0)?;
    }
    f.write_str(")")
}

fn format_value(value: &MessageValue, f: &mut fmt::Formatter<'_>, depth: usize) -> fmt::Result {
    // Diagnostics cannot overflow the stack on a user-supplied deeply
    // nested value. The message codec handles its own wire depth limit.
    if depth == 128 {
        return f.write_str("...");
    }
    match value {
        MessageValue::List(items) => {
            format_list(f, items, |f, item| format_value(item, f, depth + 1))
        }
        MessageValue::Map(entries) => {
            f.write_str("{")?;
            for (i, (key, value)) in entries.iter().enumerate() {
                if i != 0 {
                    f.write_str(", ")?;
                }
                format_value(key, f, depth + 1)?;
                f.write_str(": ")?;
                format_value(value, f, depth + 1)?;
            }
            f.write_str("}")
        }
        MessageValue::Bytes(bytes) => write!(f, "{bytes:?}"),
        MessageValue::Int32List(values) => write!(f, "{values:?}"),
        MessageValue::Int64List(values) => write!(f, "{values:?}"),
        MessageValue::Float32List(values) => format_list(f, values, |f, value| {
            write!(f, "{}", MessageValue::Float(f64::from(*value)))
        }),
        MessageValue::Float64List(values) => format_list(f, values, |f, value| {
            write!(f, "{}", MessageValue::Float(*value))
        }),
        _ => write!(f, "{value}"),
    }
}

fn format_list<T>(
    f: &mut fmt::Formatter<'_>,
    items: &[T],
    mut item: impl FnMut(&mut fmt::Formatter<'_>, &T) -> fmt::Result,
) -> fmt::Result {
    f.write_str("[")?;
    for (i, value) in items.iter().enumerate() {
        if i != 0 {
            f.write_str(", ")?;
        }
        item(f, value)?;
    }
    f.write_str("]")
}
