//! The Flutter text-input attachment and custom-control forwarding protocol.

use std::{cell::Cell, rc::Rc};

use incular_config::TextDirection;
use incular_core::{Rect, Size};
use serde_json::{Value, json};

use crate::{
    FlutterJsonMethodChannel, FlutterPlatformChannelError, FlutterPlatformMessenger,
    FlutterTextInputConfiguration, FlutterTextInputStyle, InvalidFlutterTextInputStyleNumber,
    TextInputClientId, TextInputType,
    autofill::{AutofillEditingValue, AutofillMessageError},
    message_codecs::{JsonMethodCodec, JsonMethodCodecError, MethodCall},
};

type ControlCallback = dyn Fn(&FlutterTextInputControlUpdate);
type ClientCallback = dyn Fn(FlutterTextInputClientEvent) -> bool;

/// Which keyboard UI is current. The platform transport remains attached
/// even when a custom visual control is used or hidden.
#[derive(Clone)]
pub enum FlutterTextInputControl {
    Platform,
    Hidden,
    Custom(Rc<ControlCallback>),
}

impl FlutterTextInputControl {
    pub fn custom(callback: impl Fn(&FlutterTextInputControlUpdate) + 'static) -> Self {
        Self::Custom(Rc::new(callback))
    }
}

impl PartialEq for FlutterTextInputControl {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Platform, Self::Platform) | (Self::Hidden, Self::Hidden) => true,
            (Self::Custom(left), Self::Custom(right)) => Rc::ptr_eq(left, right),
            _ => false,
        }
    }
}

#[derive(Clone)]
pub enum FlutterTextInputClientEvent {
    ControlChanged {
        old: FlutterTextInputControl,
        new: FlutterTextInputControl,
    },
    EditingValue(AutofillEditingValue),
    /// The host closed the connection. The client decides whether to acknowledge it.
    ConnectionClosed,
    /// The host requests focus from the most recently attached client.
    FocusReceived,
    PerformSelector(String),
    ShowAutocorrectionPromptRect {
        start: i64,
        end: i64,
    },
    ShowToolbar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlutterSelectionRect {
    pub position: usize,
    pub bounds: Rect,
    pub direction: TextDirection,
}

#[derive(Clone, Debug)]
pub enum FlutterTextInputControlUpdate {
    Attach {
        client: TextInputClientId,
        configuration: FlutterTextInputConfiguration,
    },
    Detach(TextInputClientId),
    Configuration(FlutterTextInputConfiguration),
    EditingState(AutofillEditingValue),
    Show,
    Hide,
    CaretRect(Rect),
    ComposingRect(Rect),
    EditableSizeAndTransform {
        size: Size,
        transform: [f64; 16],
    },
    SelectionRects(Vec<FlutterSelectionRect>),
    Style(FlutterTextInputStyle),
    RequestAutofill,
    FinishAutofillContext {
        should_save: bool,
    },
}

/// The corresponding outbound Flutter wire operation.
#[derive(Clone, Debug, PartialEq)]
pub struct FlutterTextInputWireCall {
    pub method: &'static str,
    pub arguments: Value,
}

impl FlutterTextInputWireCall {
    /// Starts the host's camera text capture for the attached input client.
    #[must_use]
    pub const fn start_live_text_input() -> Self {
        Self {
            method: "TextInput.startLiveTextInput",
            arguments: Value::Null,
        }
    }

    pub async fn send<M: FlutterPlatformMessenger>(
        &self,
        messenger: &mut M,
    ) -> Result<(), FlutterPlatformChannelError<M::Error>> {
        FlutterJsonMethodChannel::new("flutter/textinput")
            .invoke(messenger, self.method, self.arguments.clone())
            .await?;
        Ok(())
    }

    /// Reports an outbound failure once with the Flutter operation context.
    /// The original platform exception remains the error's typed source.
    pub async fn send_reporting<M: FlutterPlatformMessenger>(
        &self,
        messenger: &mut M,
        report: impl FnOnce(FlutterTextInputWireError<M::Error>),
    ) {
        if let Err(error) = self.send(messenger).await {
            report(FlutterTextInputWireError {
                context: self.error_context(),
                error,
            });
        }
    }

    fn error_context(&self) -> &'static str {
        match self.method {
            "TextInput.setClient" => "while attaching the text input client",
            "TextInput.clearClient" => "while detaching the text input client",
            "TextInput.updateConfig" => "while updating text input configuration",
            "TextInput.setEditingState" => "while setting text input editing state",
            "TextInput.show" => "while showing the text input client",
            "TextInput.hide" => "while hiding the text input client",
            "TextInput.setEditableSizeAndTransform" => {
                "while setting text input size and transform"
            }
            "TextInput.setMarkedTextRect" => "while setting text input composing rect",
            "TextInput.setCaretRect" => "while setting text input caret rect",
            "TextInput.setSelectionRects" => "while setting text input selection rects",
            "TextInput.setStyle" => "while updating text input style",
            "TextInput.requestAutofill" => "while requesting autofill",
            "TextInput.finishAutofillContext" => "while finishing autofill context",
            _ => "while sending a text input request",
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{context}: {error}")]
pub struct FlutterTextInputWireError<E> {
    pub context: &'static str,
    #[source]
    pub error: FlutterPlatformChannelError<E>,
}

#[derive(Debug, thiserror::Error)]
pub enum FlutterTextInputControlsError {
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
    #[error(transparent)]
    EditingValue(#[from] AutofillMessageError),
    #[error(transparent)]
    Style(#[from] InvalidFlutterTextInputStyleNumber),
    #[error("expected a client ID and a text editing object")]
    InvalidEditingMessage,
    #[error("expected a client ID for the text input lifecycle request")]
    InvalidLifecycleMessage,
    #[error("invalid arguments for {method}")]
    InvalidClientCommand { method: String },
    #[error("attach and detach must go through the attachment operations")]
    InvalidUpdate,
    #[error("text input geometry must be finite")]
    InvalidGeometry,
}

struct Attachment {
    id: TextInputClientId,
    client: Rc<ClientCallback>,
    initial_configuration: FlutterTextInputConfiguration,
    updated_configuration: Option<FlutterTextInputConfiguration>,
    geometry: GeometryCache,
    editing: Option<AutofillEditingValue>,
    editing_value_provider: Option<Box<dyn Fn() -> Option<AutofillEditingValue>>>,
    editing_batch_depth: Option<Rc<Cell<usize>>>,
    style: Option<FlutterTextInputStyle>,
    shown: bool,
}

struct EditingBatch(Rc<Cell<usize>>);

impl Drop for EditingBatch {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

#[derive(Default)]
struct GeometryCache {
    caret: Option<Rect>,
    composing: Option<Rect>,
    size_transform: Option<(Size, [f64; 16])>,
    selection: Option<Vec<FlutterSelectionRect>>,
}

impl GeometryCache {
    fn needs_dispatch(&self, update: &FlutterTextInputControlUpdate) -> bool {
        use FlutterTextInputControlUpdate::*;
        match update {
            CaretRect(rect) => self.caret.as_ref() != Some(rect),
            ComposingRect(rect) => self.composing.as_ref() != Some(rect),
            EditableSizeAndTransform { size, transform } => {
                self.size_transform.as_ref() != Some(&(*size, *transform))
            }
            SelectionRects(rects) => self.selection.as_ref() != Some(rects),
            _ => true,
        }
    }

    fn record(&mut self, update: &FlutterTextInputControlUpdate) {
        use FlutterTextInputControlUpdate::*;
        match update {
            CaretRect(rect) => self.caret = Some(*rect),
            ComposingRect(rect) => self.composing = Some(*rect),
            EditableSizeAndTransform { size, transform } => {
                self.size_transform = Some((*size, *transform));
            }
            SelectionRects(rects) => self.selection = Some(rects.clone()),
            _ => {}
        }
    }
}

/// One host's optional Flutter-compatible text input connection manager.
pub struct FlutterTextInputControls {
    current: FlutterTextInputControl,
    attached: Option<Attachment>,
    last_client: Option<(TextInputClientId, Rc<ClientCallback>)>,
    next_client: u64,
    hide_pending: bool,
    web_protocol: bool,
    messages: Vec<FlutterTextInputWireCall>,
}

impl FlutterTextInputControls {
    /// Set web_protocol for the browser's custom-keyboard multiline field.
    #[must_use]
    pub fn new(web_protocol: bool) -> Self {
        Self {
            current: FlutterTextInputControl::Platform,
            attached: None,
            last_client: None,
            next_client: 1,
            hide_pending: false,
            web_protocol,
            messages: Vec::new(),
        }
    }

    /// Whether text editing is forwarded to the browser's input plugin.
    #[must_use]
    pub const fn is_web_protocol(&self) -> bool {
        self.web_protocol
    }

    pub fn set_input_control(&mut self, new: FlutterTextInputControl) {
        if self.current == new {
            return;
        }
        let old = std::mem::replace(&mut self.current, new.clone());
        if let Some(attachment) = &mut self.attached {
            // A new control has not observed the last published style.
            attachment.style = None;
            (attachment.client)(FlutterTextInputClientEvent::ControlChanged { old, new });
        }
    }

    pub fn attach(
        &mut self,
        configuration: FlutterTextInputConfiguration,
        client: impl Fn(FlutterTextInputClientEvent) + 'static,
    ) -> TextInputClientId {
        self.attach_with_focus_response(configuration, move |event| {
            client(event);
            false
        })
    }

    /// The callback's return value is used only for `FocusReceived` and is
    /// sent back to the host as the result of that focus request.
    pub fn attach_with_focus_response(
        &mut self,
        configuration: FlutterTextInputConfiguration,
        client: impl Fn(FlutterTextInputClientEvent) -> bool + 'static,
    ) -> TextInputClientId {
        let id = TextInputClientId::new(self.next_client);
        let bound = self.bind_client(id, configuration, Rc::new(client));
        assert!(bound, "text input client IDs exhausted");
        id
    }

    /// Attaches the client ID already assigned by the mounted editor's
    /// runtime. An older or already issued ID cannot replace the connection.
    pub fn attach_existing(
        &mut self,
        id: TextInputClientId,
        configuration: FlutterTextInputConfiguration,
        client: impl Fn(FlutterTextInputClientEvent) + 'static,
    ) -> bool {
        self.bind_client(
            id,
            configuration,
            Rc::new(move |event| {
                client(event);
                false
            }),
        )
    }

    fn bind_client(
        &mut self,
        id: TextInputClientId,
        configuration: FlutterTextInputConfiguration,
        client: Rc<ClientCallback>,
    ) -> bool {
        if id.get() < self.next_client {
            return false;
        }
        let Some(next) = id.get().checked_add(1) else {
            return false;
        };
        self.next_client = next;
        self.last_client = Some((id, client.clone()));
        self.attached = Some(Attachment {
            id,
            client,
            initial_configuration: configuration.clone(),
            updated_configuration: None,
            geometry: GeometryCache::default(),
            editing: None,
            editing_value_provider: None,
            editing_batch_depth: None,
            style: None,
            shown: false,
        });
        self.forward_attachment(id, configuration);
        true
    }

    pub fn close(&mut self, id: TextInputClientId) -> bool {
        if !self.is_attached(id) {
            return false;
        }
        self.forward(
            FlutterTextInputControlUpdate::Detach(id),
            ("TextInput.clearClient", Value::Null),
        );
        self.attached = None;
        self.hide_pending = true;
        true
    }

    /// Acknowledge a host closure without clearing or hiding the keyboard
    /// again. The last client can still receive a host focus request.
    pub fn connection_closed_received(&mut self, id: TextInputClientId) -> bool {
        if !self.is_attached(id) {
            return false;
        }
        self.attached = None;
        true
    }

    /// Call at the next host microtask. A newly attached field prevents a
    /// delayed hide from dismissing the next editor's keyboard.
    pub fn flush_pending_hide(&mut self) -> bool {
        if !std::mem::take(&mut self.hide_pending) || self.attached.is_some() {
            return false;
        }
        self.forward(
            FlutterTextInputControlUpdate::Hide,
            ("TextInput.hide", Value::Null),
        );
        true
    }

    pub fn update(
        &mut self,
        id: TextInputClientId,
        update: FlutterTextInputControlUpdate,
    ) -> Result<bool, FlutterTextInputControlsError> {
        let Some(attachment) = self.attached.as_ref().filter(|attached| attached.id == id) else {
            return Ok(false);
        };
        if !attachment.geometry.needs_dispatch(&update) {
            return Ok(false);
        }
        let (method, arguments) = self.encode(&update)?;
        let attachment = self.attached.as_mut().expect("validated attachment");
        attachment.geometry.record(&update);
        match &update {
            FlutterTextInputControlUpdate::Configuration(configuration) => {
                attachment.updated_configuration = Some(configuration.clone());
            }
            FlutterTextInputControlUpdate::EditingState(value) => {
                attachment.editing = Some(value.clone())
            }
            FlutterTextInputControlUpdate::Style(style) => attachment.style = Some(style.clone()),
            FlutterTextInputControlUpdate::Show => attachment.shown = true,
            _ => {}
        }
        self.forward(update, (method, arguments));
        Ok(true)
    }

    /// Refreshes the current connection's configuration without reattaching
    /// the client or showing the keyboard. Repeated configurations are silent.
    pub fn publish_configuration(
        &mut self,
        id: TextInputClientId,
        configuration: FlutterTextInputConfiguration,
    ) -> Result<bool, FlutterTextInputControlsError> {
        let Some(attachment) = self.attached.as_ref().filter(|attached| attached.id == id) else {
            return Ok(false);
        };
        if attachment
            .updated_configuration
            .as_ref()
            .unwrap_or(&attachment.initial_configuration)
            == &configuration
        {
            return Ok(false);
        }
        self.update(
            id,
            FlutterTextInputControlUpdate::Configuration(configuration),
        )
    }

    /// Supplies the client's live editing value when the host reconnects.
    /// Without a provider, the most recent editing snapshot is used. A
    /// provider that returns `None` deliberately suppresses state replay.
    pub fn set_editing_value_provider(
        &mut self,
        id: TextInputClientId,
        provider: impl Fn() -> Option<AutofillEditingValue> + 'static,
    ) -> bool {
        let Some(attached) = self.attached.as_mut().filter(|attached| attached.id == id) else {
            return false;
        };
        attached.editing_value_provider = Some(Box::new(provider));
        true
    }

    /// Publishes changed character bounds without copying a settled snapshot.
    pub fn publish_selection_rects(
        &mut self,
        id: TextInputClientId,
        rects: &[FlutterSelectionRect],
    ) -> Result<bool, FlutterTextInputControlsError> {
        let Some(attachment) = self
            .attached
            .as_ref()
            .filter(|attachment| attachment.id == id)
        else {
            return Ok(false);
        };
        if attachment.geometry.selection.as_deref() == Some(rects) {
            return Ok(false);
        }
        self.update(
            id,
            FlutterTextInputControlUpdate::SelectionRects(rects.to_vec()),
        )
    }

    /// Runs a scoped batch on this attachment. A batch suppresses ordinary
    /// state publication, not local edits, incoming packets, or geometry.
    /// The caller can publish the final editor value after the scope closes.
    /// There is no separate end operation that can underflow the batch.
    ///
    /// ```compile_fail,E0599
    /// use incular_platform::FlutterTextInputControls;
    /// let mut controls = FlutterTextInputControls::new(false);
    /// controls.end_batch_edit();
    /// ```
    pub fn with_editing_batch<T>(
        &mut self,
        id: TextInputClientId,
        edit: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let _batch = self
            .attached
            .as_mut()
            .filter(|attached| attached.id == id)
            .map(|attachment| {
                let depth = Rc::clone(
                    attachment
                        .editing_batch_depth
                        .get_or_insert_with(Rc::default),
                );
                depth.set(
                    depth
                        .get()
                        .checked_add(1)
                        .expect("text editing batch depth exhausted"),
                );
                EditingBatch(depth)
            });
        edit(self)
    }

    #[must_use]
    pub fn is_editing_batched(&self, id: TextInputClientId) -> bool {
        self.attached.as_ref().is_some_and(|attachment| {
            attachment.id == id
                && attachment
                    .editing_batch_depth
                    .as_ref()
                    .is_some_and(|depth| depth.get() != 0)
        })
    }

    /// Publishes a mounted editor snapshot only when the value changed and
    /// the attachment is not batched. Use [Self::update] to deliberately
    /// resend an editing state.
    pub fn publish_editing_state(
        &mut self,
        id: TextInputClientId,
        value: AutofillEditingValue,
    ) -> Result<bool, FlutterTextInputControlsError> {
        let Some(attachment) = self
            .attached
            .as_ref()
            .filter(|attachment| attachment.id == id)
        else {
            return Ok(false);
        };
        if self.is_editing_batched(id) || attachment.editing.as_ref() == Some(&value) {
            return Ok(false);
        }
        self.update(id, FlutterTextInputControlUpdate::EditingState(value))
    }

    /// Publishes an editor's resolved style only when it changed on this
    /// attachment. A stale client cannot change the current input surface.
    pub fn publish_style(
        &mut self,
        id: TextInputClientId,
        style: FlutterTextInputStyle,
    ) -> Result<bool, FlutterTextInputControlsError> {
        let Some(attachment) = self.attached.as_ref().filter(|attached| attached.id == id) else {
            return Ok(false);
        };
        if attachment.style.as_ref() == Some(&style) {
            return Ok(false);
        }
        self.update(id, FlutterTextInputControlUpdate::Style(style))
    }

    /// A host edit reaches the client and custom control; it is not echoed
    /// back to the platform that produced it.
    pub fn handle_platform_edit(
        &mut self,
        data: &[u8],
    ) -> Result<Option<bool>, FlutterTextInputControlsError> {
        self.handle_platform_edit_method(&JsonMethodCodec::decode_method_call(data)?)
    }

    fn handle_platform_edit_method(
        &mut self,
        call: &MethodCall<Value>,
    ) -> Result<Option<bool>, FlutterTextInputControlsError> {
        if call.method != "TextInputClient.updateEditingState" {
            return Ok(None);
        }
        let Some(attachment) = &mut self.attached else {
            return Ok(Some(false));
        };
        use FlutterTextInputControlsError::InvalidEditingMessage;
        let args = call.arguments.as_array().ok_or(InvalidEditingMessage)?;
        let sender = args.first().ok_or(InvalidEditingMessage)?;
        let matches = sender_matches(sender, attachment.id).ok_or(InvalidEditingMessage)?;
        if !matches {
            return Ok(Some(false));
        }
        let value = AutofillEditingValue::from_json(args.get(1).ok_or(InvalidEditingMessage)?)?;
        attachment.editing = Some(value.clone());
        if let FlutterTextInputControl::Custom(control) = &self.current {
            control(&FlutterTextInputControlUpdate::EditingState(value.clone()));
        }
        (attachment.client)(FlutterTextInputClientEvent::EditingValue(value));
        Ok(Some(true))
    }

    /// Dispatches host closure and focus requests to the registered client.
    /// Unrelated methods return `None`; a closure has a null wire reply,
    /// and focus returns the client's result (false for a stale ID).
    pub fn handle_platform_lifecycle(
        &self,
        data: &[u8],
    ) -> Result<Option<Value>, FlutterTextInputControlsError> {
        self.handle_platform_lifecycle_method(&JsonMethodCodec::decode_method_call(data)?)
    }

    fn handle_platform_lifecycle_method(
        &self,
        call: &MethodCall<Value>,
    ) -> Result<Option<Value>, FlutterTextInputControlsError> {
        let focus = match call.method.as_str() {
            "TextInputClient.onFocusReceived" => true,
            "TextInputClient.onConnectionClosed" => false,
            _ => return Ok(None),
        };
        if !focus && self.attached.is_none() {
            return Ok(Some(Value::Null));
        }
        use FlutterTextInputControlsError::InvalidLifecycleMessage;
        let sender = call
            .arguments
            .as_array()
            .and_then(|args| args.first())
            .filter(|arg| arg.is_i64() || arg.is_u64())
            .ok_or(InvalidLifecycleMessage)?;
        if focus {
            return Ok(Some(Value::Bool(
                self.last_client
                    .as_ref()
                    .filter(|(id, _)| sender.as_u64() == Some(id.get()))
                    .is_some_and(|(_, client)| client(FlutterTextInputClientEvent::FocusReceived)),
            )));
        }
        if let Some(attached) = &self.attached
            && sender_matches(sender, attached.id) == Some(true)
        {
            (attached.client)(FlutterTextInputClientEvent::ConnectionClosed);
        }
        Ok(Some(Value::Null))
    }

    /// Handles supported generic text-input client messages. A recognized
    /// notification has a null reply; focus requests return a boolean.
    /// Unsupported methods return `None` so the host can handle them elsewhere.
    pub fn handle_platform_call(
        &mut self,
        data: &[u8],
    ) -> Result<Option<Value>, FlutterTextInputControlsError> {
        let call = JsonMethodCodec::decode_method_call(data)?;
        if let Some(reply) = self.handle_platform_lifecycle_method(&call)? {
            return Ok(Some(reply));
        }
        if self.handle_platform_edit_method(&call)?.is_some() {
            return Ok(Some(Value::Null));
        }
        let method = call.method.as_str();
        if method == "TextInputClient.requestExistingInputState" {
            self.replay_attachment()?;
            return Ok(Some(Value::Null));
        }
        if !matches!(
            method,
            "TextInputClient.performSelectors"
                | "TextInputClient.showAutocorrectionPromptRect"
                | "TextInputClient.showToolbar"
        ) {
            return Ok(None);
        }
        let Some(attached) = &self.attached else {
            return Ok(Some(Value::Null));
        };
        let invalid = || FlutterTextInputControlsError::InvalidClientCommand {
            method: call.method.clone(),
        };
        let args = call.arguments.as_array().ok_or_else(invalid)?;
        let sender = args.first().ok_or_else(invalid)?;
        if !sender_matches(sender, attached.id).ok_or_else(invalid)? {
            return Ok(Some(Value::Null));
        }
        let client = &attached.client;
        use FlutterTextInputClientEvent::{
            PerformSelector, ShowAutocorrectionPromptRect, ShowToolbar,
        };
        match method {
            "TextInputClient.performSelectors" => {
                let selectors = args.get(1).and_then(Value::as_array).ok_or_else(invalid)?;
                if selectors.iter().any(|value| !value.is_string()) {
                    return Err(invalid());
                }
                for selector in selectors.iter().filter_map(Value::as_str) {
                    client(PerformSelector(selector.to_owned()));
                }
            }
            "TextInputClient.showAutocorrectionPromptRect" => {
                let start = args.get(1).and_then(Value::as_i64).ok_or_else(invalid)?;
                let end = args.get(2).and_then(Value::as_i64).ok_or_else(invalid)?;
                client(ShowAutocorrectionPromptRect { start, end });
            }
            "TextInputClient.showToolbar" => {
                client(ShowToolbar);
            }
            _ => unreachable!("recognized text input client notification"),
        }
        Ok(Some(Value::Null))
    }

    /// Finishes autofill even when the last field is already detached.
    pub fn finish_autofill_context(&mut self, should_save: bool) {
        self.forward(
            FlutterTextInputControlUpdate::FinishAutofillContext { should_save },
            ("TextInput.finishAutofillContext", json!(should_save)),
        );
    }

    pub fn take_platform_calls(&mut self) -> Vec<FlutterTextInputWireCall> {
        std::mem::take(&mut self.messages)
    }

    #[must_use]
    pub fn is_attached(&self, id: TextInputClientId) -> bool {
        self.attached
            .as_ref()
            .is_some_and(|attachment| attachment.id == id)
    }

    /// Whether this attachment has sent its first keyboard-show request.
    #[must_use]
    pub fn has_shown(&self, id: TextInputClientId) -> bool {
        self.attached
            .as_ref()
            .is_some_and(|attachment| attachment.id == id && attachment.shown)
    }

    fn replay_attachment(&mut self) -> Result<(), FlutterTextInputControlsError> {
        let Some(attached) = &mut self.attached else {
            return Ok(());
        };
        let id = attached.id;
        let configuration = attached.initial_configuration.clone();
        attached.updated_configuration = None;
        self.forward_attachment(id, configuration);
        let editing =
            self.attached
                .as_ref()
                .and_then(|attached| match &attached.editing_value_provider {
                    Some(provide) => provide(),
                    None => attached.editing.clone(),
                });
        if let Some(editing) = editing {
            self.update(id, FlutterTextInputControlUpdate::EditingState(editing))?;
        }
        Ok(())
    }

    fn forward_attachment(
        &mut self,
        id: TextInputClientId,
        configuration: FlutterTextInputConfiguration,
    ) {
        let arguments = json!([id.get(), self.platform_configuration(&configuration)]);
        self.forward(
            FlutterTextInputControlUpdate::Attach {
                client: id,
                configuration,
            },
            ("TextInput.setClient", arguments),
        );
    }

    fn forward(
        &mut self,
        update: FlutterTextInputControlUpdate,
        (method, arguments): (&'static str, Value),
    ) {
        self.messages
            .push(FlutterTextInputWireCall { method, arguments });
        if let FlutterTextInputControl::Custom(control) = &self.current {
            control(&update);
        }
    }

    fn platform_configuration(&self, config: &FlutterTextInputConfiguration) -> Value {
        let mut value = config.to_json();
        if self.current != FlutterTextInputControl::Platform {
            let mut input_type = TextInputType::None.to_flutter_json();
            if self.web_protocol {
                input_type["isMultiline"] = json!(config.input_type == TextInputType::Multiline);
            }
            value.insert("inputType".into(), input_type);
        }
        Value::Object(value)
    }

    fn encode(
        &self,
        update: &FlutterTextInputControlUpdate,
    ) -> Result<(&'static str, Value), FlutterTextInputControlsError> {
        use FlutterTextInputControlUpdate::*;
        Ok(match update {
            Attach { .. } | Detach(_) => return Err(FlutterTextInputControlsError::InvalidUpdate),
            Configuration(config) => (
                "TextInput.updateConfig",
                self.platform_configuration(config),
            ),
            EditingState(value) => ("TextInput.setEditingState", value.to_json()?),
            Show => ("TextInput.show", Value::Null),
            Hide => ("TextInput.hide", Value::Null),
            CaretRect(rect) => ("TextInput.setCaretRect", rect_json(*rect)?),
            ComposingRect(rect) => ("TextInput.setMarkedTextRect", rect_json(*rect)?),
            EditableSizeAndTransform { size, transform } => {
                if !size.width.is_finite()
                    || !size.height.is_finite()
                    || !transform.iter().all(|value| value.is_finite())
                {
                    return Err(FlutterTextInputControlsError::InvalidGeometry);
                }
                (
                    "TextInput.setEditableSizeAndTransform",
                    json!({"width": size.width, "height": size.height, "transform": transform.as_slice()}),
                )
            }
            SelectionRects(rects) => {
                let mut values = Vec::with_capacity(rects.len());
                for rect in rects {
                    let dims = rect_components(rect.bounds)?;
                    let direction = match rect.direction {
                        TextDirection::Rtl => 0,
                        TextDirection::Ltr => 1,
                    };
                    values.push(json!([
                        dims[0],
                        dims[1],
                        dims[2],
                        dims[3],
                        rect.position,
                        direction
                    ]));
                }
                ("TextInput.setSelectionRects", Value::Array(values))
            }
            Style(style) => ("TextInput.setStyle", style.to_json()?),
            RequestAutofill => ("TextInput.requestAutofill", Value::Null),
            FinishAutofillContext { should_save } => {
                ("TextInput.finishAutofillContext", json!(should_save))
            }
        })
    }
}

fn sender_matches(sender: &Value, id: TextInputClientId) -> Option<bool> {
    sender
        .as_u64()
        .map(|sender| sender == id.get())
        .or_else(|| {
            sender
                .as_i64()
                .map(|sender| cfg!(debug_assertions) && sender == -1)
        })
}

fn rect_components(rect: Rect) -> Result<[f32; 4], FlutterTextInputControlsError> {
    let values = [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ];
    if !values.iter().all(|value| value.is_finite()) {
        return Err(FlutterTextInputControlsError::InvalidGeometry);
    }
    Ok(values)
}

fn rect_json(rect: Rect) -> Result<Value, FlutterTextInputControlsError> {
    let [x, y, width, height] = rect_components(rect)?;
    Ok(json!({"x": x, "y": y, "width": width, "height": height}))
}
