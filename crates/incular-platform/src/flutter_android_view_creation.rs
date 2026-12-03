//! Legacy Android view creation on an existing Flutter-compatible messenger.
//!
//! This adapter exchanges creation messages and records the host's result.
//! It does not install an Android view or change Incular's WGPU renderer.

use incular_config::TextDirection;
use incular_core::{Offset, Size};

use crate::{
    FlutterPlatformMessenger, PlatformViewCommand, PlatformViewId,
    message_codecs::{
        MessageValue, MethodCall, MethodCodecError, MissingPluginException, StandardMethodCodec,
    },
};

/// Which legacy composition paths a creation request permits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidViewCreationMode {
    /// Request a texture with Virtual Display as the Android fallback.
    TextureOrVirtualDisplay,
    /// Request a texture with legacy Hybrid Composition as the fallback.
    TextureOrHybrid,
    /// Request legacy Hybrid Composition directly, without a size.
    Hybrid,
}

/// The composition selected by the existing Android host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidViewCreation {
    /// The host returned the texture ID used for either texture route.
    Texture(i64),
    /// The host uses the Android hierarchy instead of providing a texture.
    Hybrid,
}

impl AndroidViewCreation {
    /// Whether the result needs a view rather than a texture.
    #[must_use]
    pub const fn requires_view_composition(self) -> bool {
        matches!(self, Self::Hybrid)
    }
}

/// Parameters for one Android view creation request.
pub struct AndroidViewCreateRequest<'a> {
    /// Process-unique view identifier.
    pub id: PlatformViewId,
    /// View factory registered on the host.
    pub view_type: &'a str,
    /// Direction to apply when constructing the native view.
    pub direction: TextDirection,
    /// Logical size for a texture-capable request; ignored in hybrid-only mode.
    pub size: Option<Size>,
    /// Optional logical window offset.
    pub position: Option<Offset>,
    /// Encoded parameters, which are opaque to the transport.
    pub params: Option<&'a [u8]>,
}

/// A legacy Android platform view creation request could not complete.
#[derive(Debug, thiserror::Error)]
pub enum AndroidViewCreationError<E> {
    /// A malformed wire message or a host platform exception.
    #[error(transparent)]
    Codec(#[from] MethodCodecError),
    /// There was no implementation for the channel call.
    #[error(transparent)]
    MissingPlugin(#[from] MissingPluginException),
    /// The request's ID exceeds the method codec's signed range.
    #[error("Android view ID {0} does not fit the signed platform channel")]
    IdOutOfRange(u64),
    /// The caller must lay out a texture-capable view before creating it.
    #[error("Android texture creation needs a positive finite size")]
    InvalidSize,
    /// Window coordinates must be finite.
    #[error("Android view position must be finite")]
    InvalidPosition,
    /// The host offered a composition path outside the requested options.
    #[error("Android host did not return a supported creation result")]
    UnsupportedReply,
    /// The messenger rejected the call.
    #[error("Android view creation transport failed: {0}")]
    Transport(E),
}

/// Creates Android views through a compatible embedder's legacy channel.
pub struct FlutterAndroidViewCreation<M> {
    messenger: M,
}

impl<M: FlutterPlatformMessenger> FlutterAndroidViewCreation<M> {
    /// Channel used by the three supported legacy controls.
    pub const CHANNEL: &str = "flutter/platform_views";

    /// Uses the supplied transport, which must already be connected to an
    /// Android embedder implementing the Flutter-compatible channel.
    #[must_use]
    pub const fn new(messenger: M) -> Self {
        Self { messenger }
    }

    /// Sends the creation packet and returns the composition decision from
    /// the successful reply. A later capability change does not reinterpret
    /// that reply. A null response is a hybrid fallback only when permitted.
    ///
    /// # Errors
    /// Returns a typed error for invalid geometry, channel or codec failure,
    /// or an unsupported host response. No alternate renderer is started.
    pub async fn create(
        &mut self,
        mode: AndroidViewCreationMode,
        request: AndroidViewCreateRequest<'_>,
    ) -> Result<AndroidViewCreation, AndroidViewCreationError<M::Error>> {
        let id = i64::try_from(request.id.0)
            .map_err(|_| AndroidViewCreationError::IdOutOfRange(request.id.0))?;
        let direction = match request.direction {
            TextDirection::Ltr => 0,
            TextDirection::Rtl => 1,
        };
        let mut args = vec![
            ("id", MessageValue::Int(id)),
            (
                "viewType",
                MessageValue::String(request.view_type.to_owned()),
            ),
            ("direction", MessageValue::Int(direction)),
        ];
        match mode {
            AndroidViewCreationMode::Hybrid => args.push(("hybrid", MessageValue::Bool(true))),
            _ => {
                let Some(size) = request.size.filter(|size| {
                    size.width.is_finite()
                        && size.width > 0.
                        && size.height.is_finite()
                        && size.height > 0.
                }) else {
                    return Err(AndroidViewCreationError::InvalidSize);
                };
                args.push(("width", MessageValue::Float(f64::from(size.width))));
                args.push(("height", MessageValue::Float(f64::from(size.height))));
                if mode == AndroidViewCreationMode::TextureOrHybrid {
                    args.push(("hybridFallback", MessageValue::Bool(true)));
                }
            }
        }
        if let Some(position) = request.position {
            if !position.x.is_finite() || !position.y.is_finite() {
                return Err(AndroidViewCreationError::InvalidPosition);
            }
            args.push(("left", MessageValue::Float(f64::from(position.x))));
            args.push(("top", MessageValue::Float(f64::from(position.y))));
        }
        if let Some(params) = request.params {
            args.push(("params", MessageValue::Bytes(params.to_vec())));
        }
        let message = StandardMethodCodec::encode_method_call(&MethodCall {
            method: "create".into(),
            arguments: MessageValue::Map(
                args.into_iter()
                    .map(|(key, value)| (MessageValue::String(key.into()), value))
                    .collect(),
            ),
        })?;
        let reply = self
            .messenger
            .send_platform_message(Self::CHANNEL, Some(message))
            .await
            .map_err(AndroidViewCreationError::Transport)?
            .ok_or_else(|| MissingPluginException {
                message: Some(format!(
                    "No implementation found for method create on channel {}",
                    Self::CHANNEL
                )),
            })?;
        let choice = StandardMethodCodec::decode_envelope(&reply)?;
        match (mode, choice) {
            (AndroidViewCreationMode::Hybrid, _)
            | (AndroidViewCreationMode::TextureOrHybrid, MessageValue::Null) => {
                Ok(AndroidViewCreation::Hybrid)
            }
            (_, MessageValue::Int(id)) => Ok(AndroidViewCreation::Texture(id)),
            _ => Err(AndroidViewCreationError::UnsupportedReply),
        }
    }

    /// Adapts a runtime-created request. A host selects its allowed mode;
    /// other runtime commands do not send anything through this adapter.
    ///
    /// # Errors
    /// Returns the same validation and wire errors as [Self::create].
    pub async fn dispatch_creation(
        &mut self,
        mode: AndroidViewCreationMode,
        command: &PlatformViewCommand,
    ) -> Result<Option<AndroidViewCreation>, AndroidViewCreationError<M::Error>> {
        let PlatformViewCommand::Create {
            id,
            view_type,
            layout_direction,
            creation_params,
            initial_layout,
        } = command
        else {
            return Ok(None);
        };
        self.create(
            mode,
            AndroidViewCreateRequest {
                id: *id,
                view_type,
                direction: *layout_direction,
                size: initial_layout.map(|layout| layout.size),
                position: initial_layout.map(|layout| layout.origin),
                params: (!creation_params.is_empty()).then_some(creation_params.as_slice()),
            },
        )
        .await
        .map(Some)
    }
}
