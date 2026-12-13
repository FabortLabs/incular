//! Gesture decision transport shared by Flutter's UIKit and AppKit hosts.

use crate::{
    FlutterPlatformMessenger, PlatformViewCommand, PlatformViewId,
    message_codecs::{
        MessageValue, MethodCall, MethodCodecError, MissingPluginException, StandardMethodCodec,
    },
};

#[derive(Debug, thiserror::Error)]
pub enum DarwinViewGestureError<E> {
    #[error(transparent)]
    Codec(#[from] MethodCodecError),
    #[error(transparent)]
    MissingPlugin(#[from] MissingPluginException),
    #[error("a Darwin platform view identifier {0} exceeds the signed wire range")]
    IdOutOfRange(u64),
    #[error("while sending a Darwin platform view gesture decision: {0}")]
    Transport(E),
}

/// Sends a retained gesture decision to a Flutter-compatible Darwin view host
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
    ) -> Result<bool, DarwinViewGestureError<M::Error>> {
        let (PlatformViewCommand::RejectGesture { id, .. }
        | PlatformViewCommand::RejectCurrentDarwinGesture { id }) = *command
        else {
            return Ok(false);
        };
        self.send_decision("rejectGesture", id).await?;
        Ok(true)
    }

    /// Sends `acceptGesture` when the retained arena forwards the first
    /// down of an accepted contact. Its later pointer samples already
    /// belong to the native gesture and do not emit more decisions.
    pub async fn dispatch_acceptance(
        &mut self,
        command: &PlatformViewCommand,
    ) -> Result<bool, DarwinViewGestureError<M::Error>> {
        let PlatformViewCommand::Pointer { id, event } = command else {
            return Ok(false);
        };
        if event.phase != incular_core::PointerPhase::Down {
            return Ok(false);
        }
        self.send_decision("acceptGesture", *id).await?;
        Ok(true)
    }

    async fn send_decision(
        &mut self,
        method: &'static str,
        id: PlatformViewId,
    ) -> Result<(), DarwinViewGestureError<M::Error>> {
        let id = i64::try_from(id.0).map_err(|_| DarwinViewGestureError::IdOutOfRange(id.0))?;
        let message = StandardMethodCodec::encode_method_call(&MethodCall {
            method: method.into(),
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
            .map_err(DarwinViewGestureError::Transport)?
            .ok_or_else(|| MissingPluginException {
                message: Some(format!(
                    "No implementation found for method {method} on channel {CHANNEL}"
                )),
            })?;
        StandardMethodCodec::decode_envelope(&reply)?;
        Ok(())
    }
}
