//! Legacy Android view creation on an existing Flutter-compatible messenger.
//!
//! This adapter exchanges creation messages and records the host's result.
//! It does not install an Android view or change Incular's WGPU renderer.

use std::collections::BTreeMap;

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

/// A legacy Android platform view request could not complete.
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
    #[error("Android texture geometry needs a positive finite size")]
    InvalidSize,
    /// Window coordinates must be finite.
    #[error("Android view position must be finite")]
    InvalidPosition,
    /// The host offered a composition path outside the requested options.
    #[error("Android host did not return a supported creation result")]
    UnsupportedReply,
    /// The host composes this view in its own hierarchy.
    #[error("Android hybrid views do not support texture offsets")]
    HybridOffset,
    /// A hybrid view does not have a resizable texture.
    #[error("Android hybrid views do not support texture resizing")]
    HybridResize,
    /// The reply did not contain a recognized logical texture size.
    #[error("Android resize reply must contain finite non-negative width and height")]
    InvalidResizeReply,
    /// The messenger rejected the call.
    #[error("Android view transport failed: {0}")]
    Transport(E),
}

#[derive(Clone, Copy)]
struct ViewState {
    composition: AndroidViewCreation,
    last_offset: Offset,
    direction: TextDirection,
}

/// Creates and manages Android view IDs through a compatible embedder's
/// legacy channel. The caller must explicitly dispose any created view.
pub struct FlutterAndroidViewCreation<M> {
    messenger: M,
    created: BTreeMap<PlatformViewId, ViewState>,
}

impl<M: FlutterPlatformMessenger> FlutterAndroidViewCreation<M> {
    /// Channel used by the three supported legacy controls.
    pub const CHANNEL: &str = "flutter/platform_views";

    /// Uses the supplied transport, which must already be connected to an
    /// Android embedder implementing the Flutter-compatible channel.
    #[must_use]
    pub const fn new(messenger: M) -> Self {
        Self {
            messenger,
            created: BTreeMap::new(),
        }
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
        let id = Self::wire_id(request.id)?;
        let direction = wire_direction(request.direction);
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
                let Some(size) = request.size.filter(nonempty_size) else {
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
        let choice = self.invoke("create", args).await?;
        let composition = match (mode, choice) {
            (AndroidViewCreationMode::Hybrid, _)
            | (AndroidViewCreationMode::TextureOrHybrid, MessageValue::Null) => {
                AndroidViewCreation::Hybrid
            }
            (_, MessageValue::Int(id)) => AndroidViewCreation::Texture(id),
            _ => return Err(AndroidViewCreationError::UnsupportedReply),
        };
        self.created.insert(
            request.id,
            ViewState {
                composition,
                last_offset: Offset::ZERO,
                direction: request.direction,
            },
        );
        Ok(composition)
    }

    /// Moves a created texture view. Before creation, after disposal, or
    /// when the offset is unchanged, returns false without sending a message.
    /// Creation's optional position does not populate the post-creation
    /// offset cache.
    ///
    /// # Errors
    /// Reports hybrid composition, invalid coordinates, or transport failure.
    pub async fn set_offset(
        &mut self,
        id: PlatformViewId,
        offset: Offset,
    ) -> Result<bool, AndroidViewCreationError<M::Error>> {
        let Some(view) = self.created.get_mut(&id) else {
            return Ok(false);
        };
        if view.composition.requires_view_composition() {
            return Err(AndroidViewCreationError::HybridOffset);
        }
        if view.last_offset == offset {
            return Ok(false);
        }
        if !offset.x.is_finite() || !offset.y.is_finite() {
            return Err(AndroidViewCreationError::InvalidPosition);
        }
        // As in the original controller, record what was sent, not what
        // the host might have rendered by the time its reply arrives.
        view.last_offset = offset;
        self.invoke(
            "offset",
            [
                ("id", MessageValue::Int(Self::wire_id(id)?)),
                ("top", MessageValue::Float(f64::from(offset.y))),
                ("left", MessageValue::Float(f64::from(offset.x))),
            ],
        )
        .await?;
        Ok(true)
    }

    /// Updates layout direction only for a created view. Repeated values,
    /// unknown IDs, and disposed views do not send anything. To choose
    /// direction before creation, set it on [AndroidViewCreateRequest].
    ///
    /// # Errors
    /// Reports a transport or platform reply failure.
    pub async fn set_direction(
        &mut self,
        id: PlatformViewId,
        direction: TextDirection,
    ) -> Result<bool, AndroidViewCreationError<M::Error>> {
        let Some(view) = self.created.get_mut(&id) else {
            return Ok(false);
        };
        if view.direction == direction {
            return Ok(false);
        }
        view.direction = direction;
        self.invoke(
            "setDirection",
            [
                ("id", MessageValue::Int(Self::wire_id(id)?)),
                ("direction", MessageValue::Int(wire_direction(direction))),
            ],
        )
        .await?;
        Ok(true)
    }

    /// Forwards the runtime's direction command for a created view. Other
    /// commands do not send anything through this entry point.
    ///
    /// # Errors
    /// Returns the same errors as [Self::set_direction].
    pub async fn dispatch_direction(
        &mut self,
        command: &PlatformViewCommand,
    ) -> Result<bool, AndroidViewCreationError<M::Error>> {
        let PlatformViewCommand::SetDirection { id, direction } = *command else {
            return Ok(false);
        };
        self.set_direction(id, direction).await
    }

    /// Requests a texture resize and returns the actual logical size from
    /// the host, which may differ from the requested size. Unknown and
    /// disposed views return None and do not send a resize request.
    ///
    /// # Errors
    /// Reports invalid dimensions, hybrid composition, a malformed resize
    /// reply, or a transport failure. This operation never creates a view.
    pub async fn resize(
        &mut self,
        id: PlatformViewId,
        requested: Size,
    ) -> Result<Option<Size>, AndroidViewCreationError<M::Error>> {
        let Some(view) = self.created.get(&id) else {
            return Ok(None);
        };
        if view.composition.requires_view_composition() {
            return Err(AndroidViewCreationError::HybridResize);
        }
        if !nonempty_size(&requested) {
            return Err(AndroidViewCreationError::InvalidSize);
        }
        let reply = self
            .invoke(
                "resize",
                [
                    ("id", MessageValue::Int(Self::wire_id(id)?)),
                    ("width", MessageValue::Float(f64::from(requested.width))),
                    ("height", MessageValue::Float(f64::from(requested.height))),
                ],
            )
            .await?;
        decode_resize_size(reply)
            .map(Some)
            .ok_or(AndroidViewCreationError::InvalidResizeReply)
    }

    /// Releases a created view with the correct composition flag. A view
    /// never installed through this adapter, or already disposed, sends no
    /// message. A disposed ID no longer accepts offset updates.
    ///
    /// # Errors
    /// Reports a transport or host failure while disposing a live view.
    pub async fn dispose(
        &mut self,
        id: PlatformViewId,
    ) -> Result<bool, AndroidViewCreationError<M::Error>> {
        let Some(view) = self.created.remove(&id) else {
            return Ok(false);
        };
        self.invoke(
            "dispose",
            [
                ("id", MessageValue::Int(Self::wire_id(id)?)),
                (
                    "hybrid",
                    MessageValue::Bool(view.composition.requires_view_composition()),
                ),
            ],
        )
        .await?;
        Ok(true)
    }

    fn wire_id(id: PlatformViewId) -> Result<i64, AndroidViewCreationError<M::Error>> {
        i64::try_from(id.0).map_err(|_| AndroidViewCreationError::IdOutOfRange(id.0))
    }

    async fn invoke(
        &mut self,
        method: &'static str,
        fields: impl IntoIterator<Item = (&'static str, MessageValue)>,
    ) -> Result<MessageValue, AndroidViewCreationError<M::Error>> {
        let message = StandardMethodCodec::encode_method_call(&MethodCall {
            method: method.into(),
            arguments: MessageValue::Map(
                fields
                    .into_iter()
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
                    "No implementation found for method {method} on channel {}",
                    Self::CHANNEL,
                )),
            })?;
        Ok(StandardMethodCodec::decode_envelope(&reply)?)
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

fn nonempty_size(size: &Size) -> bool {
    size.width.is_finite() && size.width > 0. && size.height.is_finite() && size.height > 0.
}

fn decode_resize_size(reply: MessageValue) -> Option<Size> {
    let MessageValue::Map(fields) = reply else {
        return None;
    };
    let mut width = None;
    let mut height = None;
    for (key, value) in fields {
        let MessageValue::String(key) = key else {
            continue;
        };
        let slot = match key.as_str() {
            "width" => &mut width,
            "height" => &mut height,
            _ => continue,
        };
        let MessageValue::Float(dimension) = value else {
            return None;
        };
        if !dimension.is_finite()
            || dimension < 0.
            || dimension > f64::from(f32::MAX)
            || slot.replace(dimension as f32).is_some()
        {
            return None;
        }
    }
    Size::maybe_new(width?, height?)
}

const fn wire_direction(direction: TextDirection) -> i64 {
    match direction {
        TextDirection::Ltr => 0,
        TextDirection::Rtl => 1,
    }
}
