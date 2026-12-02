//! Flutter's Android platform-view gesture-rejection host transport.

use crate::{
    FlutterPlatformMessenger, PlatformViewCommand, PlatformViewId,
    message_codecs::{
        MessageValue, MethodCall, MethodCodecError, MissingPluginException, StandardMethodCodec,
    },
};

/// Chooses the Android host channel without selecting a compositor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AndroidGestureRejectionProtocol {
    /// Texture, Surface, and Expensive Android controllers use this channel.
    Legacy,
    /// A hybrid-only controller uses the newer platform views channel.
    Hybrid,
}

impl AndroidGestureRejectionProtocol {
    #[must_use]
    pub const fn channel(self) -> &'static str {
        match self {
            Self::Legacy => "flutter/platform_views",
            Self::Hybrid => "flutter/platform_views_2",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AndroidGestureRejectionError<E> {
    #[error(transparent)]
    Codec(#[from] MethodCodecError),
    #[error(transparent)]
    MissingPlugin(#[from] MissingPluginException),
    #[error("an Android view or gesture identifier {0} exceeds the signed wire range")]
    IdOutOfRange(u64),
    #[error("while notifying the Android platform view about a rejected gesture: {0}")]
    Transport(E),
}

/// Sends Android gesture decisions to a Flutter-compatible embedder that
/// already manages this view. It does not create a view or pick a renderer.
pub struct FlutterAndroidViewGestures<M> {
    messenger: M,
    protocol: AndroidGestureRejectionProtocol,
}

impl<M: FlutterPlatformMessenger> FlutterAndroidViewGestures<M> {
    #[must_use]
    pub const fn new(messenger: M, protocol: AndroidGestureRejectionProtocol) -> Self {
        Self {
            messenger,
            protocol,
        }
    }

    /// Like the Flutter controller, omits `gestureId` when not supplied.
    pub async fn reject_gesture(
        &mut self,
        view: PlatformViewId,
        embedder_id: Option<u64>,
    ) -> Result<(), AndroidGestureRejectionError<M::Error>> {
        let integer = |value| {
            i64::try_from(value)
                .map(MessageValue::Int)
                .map_err(|_| AndroidGestureRejectionError::IdOutOfRange(value))
        };
        let mut fields = Vec::with_capacity(if embedder_id.is_some() { 2 } else { 1 });
        fields.push((MessageValue::String("id".into()), integer(view.0)?));
        if let Some(embedder_id) = embedder_id {
            fields.push((
                MessageValue::String("gestureId".into()),
                integer(embedder_id)?,
            ));
        }
        let message = StandardMethodCodec::encode_method_call(&MethodCall {
            method: "rejectGesture".into(),
            arguments: MessageValue::Map(fields),
        })?;
        let channel = self.protocol.channel();
        let reply = self
            .messenger
            .send_platform_message(channel, Some(message))
            .await
            .map_err(AndroidGestureRejectionError::Transport)?
            .ok_or_else(|| MissingPluginException {
                message: Some(format!(
                    "No implementation found for method rejectGesture on channel {channel}"
                )),
            })?;
        StandardMethodCodec::decode_envelope(&reply)?;
        Ok(())
    }

    /// Sends the real runtime's rejection command. Other platform commands
    /// remain the responsibility of the caller's view host.
    pub async fn dispatch_rejection(
        &mut self,
        command: &PlatformViewCommand,
    ) -> Result<bool, AndroidGestureRejectionError<M::Error>> {
        let PlatformViewCommand::RejectGesture { id, embedder_id } = *command else {
            return Ok(false);
        };
        self.reject_gesture(id, Some(embedder_id)).await?;
        Ok(true)
    }
}
