//! Gesture rejection transport shared by Flutter's UIKit and AppKit hosts.

use crate::{
    FlutterPlatformMessenger, PlatformViewCommand,
    message_codecs::{
        MessageValue, MethodCall, MethodCodecError, MissingPluginException, StandardMethodCodec,
    },
};

#[derive(Debug, thiserror::Error)]
pub enum DarwinGestureRejectionError<E> {
    #[error(transparent)]
    Codec(#[from] MethodCodecError),
    #[error(transparent)]
    MissingPlugin(#[from] MissingPluginException),
    #[error("a Darwin platform view identifier {0} exceeds the signed wire range")]
    IdOutOfRange(u64),
    #[error("while rejecting the current Darwin platform view gesture: {0}")]
    Transport(E),
}

/// Sends a retained rejection to a Flutter-compatible Darwin view host
/// that already owns the view. Unlike Android, the wire message addresses
/// the view's current intercepted gesture, not a separate gesture ID.
pub struct FlutterDarwinViewGestures<M> {
    messenger: M,
}

impl<M: FlutterPlatformMessenger> FlutterDarwinViewGestures<M> {
    #[must_use]
    pub const fn new(messenger: M) -> Self {
        Self { messenger }
    }

    /// Sends `rejectGesture` for a Darwin view; other commands are ignored.
    pub async fn dispatch_rejection(
        &mut self,
        command: &PlatformViewCommand,
    ) -> Result<bool, DarwinGestureRejectionError<M::Error>> {
        let (PlatformViewCommand::RejectGesture { id, .. }
        | PlatformViewCommand::RejectCurrentDarwinGesture { id }) = *command
        else {
            return Ok(false);
        };
        let id =
            i64::try_from(id.0).map_err(|_| DarwinGestureRejectionError::IdOutOfRange(id.0))?;
        let message = StandardMethodCodec::encode_method_call(&MethodCall {
            method: "rejectGesture".into(),
            arguments: MessageValue::Map(vec![(
                MessageValue::String("id".into()),
                MessageValue::Int(id),
            )]),
        })?;
        const CHANNEL: &str = "flutter/platform_views";
        let reply = self
            .messenger
            .send_platform_message(CHANNEL, Some(message))
            .await
            .map_err(DarwinGestureRejectionError::Transport)?
            .ok_or_else(|| MissingPluginException {
                message: Some(format!(
                    "No implementation found for method rejectGesture on channel {CHANNEL}"
                )),
            })?;
        StandardMethodCodec::decode_envelope(&reply)?;
        Ok(true)
    }
}
