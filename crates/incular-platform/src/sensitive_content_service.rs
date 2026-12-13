//! Flutter's opt-in window content-sensitivity channel.

use incular_config::{ContentSensitivity, TargetPlatform};

use crate::{
    FlutterPlatformMessenger,
    message_codecs::{MessageValue, MethodCall, MethodCodecError, StandardMethodCodec},
};

#[derive(Debug, thiserror::Error)]
pub enum SensitiveContentServiceError<E> {
    #[error(transparent)]
    Codec(#[from] MethodCodecError),
    #[error("the sensitive content channel failed: {0}")]
    Transport(E),
    #[error("unexpected sensitive content reply to {0}")]
    UnexpectedReply(&'static str),
    #[error("the Android view reports an unrecognized content sensitivity")]
    UnknownNativeMode,
}

/// StandardMethodCodec adapter for an embedder that exposes Flutter's
/// optional sensitive-content channel.
pub struct SensitiveContentService<M> {
    messenger: M,
}

impl<M: FlutterPlatformMessenger> SensitiveContentService<M> {
    pub const CHANNEL: &str = "flutter/sensitivecontent";
    const IS_SUPPORTED: &str = "SensitiveContent.isSupported";
    const GET: &str = "SensitiveContent.getContentSensitivity";
    const SET: &str = "SensitiveContent.setContentSensitivity";

    #[must_use]
    pub const fn new(messenger: M) -> Self {
        Self { messenger }
    }

    /// Other platforms do not send a query on this Android-only channel.
    pub async fn is_supported_for(
        &mut self,
        platform: TargetPlatform,
    ) -> Result<bool, SensitiveContentServiceError<M::Error>> {
        if platform != TargetPlatform::Android {
            return Ok(false);
        }
        match self.invoke(Self::IS_SUPPORTED, MessageValue::Null).await? {
            MessageValue::Bool(value) => Ok(value),
            _ => Err(SensitiveContentServiceError::UnexpectedReply(
                Self::IS_SUPPORTED,
            )),
        }
    }

    pub async fn get_content_sensitivity(
        &mut self,
    ) -> Result<ContentSensitivity, SensitiveContentServiceError<M::Error>> {
        // Wire indices follow Flutter's enum, not the priority order of
        // the normalized Incular value.
        match self.invoke(Self::GET, MessageValue::Null).await? {
            MessageValue::Int(0) => Ok(ContentSensitivity::AutoSensitive),
            MessageValue::Int(1) => Ok(ContentSensitivity::Sensitive),
            MessageValue::Int(2) => Ok(ContentSensitivity::NotSensitive),
            MessageValue::Int(3) => Err(SensitiveContentServiceError::UnknownNativeMode),
            _ => Err(SensitiveContentServiceError::UnexpectedReply(Self::GET)),
        }
    }

    pub async fn set_content_sensitivity(
        &mut self,
        policy: ContentSensitivity,
    ) -> Result<(), SensitiveContentServiceError<M::Error>> {
        let index = match policy {
            ContentSensitivity::AutoSensitive => 0,
            ContentSensitivity::Sensitive => 1,
            ContentSensitivity::NotSensitive => 2,
        };
        self.invoke(Self::SET, MessageValue::Int(index)).await?;
        Ok(())
    }

    async fn invoke(
        &mut self,
        method: &'static str,
        arguments: MessageValue,
    ) -> Result<MessageValue, SensitiveContentServiceError<M::Error>> {
        let payload = StandardMethodCodec::encode_method_call(&MethodCall {
            method: method.into(),
            arguments,
        })?;
        let reply = self
            .messenger
            .send_platform_message(Self::CHANNEL, Some(payload))
            .await
            .map_err(SensitiveContentServiceError::Transport)?;
        match reply {
            Some(bytes) => Ok(StandardMethodCodec::decode_envelope(&bytes)?),
            None => Ok(MessageValue::Null),
        }
    }
}
