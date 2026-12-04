//! An optional Flutter text-input channel adapter for embedders that speak
//! Flutter's JSON method protocol instead of Incular's native IME events.

use std::{cell::RefCell, rc::Rc};

use incular_platform::{
    FlutterInboundMessenger, FlutterJsonMethodChannel, FlutterJsonMethodResult,
    FlutterScribbleRegistry, FlutterTextInputConfiguration, PlatformEvent, TextInputClientId,
    TextInputState,
    message_codecs::{JsonMethodCodec, JsonMethodCodecError, MethodCall},
};
use incular_text::{
    FlutterTextDeltaError, FlutterTextEditingDelta, FlutterTextEditingValue, FlutterTextSelection,
    SelectionChangedCause, TextAffinity, TextEditingValue, TextRange, TextSelection,
    project_flutter_selection,
};
use serde_json::{Map, Value, json};

/// The default inbound `flutter/textinput` handler for an opt-in Flutter
/// embedder. Install this when setting up the runtime, before any field attaches.
#[derive(Clone)]
pub struct FlutterTextInputBinding {
    scribble: Rc<RefCell<FlutterScribbleRegistry>>,
}

impl FlutterTextInputBinding {
    pub const CHANNEL: FlutterJsonMethodChannel =
        FlutterJsonMethodChannel::new(FlutterDeltaTextInputConnection::CHANNEL);

    /// Registers or replaces the local text-input channel handler. The
    /// messenger does not keep the runtime alive. While the handler is
    /// installed it owns Apple IME shortcut delivery for focused editors.
    /// Install and route inbound messages outside a runtime borrow.
    #[must_use]
    pub fn install(
        inbound: &FlutterInboundMessenger,
        runtime: &Rc<RefCell<crate::Runtime>>,
    ) -> Self {
        let binding_lifetime = Rc::new(());
        runtime.borrow_mut().flutter_text_input_binding = Rc::downgrade(&binding_lifetime);
        let runtime = Rc::downgrade(runtime);
        let scribble = Rc::new(RefCell::new(FlutterScribbleRegistry::new()));
        Self::CHANNEL.set_method_call_handler(inbound, {
            let scribble = scribble.clone();
            move |call, reply| {
                let _binding_lifetime = &binding_lifetime;
                let result = if let Some(runtime) = runtime.upgrade() {
                    match (runtime.try_borrow_mut(), scribble.try_borrow_mut()) {
                        (Ok(mut runtime), Ok(mut scribble)) => {
                            runtime.handle_flutter_text_input_method(&call, &mut scribble)
                        }
                        _ => FlutterJsonMethodResult::Error(Box::new(FlutterTextInputBindingBusy)),
                    }
                } else {
                    FlutterJsonMethodResult::NotImplemented
                };
                let _ = reply(result);
            }
        });
        Self { scribble }
    }

    /// Installs this handler for an explicit Flutter view. Call before the
    /// editor attaches, so its first keyboard configuration carries the ID.
    #[must_use]
    pub fn install_for_view(
        inbound: &FlutterInboundMessenger,
        runtime: &Rc<RefCell<crate::Runtime>>,
        view_id: i64,
    ) -> Self {
        runtime
            .borrow_mut()
            .set_flutter_text_input_view_id(Some(view_id));
        Self::install(inbound, runtime)
    }

    /// The window's mounted handwriting targets, independent of keyboard focus.
    #[must_use]
    pub fn scribble_registry(&self) -> Rc<RefCell<FlutterScribbleRegistry>> {
        self.scribble.clone()
    }
}

#[derive(Debug, thiserror::Error)]
#[error("text-input channel is busy on this UI turn")]
struct FlutterTextInputBindingBusy;

fn method_result<T, E>(
    result: Result<Option<T>, E>,
    reply: impl FnOnce(T) -> Value,
) -> FlutterJsonMethodResult
where
    E: std::error::Error + 'static,
{
    match result {
        Ok(Some(value)) => FlutterJsonMethodResult::Success(reply(value)),
        Ok(None) => FlutterJsonMethodResult::NotImplemented,
        Err(error) => FlutterJsonMethodResult::Error(Box::new(error)),
    }
}

/// The opt-in Flutter delta channel for one attached text-input client.
/// Replace it when another client attaches, and discard it on detach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlutterDeltaTextInputConnection {
    client: TextInputClientId,
}

#[derive(Debug, thiserror::Error)]
pub enum FlutterDeltaTextInputError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("expected a client ID and a deltas array")]
    InvalidArguments,
    #[error("delta {index}: {source}")]
    InvalidDelta {
        index: usize,
        #[source]
        source: FlutterTextDeltaError,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum FlutterTextInputSelectorError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("expected a client ID and an array of selector names")]
    InvalidArguments,
    #[error("selector {index} is not a string")]
    InvalidSelector { index: usize },
}

#[derive(Debug, thiserror::Error)]
pub enum FlutterKeyboardContentError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("expected a client ID and keyboard content metadata")]
    InvalidArguments,
    #[error(transparent)]
    Content(#[from] incular_platform::KeyboardInsertedContentError),
}

#[derive(Debug, thiserror::Error)]
pub enum FlutterTextInputFloatingCursorError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("expected a client ID, floating cursor state and position")]
    InvalidArguments,
    #[error(transparent)]
    Position(#[from] incular_platform::FlutterFloatingCursorPointError),
}

#[derive(Debug, thiserror::Error)]
enum FlutterHandwritingPlaceholderError {
    #[error("expected a client ID and, for insertion, two finite dimensions")]
    InvalidArguments,
}

fn sender_matches(sender: &Value, client: TextInputClientId) -> Option<bool> {
    if let Some(id) = sender.as_u64() {
        Some(id == client.get())
    } else {
        // Flutter's -1 cross-client override exists only in debug tests.
        sender.as_i64().map(|id| cfg!(debug_assertions) && id == -1)
    }
}

impl FlutterDeltaTextInputConnection {
    pub const CHANNEL: &str = "flutter/textinput";
    const UPDATE: &str = "TextInputClient.updateEditingStateWithDeltas";

    #[must_use]
    pub const fn new(client: TextInputClientId) -> Self {
        Self { client }
    }

    /// Encodes a Flutter `TextInput.setClient` call, retaining the
    /// embedder's input configuration and enabling granular updates.
    pub fn encode_set_client(
        self,
        mut configuration: Map<String, Value>,
    ) -> Result<Vec<u8>, JsonMethodCodecError> {
        configuration.insert("enableDeltaModel".into(), Value::Bool(true));
        JsonMethodCodec::encode_method_call(&MethodCall {
            method: "TextInput.setClient".into(),
            arguments: json!([self.client.get(), configuration]),
        })
    }

    /// Sends the typed Flutter configuration, opting this client into deltas.
    pub fn encode_set_client_with_config(
        self,
        configuration: &FlutterTextInputConfiguration,
    ) -> Result<Vec<u8>, JsonMethodCodecError> {
        self.encode_set_client(configuration.to_json())
    }

    /// Delivers a fully decoded batch to the attached client. Other methods
    /// and updates from a previously attached client return `Ok(false)`
    /// without inspecting or applying their delta arrays.
    ///
    /// # Errors
    /// Malformed messages or any malformed delta in the batch are returned
    /// without invoking the client. Errors omit the user's editing text.
    pub fn handle_delta_call(
        self,
        data: &[u8],
        on_deltas: impl FnOnce(Vec<FlutterTextEditingDelta>),
    ) -> Result<bool, FlutterDeltaTextInputError> {
        use FlutterDeltaTextInputError::{InvalidArguments, InvalidDelta};
        let call = JsonMethodCodec::decode_method_call(data)?;
        if call.method != Self::UPDATE {
            return Ok(false);
        }
        let args = call.arguments.as_array().ok_or(InvalidArguments)?;
        let sender = args.first().ok_or(InvalidArguments)?;
        if !sender_matches(sender, self.client).ok_or(InvalidArguments)? {
            return Ok(false);
        }
        let encoded = args
            .get(1)
            .and_then(|arg| arg.get("deltas"))
            .and_then(Value::as_array)
            .ok_or(InvalidArguments)?;
        let deltas = encoded
            .iter()
            .enumerate()
            .map(|(index, encoded)| {
                FlutterTextEditingDelta::from_json(encoded)
                    .map_err(|source| InvalidDelta { index, source })
            })
            .collect::<Result<Vec<_>, _>>()?;
        on_deltas(deltas);
        Ok(true)
    }
}

/// Malformed input lifecycle message on the optional Flutter channel.
#[derive(Debug, thiserror::Error)]
pub enum FlutterTextInputLifecycleError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("expected a text input connection ID")]
    InvalidClientId,
    #[error("expected a valid UTF-16 autocorrection prompt range")]
    InvalidPromptRange,
}

/// A full editing-state message could not be routed or decoded.
/// Diagnostics include offsets and lengths, never the editing text.
#[derive(Debug, thiserror::Error)]
pub enum FlutterTextInputEditingError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("expected a client ID and an editing-state object")]
    InvalidArguments,
    #[error("invalid Flutter editing-state field {0}")]
    InvalidField(&'static str),
    #[error(
        "Invalid {range} range: Range {edge} {offset} is out of text of length {length} (range.{edge} >= 0 && range.{edge} <= text.length)"
    )]
    OutOfRange {
        range: &'static str,
        edge: &'static str,
        offset: i64,
        length: usize,
    },
    #[error("invalid UTF-16 {range} range: offset {offset} splits a character")]
    SplitScalar { range: &'static str, offset: i64 },
    #[error("invalid UTF-16 composing range: start {start} is after end {end}")]
    ReversedComposition { start: i64, end: i64 },
}

/// Malformed application-private command on the optional Flutter channel.
#[derive(Debug, thiserror::Error)]
pub enum FlutterTextInputPrivateCommandError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error("expected a client ID and a private-command object")]
    InvalidArguments,
    #[error("expected a string private-command action")]
    InvalidAction,
    #[error("expected private-command data to be an object or null")]
    InvalidData,
}

fn editing_endpoint(
    text: &str,
    offset: i64,
    range: &'static str,
    edge: &'static str,
) -> Result<usize, FlutterTextInputEditingError> {
    use FlutterTextInputEditingError::{OutOfRange, SplitScalar};
    let requested = usize::try_from(offset).ok();
    let mut units = 0;
    for (bytes, scalar) in text.char_indices() {
        if requested == Some(units) {
            return Ok(bytes);
        }
        if requested.is_some_and(|requested| requested < units) {
            return Err(SplitScalar { range, offset });
        }
        units += scalar.len_utf16();
    }
    match requested {
        Some(requested) if requested == units => Ok(text.len()),
        Some(requested) if requested < units => Err(SplitScalar { range, offset }),
        _ => Err(OutOfRange {
            range,
            edge,
            offset,
            length: units,
        }),
    }
}

pub(crate) struct FlutterFullEditingMetadata {
    pub(crate) affinity: TextAffinity,
    pub(crate) directional: bool,
    pub(crate) raw_utf16_selection: Option<(usize, usize)>,
    pub(crate) unset_selection: bool,
}

fn decode_full_editing_state(
    data: &Value,
) -> Result<(TextInputState, FlutterFullEditingMetadata), FlutterTextInputEditingError> {
    use FlutterTextInputEditingError::{InvalidArguments, InvalidField};
    let fields = data.as_object().ok_or(InvalidArguments)?;
    let text = fields
        .get("text")
        .and_then(Value::as_str)
        .ok_or(InvalidField("text"))?;
    let read_offset = |field| match fields.get(field) {
        None | Some(Value::Null) => Ok(-1),
        Some(value) => value.as_i64().ok_or(InvalidField(field)),
    };
    let affinity = match fields.get("selectionAffinity") {
        None | Some(Value::Null) => TextAffinity::Downstream,
        Some(Value::String(name)) if name == "TextAffinity.upstream" => TextAffinity::Upstream,
        Some(Value::String(_)) => TextAffinity::Downstream,
        _ => return Err(InvalidField("selectionAffinity")),
    };
    let directional = match fields.get("selectionIsDirectional") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        _ => return Err(InvalidField("selectionIsDirectional")),
    };
    let (selection, metadata) = prepare_selection(
        text,
        FlutterTextSelection {
            base_offset: read_offset("selectionBase")?,
            extent_offset: read_offset("selectionExtent")?,
            affinity,
            is_directional: directional,
        },
    )?;
    let composing = prepare_composition(
        text,
        read_offset("composingBase")?,
        read_offset("composingExtent")?,
    )?;
    Ok((
        TextInputState {
            text: text.to_owned(),
            selection_start: selection.base,
            selection_end: selection.extent,
            composing: composing.map(|range| (range.start, range.end)),
        },
        metadata,
    ))
}

fn prepare_selection(
    text: &str,
    selection: FlutterTextSelection,
) -> Result<(TextSelection, FlutterFullEditingMetadata), FlutterTextInputEditingError> {
    let FlutterTextSelection {
        base_offset: base,
        extent_offset: extent,
        affinity,
        is_directional,
    } = selection;
    let mut raw_utf16_selection = None;
    let selection = if (base, extent) == (-1, -1) {
        // A mounted native editor represents absent selection as an
        // unselected caret at the end, never as an invalid byte index.
        TextSelection::collapsed(text.len())
    } else if let (Ok(base), Ok(extent)) = (usize::try_from(base), usize::try_from(extent))
        && let Some((selection, split)) = project_flutter_selection(text, base, extent, affinity)
    {
        raw_utf16_selection = split.then_some((base, extent));
        selection
    } else {
        let length = text.encode_utf16().count();
        let start = base.min(extent);
        let (edge, offset) = if usize::try_from(start).is_ok_and(|start| start <= length) {
            ("end", base.max(extent))
        } else {
            ("start", start)
        };
        return Err(FlutterTextInputEditingError::OutOfRange {
            range: "selection",
            edge,
            offset,
            length,
        });
    };
    Ok((
        selection,
        FlutterFullEditingMetadata {
            affinity,
            directional: is_directional,
            raw_utf16_selection,
            unset_selection: (base, extent) == (-1, -1),
        },
    ))
}

fn prepare_composition(
    text: &str,
    start: i64,
    end: i64,
) -> Result<Option<TextRange>, FlutterTextInputEditingError> {
    if (start, end) == (-1, -1) {
        return Ok(None);
    }
    if start > end {
        return Err(FlutterTextInputEditingError::ReversedComposition { start, end });
    }
    Ok(Some(TextRange::new(
        editing_endpoint(text, start, "composing", "start")?,
        editing_endpoint(text, end, "composing", "end")?,
    )))
}

impl crate::Runtime {
    /// Applies a user edit with Flutter's signed UTF-16 selection offsets.
    ///
    /// This is a local editor action (not an input-method message), so the
    /// final value is published to the attached host. Split selection
    /// endpoints are preserved separately from scalar-safe native geometry.
    pub fn user_update_editable_flutter_value(
        &mut self,
        target: incular_widgets::internal::ElementId,
        value: FlutterTextEditingValue,
        cause: SelectionChangedCause,
    ) -> Result<bool, FlutterTextInputEditingError> {
        let (selection, metadata) = prepare_selection(&value.text, value.selection)?;
        let composing = if let Some(range) = value.composing {
            let units = |index| {
                i64::try_from(index)
                    .map_err(|_| FlutterTextInputEditingError::InvalidField("composing"))
            };
            prepare_composition(&value.text, units(range.start)?, units(range.end)?)?
        } else {
            None
        };
        Ok(self.user_update_editable_value_with_metadata(
            target,
            TextEditingValue {
                text: value.text,
                selection,
                composing,
            },
            cause,
            Some(metadata),
        ))
    }

    /// Associates this runtime's optional Flutter protocol with the host's
    /// view ID. A live editor reissues its configuration on the next frame
    /// without changing focus, selection, or keyboard visibility.
    pub fn set_flutter_text_input_view_id(&mut self, view_id: Option<i64>) {
        if self.flutter_text_input_view_id != view_id {
            self.flutter_text_input_view_id = view_id;
            self.request_frame();
        }
    }

    /// The mounted client's Flutter configuration. A native window slot is
    /// never used as a substitute for a view ID that the embedder did not set.
    #[must_use]
    pub fn flutter_text_input_configuration(
        &self,
    ) -> Option<(TextInputClientId, FlutterTextInputConfiguration)> {
        let client = self.active_flutter_text_input_client()?;
        let editor = self
            .text_input_configuration
            .as_ref()
            .filter(|editor| editor.client == client)?;
        Some((
            client,
            FlutterTextInputConfiguration::from_native_editor(
                editor,
                self.flutter_text_input_view_id,
            ),
        ))
    }

    /// Publishes the mounted editor's configuration to a host that already
    /// attached its client. Supply the same host overrides used on attachment,
    /// such as the delta model or scoped autofill configuration.
    pub fn publish_flutter_text_input_configuration(
        &self,
        controls: &mut incular_platform::FlutterTextInputControls,
        apply_host_options: impl FnOnce(&mut FlutterTextInputConfiguration),
    ) -> Result<bool, incular_platform::FlutterTextInputControlsError> {
        let Some((client, mut configuration)) = self.flutter_text_input_configuration() else {
            return Ok(false);
        };
        if !controls.is_attached(client) {
            return Ok(false);
        }
        apply_host_options(&mut configuration);
        controls.publish_configuration(client, configuration)
    }

    /// Sends resolved style to an attached Flutter text input control after
    /// layout. A host can call this on each frame, including when only a
    /// MediaQuery preference changed; identical snapshots do not resend.
    pub fn publish_flutter_text_input_style(
        &self,
        controls: &mut incular_platform::FlutterTextInputControls,
    ) -> Result<bool, incular_platform::FlutterTextInputControlsError> {
        let Some(client) = self.active_flutter_editable_client() else {
            return Ok(false);
        };
        if !controls.is_attached(client) {
            return Ok(false);
        }
        let Some(style) = self
            .focused_element()
            .and_then(|id| self.tree.flutter_text_field_style(id))
        else {
            return Ok(false);
        };
        controls.publish_style(client, style)
    }

    fn handle_flutter_text_input_method(
        &mut self,
        call: &MethodCall<Value>,
        scribble: &mut FlutterScribbleRegistry,
    ) -> FlutterJsonMethodResult {
        use FlutterJsonMethodResult::{NotImplemented, Success};
        match scribble.handle_method_with_mounted_targets(call, Some(self)) {
            Ok(None) => {}
            result => return method_result(result, std::convert::identity),
        }
        self.adopt_external_focus_change();
        if call.method == "TextInputClient.onFocusReceived" {
            return method_result(
                self.handle_flutter_text_input_lifecycle_method(call),
                Value::Bool,
            );
        }
        let accepts_read_only = matches!(
            call.method.as_str(),
            "TextInputClient.performSelectors"
                | "TextInputClient.requestExistingInputState"
                | "TextInputClient.onConnectionClosed"
        ) || (self.browser_text_input
            && call.method == "TextInputClient.updateEditingState");
        let active = if accepts_read_only {
            self.active_flutter_text_input_client()
        } else {
            self.active_flutter_editable_client()
        };
        if active.is_none() {
            // The installed channel acknowledges delivery even before an
            // editor attaches. Encoded Success(null) is not a missing plugin.
            return Success(Value::Null);
        }
        let unit = |_| Value::Null;
        match call.method.as_str() {
            "TextInputClient.requestExistingInputState" => {
                self.handle_platform_event(PlatformEvent::RequestExistingTextInputState);
                Success(Value::Null)
            }
            "TextInputClient.updateEditingState" => method_result(
                self.handle_flutter_text_input_editing_method(call, scribble.in_progress()),
                unit,
            ),
            "TextInputClient.performPrivateCommand" => method_result(
                self.handle_flutter_text_input_private_command_method(call),
                unit,
            ),
            "TextInputClient.showAutocorrectionPromptRect" => {
                method_result(self.handle_flutter_autocorrection_prompt_method(call), unit)
            }
            "TextInputClient.showToolbar" => {
                method_result(self.handle_flutter_text_toolbar_method(call), unit)
            }
            "TextInputClient.updateFloatingCursor" => {
                method_result(self.handle_flutter_floating_cursor_method(call), unit)
            }
            "TextInputClient.insertTextPlaceholder" | "TextInputClient.removeTextPlaceholder" => {
                method_result(
                    self.handle_flutter_handwriting_placeholder_method(call),
                    unit,
                )
            }
            "TextInputClient.performAction" => {
                method_result(self.handle_flutter_keyboard_content_method(call), unit)
            }
            "TextInputClient.performSelectors" => {
                method_result(self.handle_flutter_text_input_selectors_method(call), unit)
            }
            "TextInputClient.onConnectionClosed" => {
                method_result(self.handle_flutter_text_input_lifecycle_method(call), unit)
            }
            _ => NotImplemented,
        }
    }

    /// Applies a validated Flutter `TextInputClient.updateEditingState`
    /// message to the current attachment. Browser read-only clients can
    /// update the selection only. Wrong client IDs
    /// return `Some(false)`; unrelated methods return `None`.
    ///
    /// # Errors
    /// A malformed active message or an unrepresentable range leaves the
    /// controller, composition, and outgoing state unchanged.
    pub fn handle_flutter_text_input_editing_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputEditingError> {
        self.handle_flutter_text_input_editing_method(
            &JsonMethodCodec::decode_method_call(data)?,
            false,
        )
    }

    fn handle_flutter_text_input_editing_method(
        &mut self,
        call: &MethodCall<Value>,
        scribble_in_progress: bool,
    ) -> Result<Option<bool>, FlutterTextInputEditingError> {
        use FlutterTextInputEditingError::InvalidArguments;
        if call.method != "TextInputClient.updateEditingState" {
            return Ok(None);
        }
        let active = if self.browser_text_input {
            self.active_flutter_text_input_client()
        } else {
            self.active_flutter_editable_client()
        };
        let Some(active) = active else {
            return Ok(Some(false));
        };
        let args = call.arguments.as_array().ok_or(InvalidArguments)?;
        let sender = args.first().ok_or(InvalidArguments)?;
        if !sender_matches(sender, active).ok_or(InvalidArguments)? {
            return Ok(Some(false));
        }
        let (state, metadata) = decode_full_editing_state(args.get(1).ok_or(InvalidArguments)?)?;
        self.handle_text_editing_state_with_metadata(state, Some(metadata), scribble_in_progress);
        Ok(Some(true))
    }

    /// Delivers `TextInputClient.performPrivateCommand` to the current editor.
    /// Returns `Some(true)` for a valid active message (even without an app
    /// listener), `Some(false)` for a retired client, and `None` for another method.
    ///
    /// # Errors
    /// Invalid messages for the active attachment leave the editor untouched.
    pub fn handle_flutter_text_input_private_command_call(
        &self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputPrivateCommandError> {
        self.handle_flutter_text_input_private_command_method(&JsonMethodCodec::decode_method_call(
            data,
        )?)
    }

    fn handle_flutter_text_input_private_command_method(
        &self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterTextInputPrivateCommandError> {
        use FlutterTextInputPrivateCommandError::{InvalidAction, InvalidArguments, InvalidData};
        if call.method != "TextInputClient.performPrivateCommand" {
            return Ok(None);
        }
        let Some(active) = self.active_flutter_editable_client() else {
            return Ok(Some(false));
        };
        let args = call.arguments.as_array().ok_or(InvalidArguments)?;
        let sender = args.first().ok_or(InvalidArguments)?;
        if !sender_matches(sender, active).ok_or(InvalidArguments)? {
            return Ok(Some(false));
        }
        let command = args
            .get(1)
            .and_then(Value::as_object)
            .ok_or(InvalidArguments)?;
        let action = command
            .get("action")
            .and_then(Value::as_str)
            .ok_or(InvalidAction)?;
        let empty = Map::new();
        let data = match command.get("data") {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(data)) => data,
            _ => return Err(InvalidData),
        };
        self.dispatch_flutter_app_private_command(action, data);
        Ok(Some(true))
    }

    /// Shows the active editor's autocorrection prompt range without
    /// changing its selection or editing value.
    pub fn handle_flutter_autocorrection_prompt_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputLifecycleError> {
        self.handle_flutter_autocorrection_prompt_method(&JsonMethodCodec::decode_method_call(
            data,
        )?)
    }

    fn handle_flutter_autocorrection_prompt_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterTextInputLifecycleError> {
        if call.method != "TextInputClient.showAutocorrectionPromptRect" {
            return Ok(None);
        }
        self.adopt_external_focus_change();
        let Some(active) = self.active_flutter_editable_client() else {
            return Ok(Some(false));
        };
        let args = call
            .arguments
            .as_array()
            .ok_or(FlutterTextInputLifecycleError::InvalidClientId)?;
        let sender = args
            .first()
            .ok_or(FlutterTextInputLifecycleError::InvalidClientId)?;
        if !sender_matches(sender, active).ok_or(FlutterTextInputLifecycleError::InvalidClientId)? {
            return Ok(Some(false));
        }
        let endpoint = |index| {
            args.get(index)
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or(FlutterTextInputLifecycleError::InvalidPromptRange)
        };
        let (start, end) = (endpoint(1)?, endpoint(2)?);
        let field = self.focused_element().expect("validated active attachment");
        if !self.tree.set_autocorrection_prompt(field, start, end) {
            return Err(FlutterTextInputLifecycleError::InvalidPromptRange);
        }
        self.request_frame();
        Ok(Some(true))
    }

    /// Requests the active native editor toolbar. Returns false for a
    /// stale sender or a toolbar that was already visible.
    pub fn handle_flutter_text_toolbar_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputLifecycleError> {
        self.handle_flutter_text_toolbar_method(&JsonMethodCodec::decode_method_call(data)?)
    }

    fn handle_flutter_text_toolbar_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterTextInputLifecycleError> {
        if call.method != "TextInputClient.showToolbar" {
            return Ok(None);
        }
        self.adopt_external_focus_change();
        let Some(active) = self.active_flutter_editable_client() else {
            return Ok(Some(false));
        };
        let sender = call
            .arguments
            .as_array()
            .and_then(|args| args.first())
            .ok_or(FlutterTextInputLifecycleError::InvalidClientId)?;
        if !sender_matches(sender, active).ok_or(FlutterTextInputLifecycleError::InvalidClientId)? {
            return Ok(Some(false));
        }
        Ok(Some(self.show_flutter_editor_toolbar()))
    }

    fn handle_flutter_handwriting_placeholder_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterHandwritingPlaceholderError> {
        use FlutterHandwritingPlaceholderError::InvalidArguments;
        let Some(active) = self.active_flutter_editable_client() else {
            return Ok(Some(false));
        };
        let args = call.arguments.as_array().ok_or(InvalidArguments)?;
        let sender = args.first().ok_or(InvalidArguments)?;
        if !sender_matches(sender, active).ok_or(InvalidArguments)? {
            return Ok(Some(false));
        }
        let insert = call.method == "TextInputClient.insertTextPlaceholder";
        if insert
            && ![1, 2].into_iter().all(|index| {
                args.get(index)
                    .and_then(Value::as_f64)
                    .is_some_and(f64::is_finite)
            })
        {
            return Err(InvalidArguments);
        }
        let changed = self.supports_native_handwriting_placeholder()
            && self.focused_element().is_some_and(|field| {
                self.tree
                    .set_editable_handwriting_placeholder(field, insert)
            });
        if changed {
            self.request_frame();
        }
        Ok(Some(changed))
    }

    /// Receives Flutter's keyboard floating-cursor gesture for the current
    /// attachment. Updates without a start are valid wire messages and do
    /// not implicitly start a gesture.
    pub fn handle_flutter_floating_cursor_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputFloatingCursorError> {
        self.handle_flutter_floating_cursor_method(&JsonMethodCodec::decode_method_call(data)?)
    }

    fn handle_flutter_floating_cursor_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterTextInputFloatingCursorError> {
        use FlutterTextInputFloatingCursorError::InvalidArguments;
        if call.method != "TextInputClient.updateFloatingCursor" {
            return Ok(None);
        }
        self.adopt_external_focus_change();
        let Some(active) = self.active_flutter_editable_client() else {
            return Ok(Some(false));
        };
        let args = call.arguments.as_array().ok_or(InvalidArguments)?;
        let sender = args.first().ok_or(InvalidArguments)?;
        if !sender_matches(sender, active).ok_or(InvalidArguments)? {
            return Ok(Some(false));
        }
        let state = args
            .get(1)
            .and_then(Value::as_str)
            .ok_or(InvalidArguments)?;
        let position = args.get(2).ok_or(InvalidArguments)?;
        let point =
            incular_platform::FlutterFloatingCursorPoint::from_flutter_json(state, position)?;
        self.dispatch_flutter_floating_cursor(active, point);
        Ok(Some(true))
    }

    /// Delivers a rich keyboard insertion to the active editor. The data
    /// and URI are passed to the application rather than inserted as text
    /// or read from the filesystem by the runtime.
    pub fn handle_flutter_keyboard_content_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterKeyboardContentError> {
        self.handle_flutter_keyboard_content_method(&JsonMethodCodec::decode_method_call(data)?)
    }

    fn handle_flutter_keyboard_content_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterKeyboardContentError> {
        use FlutterKeyboardContentError::InvalidArguments;
        if call.method != "TextInputClient.performAction" {
            return Ok(None);
        }
        let args = call.arguments.as_array().ok_or(InvalidArguments)?;
        if args.get(1).and_then(Value::as_str) != Some("TextInputAction.commitContent") {
            return Ok(None);
        }
        self.adopt_external_focus_change();
        let Some(active) = self.active_flutter_editable_client() else {
            return Ok(Some(false));
        };
        let sender = args.first().ok_or(InvalidArguments)?;
        if !sender_matches(sender, active).ok_or(InvalidArguments)? {
            return Ok(Some(false));
        }
        let data = args.get(2).ok_or(InvalidArguments)?;
        let content = incular_platform::KeyboardInsertedContent::from_flutter_json(data)?;
        Ok(Some(self.dispatch_flutter_keyboard_content(content)))
    }

    /// Handles a Flutter TextInputClient.performSelectors message.
    /// Validate the complete array before editing so a malformed suffix
    /// cannot partially apply earlier selectors.
    pub fn handle_flutter_text_input_selectors_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputSelectorError> {
        self.handle_flutter_text_input_selectors_method(&JsonMethodCodec::decode_method_call(data)?)
    }

    fn handle_flutter_text_input_selectors_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterTextInputSelectorError> {
        use FlutterTextInputSelectorError::{InvalidArguments, InvalidSelector};
        if call.method != "TextInputClient.performSelectors" {
            return Ok(None);
        }
        self.adopt_external_focus_change();
        let Some(active) = self.active_flutter_text_input_client() else {
            return Ok(Some(false));
        };
        let args = call.arguments.as_array().ok_or(InvalidArguments)?;
        let sender = args.first().ok_or(InvalidArguments)?;
        if !sender_matches(sender, active).ok_or(InvalidArguments)? {
            return Ok(Some(false));
        }
        let selectors = args
            .get(1)
            .and_then(Value::as_array)
            .ok_or(InvalidArguments)?;
        for (index, value) in selectors.iter().enumerate() {
            if !value.is_string() {
                return Err(InvalidSelector { index });
            }
        }
        for selector in selectors.iter().filter_map(Value::as_str) {
            if self.active_flutter_text_input_client() != Some(active) {
                break;
            }
            self.dispatch_flutter_text_selector(selector);
        }
        Ok(Some(true))
    }

    /// Handles Flutter's text-input close and focus-received messages.
    /// Returns the accepted/rejected result, or `None` for another method.
    /// IDs are scoped to this window and refer to a specific attachment.
    pub fn handle_flutter_text_input_lifecycle_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputLifecycleError> {
        self.handle_flutter_text_input_lifecycle_method(&JsonMethodCodec::decode_method_call(data)?)
    }

    fn handle_flutter_text_input_lifecycle_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterTextInputLifecycleError> {
        let receive_focus = match call.method.as_str() {
            "TextInputClient.onConnectionClosed" => false,
            "TextInputClient.onFocusReceived" => true,
            _ => return Ok(None),
        };
        let id = call
            .arguments
            .as_array()
            .and_then(|args| args.first())
            .ok_or(FlutterTextInputLifecycleError::InvalidClientId)?;
        let Some(client) = id.as_u64().map(TextInputClientId::new) else {
            // Ignore negative test sentinels rather than overriding the
            // identity check of a production input attachment.
            return if id.as_i64().is_some_and(|id| id < 0) {
                Ok(Some(false))
            } else {
                Err(FlutterTextInputLifecycleError::InvalidClientId)
            };
        };
        Ok(Some(if receive_focus {
            self.text_input_focus_received(client)
        } else {
            self.text_input_connection_closed(client)
        }))
    }
}
