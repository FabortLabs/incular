//! What Windows wants to know about a notification. Here, on every host, tests
//! reach it.

use incular_platform::notifications::{DeclaredApp, Notification, Response};
use std::{borrow::Cow, fmt::Write as _, path::Path};

/// The longest tag that Windows takes, in UTF-16 units.
const MAX_TAG: usize = 64;

/// Who shows the notifications: Windows has them by app, and starts the app
/// from what is registered for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The "AppUserModelID".
    pub id: String,
    /// What the user reads above each notification.
    pub name: String,
    /// The class that hears of clicks, as the number of a GUID.
    pub activator: u128,
}

impl Identity {
    /// The app as declared, or else one of its own for each `program`.
    #[must_use]
    pub fn new(app: Option<&DeclaredApp>, program: &Path) -> Self {
        let (id, name) = app.map_or_else(
            || {
                let name = program
                    .file_stem()
                    .map_or_else(|| "Incular".into(), |name| name.to_string_lossy());
                let path = hash(&program.to_string_lossy().to_lowercase());
                (format!("Incular.App.{path:032x}"), name.into_owned())
            },
            |app| (app.id().to_owned(), app.name().to_owned()),
        );
        Self {
            // Version 8 of RFC 9562: a number made in a way of our own.
            activator: hash(&id) & !(0xF << 76) & !(0x3 << 62) | 0x8 << 76 | 0x2 << 62,
            id,
            name,
        }
    }
}

/// The 128-bit FNV-1a hash: the same in every version of the app, and nobody
/// gains from finding two texts with the same one.
fn hash(text: &str) -> u128 {
    text.bytes()
        .fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |hash, byte| {
            (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        })
}

/// The name Windows knows the notification `id` by.
#[must_use]
pub fn tag(id: &str) -> Cow<'_, str> {
    if id.encode_utf16().count() <= MAX_TAG {
        id.into()
    } else {
        format!("{:032x}", hash(id)).into()
    }
}

/// Reads the arguments of a click, which Windows passes on from the XML.
#[must_use]
pub fn response(arguments: &str) -> Option<Response> {
    Response::from_json(arguments)
}

/// The notification in the XML that Windows shows.
#[must_use]
pub fn xml(notification: &Notification) -> String {
    let escape = |text: &str| escape(text);
    let mut xml = format!(
        "<toast launch=\"{}\"><visual><binding template=\"ToastGeneric\"><text>{}</text>",
        escape(&notification.response(None).to_json()),
        escape(&notification.title)
    );
    if !notification.body.is_empty() {
        let _ = write!(xml, "<text>{}</text>", escape(&notification.body));
    }
    xml.push_str("</binding></visual>");
    if !notification.actions.is_empty() {
        xml.push_str("<actions>");
        for action in &notification.actions {
            let _ = write!(
                xml,
                "<action content=\"{}\" arguments=\"{}\"/>",
                escape(&action.label),
                escape(&notification.response(Some(action)).to_json())
            );
        }
        xml.push_str("</actions>");
    }
    if notification.silent {
        xml.push_str("<audio silent=\"true\"/>");
    }
    xml.push_str("</toast>");
    xml
}

/// Escapes text for an element or an attribute, whose line breaks would
/// become spaces, and drops what XML cannot hold.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\n' => escaped.push_str("&#10;"),
            '\t' => escaped.push_str("&#9;"),
            '\u{fffe}' | '\u{ffff}' => {}
            other if other.is_control() => {}
            other => escaped.push(other),
        }
    }
    escaped
}
