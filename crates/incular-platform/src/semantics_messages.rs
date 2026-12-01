//! Typed Flutter accessibility events for embedders with a Flutter-protocol
//! transport. Native accessibility backends can keep their own delivery APIs.

mod custom_event;

use std::{fmt, future::Future};

pub use custom_event::CustomSemanticsEvent;

use incular_config::TextDirection;
use incular_core::{ValueNotifier, reactivity::Subscription};

use crate::message_codecs::{MessageCodecError, MessageValue, StandardMessageCodec};

/// Urgency requested by an accessibility announcement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Assertiveness {
    /// Announce when assistive technology is idle.
    #[default]
    Polite,
    /// Request interruption for a time-sensitive announcement.
    Assertive,
}

/// Text announced on a specific view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticsAnnouncement {
    pub view_id: i64,
    pub message: String,
    pub text_direction: TextDirection,
    pub assertiveness: Assertiveness,
}

impl SemanticsAnnouncement {
    /// Creates a polite announcement, Flutter's default.
    #[must_use]
    pub fn new(view_id: i64, message: impl Into<String>, direction: TextDirection) -> Self {
        Self {
            view_id,
            message: message.into(),
            text_direction: direction,
            assertiveness: Assertiveness::Polite,
        }
    }

    #[must_use]
    pub const fn assertiveness(mut self, assertiveness: Assertiveness) -> Self {
        self.assertiveness = assertiveness;
        self
    }
}

/// A notification delivered to Flutter-compatible accessibility transports.
#[derive(Clone, Debug, PartialEq)]
pub enum SemanticsEvent {
    Announce(SemanticsAnnouncement),
    Tooltip(String),
    Tap,
    LongPress,
    Focus,
    /// A named event understood by the application embedder.
    Custom(CustomSemanticsEvent),
}

impl From<CustomSemanticsEvent> for SemanticsEvent {
    fn from(event: CustomSemanticsEvent) -> Self {
        Self::Custom(event)
    }
}

impl fmt::Display for SemanticsEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Announce(_) => "AnnounceSemanticsEvent",
            Self::Tooltip(_) => "TooltipSemanticsEvent",
            Self::Tap => "TapSemanticEvent",
            Self::LongPress => "LongPressSemanticsEvent",
            Self::Focus => "FocusSemanticEvent",
            Self::Custom(event) => return fmt::Display::fmt(event, f),
        };
        let (_, data) = self.clone().into_parts();
        custom_event::format_event(
            name,
            data.iter().filter_map(|(key, value)| match key {
                MessageValue::String(key) => Some((key.as_str(), value)),
                _ => None,
            }),
            f,
        )
    }
}

impl SemanticsEvent {
    fn into_parts(self) -> (String, Vec<(MessageValue, MessageValue)>) {
        use MessageValue::{Int, String};
        let kv = |name: &str, value| (String(name.into()), value);
        let (kind, fields) = match self {
            Self::Announce(announcement) => {
                let mut fields = vec![
                    kv("viewId", Int(announcement.view_id)),
                    kv("message", String(announcement.message)),
                    kv(
                        "textDirection",
                        Int(match announcement.text_direction {
                            TextDirection::Rtl => 0,
                            TextDirection::Ltr => 1,
                        }),
                    ),
                ];
                if announcement.assertiveness == Assertiveness::Assertive {
                    fields.push(kv("assertiveness", Int(1)));
                }
                ("announce", fields)
            }
            Self::Tooltip(message) => ("tooltip", vec![kv("message", String(message))]),
            Self::Tap => ("tap", Vec::new()),
            Self::LongPress => ("longPress", Vec::new()),
            Self::Focus => ("focus", Vec::new()),
            Self::Custom(event) => return event.into_parts(),
        };
        (kind.to_owned(), fields)
    }

    /// Returns the message map sent over the accessibility channel.
    #[must_use]
    pub fn to_map(&self, node_id: Option<i64>) -> MessageValue {
        self.clone().into_map(node_id)
    }

    fn into_map(self, node_id: Option<i64>) -> MessageValue {
        use MessageValue::{Int, Map, String};
        let kv = |name: &str, value| (String(name.into()), value);
        let (kind, data) = self.into_parts();
        let mut envelope = vec![kv("type", String(kind)), kv("data", Map(data))];
        if let Some(node_id) = node_id {
            envelope.push(kv("nodeId", Int(node_id)));
        }
        Map(envelope)
    }

    /// Encodes the standard accessibility envelope. The associated node is
    /// optional and goes beside the event data, not inside it.
    pub fn encode(self, node_id: Option<i64>) -> Result<Vec<u8>, MessageCodecError> {
        Ok(
            StandardMessageCodec::encode_message(&self.into_map(node_id))?
                .expect("a non-null accessibility map always encodes"),
        )
    }
}

/// An incoming platform notification that assistive technology focused a node.
///
/// It is independent of keyboard focus and of the outgoing
/// [`SemanticsEvent::Focus`] request. The ID belongs to the embedder's
/// current semantic projection, not a widget, element or input-focus node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AccessibilityFocusNotice {
    pub node_id: i64,
}

/// Invalid input on the Flutter-compatible accessibility channel.
#[derive(Debug, thiserror::Error)]
pub enum AccessibilityFocusMessageError {
    #[error(transparent)]
    Codec(#[from] MessageCodecError),
    #[error("accessibility message must be a map with a string type")]
    InvalidMessage,
    #[error("didGainFocus message must have an integer nodeId")]
    InvalidNodeId,
}

impl AccessibilityFocusNotice {
    /// Decodes the `flutter/accessibility` notification. Other well-formed
    /// message types do not change the recorded assistive-technology focus.
    pub fn decode(bytes: &[u8]) -> Result<Option<Self>, AccessibilityFocusMessageError> {
        use MessageValue::{Int, Map, String};

        let Map(fields) = StandardMessageCodec::decode_message(Some(bytes))? else {
            return Err(AccessibilityFocusMessageError::InvalidMessage);
        };
        // StandardMessageCodec's Dart Map assignment makes the last value
        // win when an incoming payload repeats a field.
        let lookup = |name: &str| {
            fields
                .iter()
                .rev()
                .find_map(|(k, v)| matches!(k, String(key) if key == name).then_some(v))
        };
        let Some(String(kind)) = lookup("type") else {
            return Err(AccessibilityFocusMessageError::InvalidMessage);
        };
        if kind != "didGainFocus" {
            return Ok(None);
        }
        let Some(Int(node_id)) = lookup("nodeId") else {
            return Err(AccessibilityFocusMessageError::InvalidNodeId);
        };
        Ok(Some(Self { node_id: *node_id }))
    }
}

/// The last platform accessibility focus reported to one framework binding.
/// Keep a distinct instance per binding; a node ID is not process-global.
#[derive(Clone)]
pub struct AccessibilityFocus {
    node_id: ValueNotifier<Option<i64>>,
}

impl Default for AccessibilityFocus {
    fn default() -> Self {
        Self {
            node_id: ValueNotifier::new(None),
        }
    }
}

impl AccessibilityFocus {
    #[must_use]
    pub fn node_id(&self) -> Option<i64> {
        self.node_id.value()
    }

    /// Notifies synchronously on a changed ID; identical reports do not
    /// retrigger route capture.
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> Subscription {
        self.node_id.add_listener(listener)
    }

    pub fn report(&self, notice: AccessibilityFocusNotice) -> bool {
        self.node_id.set_value(Some(notice.node_id))
    }

    /// Receives a raw platform message. Returns whether focus changed;
    /// unrelated messages do not erase the last known node.
    pub fn handle_message(&self, bytes: &[u8]) -> Result<bool, AccessibilityFocusMessageError> {
        Ok(AccessibilityFocusNotice::decode(bytes)?.is_some_and(|notice| self.report(notice)))
    }
}

/// Sends encoded accessibility events on behalf of an embedder.
pub trait AccessibilityMessenger {
    type Error;

    fn send_accessibility_message(
        &mut self,
        channel: &'static str,
        payload: Vec<u8>,
    ) -> impl Future<Output = Result<(), Self::Error>>;
}

/// The codec or platform transport failed while sending a semantics message.
#[derive(Debug, thiserror::Error)]
pub enum SemanticsMessageError<E> {
    #[error(transparent)]
    Encode(#[from] MessageCodecError),
    #[error("while sending accessibility event: {0}")]
    Send(E),
}

/// Async failure reported by an attached semantic node. The original
/// transport error is preserved alongside its framework context.
pub struct SemanticsNodeErrorReport<'a, E> {
    pub node_id: i64,
    pub error: &'a SemanticsMessageError<E>,
    pub library: &'static str,
    pub context: &'static str,
}

type NodeErrorReporter<E> = Box<dyn for<'a> FnMut(SemanticsNodeErrorReport<'a, E>)>;

/// Flutter's `SemanticsService` for embedders that own an accessibility
/// channel. It waits for transport delivery; it does not speak the text itself.
pub struct SemanticsService<M: AccessibilityMessenger> {
    messenger: M,
    node_error_reporter: Option<NodeErrorReporter<M::Error>>,
}

impl<M: AccessibilityMessenger> SemanticsService<M> {
    pub const CHANNEL: &str = "flutter/accessibility";

    #[must_use]
    pub const fn new(messenger: M) -> Self {
        Self {
            messenger,
            node_error_reporter: None,
        }
    }

    /// Registers the embedder's framework error handler for node events.
    /// The typed Result is still returned to Rust callers. Announcements
    /// made directly through the service report errors to their caller only.
    pub fn set_node_error_reporter(
        &mut self,
        reporter: impl for<'a> FnMut(SemanticsNodeErrorReport<'a, M::Error>) + 'static,
    ) {
        self.node_error_reporter = Some(Box::new(reporter));
    }

    pub fn clear_node_error_reporter(&mut self) {
        self.node_error_reporter = None;
    }

    /// Sends one view-targeted announcement without a node ID.
    pub async fn send_announcement(
        &mut self,
        announcement: SemanticsAnnouncement,
    ) -> Result<(), SemanticsMessageError<M::Error>> {
        self.send(None, SemanticsEvent::Announce(announcement))
            .await
    }

    /// Sends the tooltip text without assigning it to a node ID.
    pub async fn send_tooltip(
        &mut self,
        message: impl Into<String>,
    ) -> Result<(), SemanticsMessageError<M::Error>> {
        self.send(None, SemanticsEvent::Tooltip(message.into()))
            .await
    }

    /// Sends an event for an attached node. Detached nodes are ignored
    /// without encoding or invoking the transport.
    pub async fn send_node_event(
        &mut self,
        attached_node_id: Option<i64>,
        event: SemanticsEvent,
    ) -> Result<bool, SemanticsMessageError<M::Error>> {
        let Some(node_id) = attached_node_id else {
            return Ok(false);
        };
        self.send_with_error_context(
            node_id,
            event,
            "semantics library",
            "while sending accessibility event",
        )
        .await
        .map(|()| true)
    }

    /// Issues the Navigator's focus request when a covering route has
    /// disposed. Unlike a widget's own event, the node ID was recorded by
    /// the host, so the transport validates it against its current view.
    pub async fn restore_route_focus(
        &mut self,
        node_id: i64,
    ) -> Result<(), SemanticsMessageError<M::Error>> {
        self.send_with_error_context(
            node_id,
            SemanticsEvent::Focus,
            "widgets library",
            "while restoring focus in the navigator",
        )
        .await
    }

    async fn send_with_error_context(
        &mut self,
        node_id: i64,
        event: SemanticsEvent,
        library: &'static str,
        context: &'static str,
    ) -> Result<(), SemanticsMessageError<M::Error>> {
        let result = self.send(Some(node_id), event).await;
        if let Err(error) = &result
            && let Some(reporter) = &mut self.node_error_reporter
        {
            reporter(SemanticsNodeErrorReport {
                node_id,
                error,
                library,
                context,
            });
        }
        result
    }

    async fn send(
        &mut self,
        node_id: Option<i64>,
        event: SemanticsEvent,
    ) -> Result<(), SemanticsMessageError<M::Error>> {
        let bytes = event.encode(node_id)?;
        self.messenger
            .send_accessibility_message(Self::CHANNEL, bytes)
            .await
            .map_err(SemanticsMessageError::Send)
    }
}
