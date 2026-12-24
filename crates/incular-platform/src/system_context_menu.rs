//! State and platform-channel messages for system-owned text editing menus.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use incular_core::{Offset, Rect, Size, diagnostic_property::DiagnosticsProperty};
use serde_json::{Value, json};

use crate::{
    FlutterPlatformChannelError, FlutterPlatformMessenger, TextInputClientId,
    flutter_platform_channel::invoke_optional_json,
    message_codecs::{JsonMethodCodec, JsonMethodCodecError, PlatformException},
};

const CHANNEL: &str = "flutter/platform";
const SHOW: &str = "ContextMenu.showSystemContextMenu";
const HIDE: &str = "ContextMenu.hideSystemContextMenu";
const DISMISS: &str = "ContextMenu.onDismissSystemContextMenu";
const ACTION: &str = "ContextMenu.onPerformCustomAction";

/// An iOS system text-menu item. The platform supplies the title and action
/// for the clipboard commands and Live Text.
#[derive(Clone)]
pub enum SystemContextMenuItem {
    Copy,
    Cut,
    Paste,
    SelectAll,
    LookUp(String),
    SearchWeb(String),
    Share(String),
    LiveText,
    Custom {
        title: String,
        on_pressed: Rc<dyn Fn()>,
    },
}

/// An editor menu item before resolving optional titles against the
/// owning editor's localizations. The wire item always has a resolved title
/// for Look Up, Search Web, and Share; system-owned titles stay absent.
#[derive(Clone, PartialEq)]
pub enum SystemContextMenuItemRequest {
    Exact(SystemContextMenuItem),
    LocalizedLookUp,
    LocalizedSearchWeb,
    LocalizedShare,
}

impl From<SystemContextMenuItem> for SystemContextMenuItemRequest {
    fn from(value: SystemContextMenuItem) -> Self {
        Self::Exact(value)
    }
}

impl PartialEq for SystemContextMenuItem {
    fn eq(&self, other: &Self) -> bool {
        use SystemContextMenuItem::*;
        match (self, other) {
            (Copy, Copy)
            | (Cut, Cut)
            | (Paste, Paste)
            | (SelectAll, SelectAll)
            | (LiveText, LiveText) => true,
            (LookUp(a), LookUp(b)) | (SearchWeb(a), SearchWeb(b)) | (Share(a), Share(b)) => a == b,
            (
                Custom {
                    title: a,
                    on_pressed: action_a,
                },
                Custom {
                    title: b,
                    on_pressed: action_b,
                },
            ) => a == b && Rc::ptr_eq(action_a, action_b),
            _ => false,
        }
    }
}

impl SystemContextMenuItem {
    /// The user-supplied title on Flutter's titled iOS menu items.
    #[must_use]
    pub fn debug_properties(&self) -> Vec<Value> {
        match self {
            Self::LookUp(title) | Self::SearchWeb(title) | Self::Share(title) => {
                vec![DiagnosticsProperty::string("title", Some(title.clone())).to_json()]
            }
            _ => Vec::new(),
        }
    }

    fn encode(&self) -> Value {
        let (kind, title) = match self {
            Self::Copy => ("copy", None),
            Self::Cut => ("cut", None),
            Self::Paste => ("paste", None),
            Self::SelectAll => ("selectAll", None),
            Self::LookUp(title) => ("lookUp", Some(title)),
            Self::SearchWeb(title) => ("searchWeb", Some(title)),
            Self::Share(title) => ("share", Some(title)),
            Self::LiveText => ("captureTextFromCamera", None),
            Self::Custom { .. } => unreachable!("custom items carry a menu-generation action ID"),
        };
        // iOS uses the type/title for built-ins; only custom items consume an
        // action ID. Keep the unused numeric legacy field on the wire.
        let mut value = json!({"callbackId": 0, "type": kind});
        if let Some(title) = title {
            value["title"] = json!(title);
        }
        value
    }
}

/// Identity of a text menu that can be shown and hidden independently.
#[derive(Clone, Default)]
pub struct SystemContextMenuController(Rc<Controller>);

#[derive(Default)]
struct Controller {
    on_system_hide: Option<Box<dyn Fn()>>,
    hidden_by_system: Cell<bool>,
    disposed: Cell<bool>,
}

impl SystemContextMenuController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_system_hide_handler(handler: impl Fn() + 'static) -> Self {
        Self(Rc::new(Controller {
            on_system_hide: Some(Box::new(handler)),
            ..Controller::default()
        }))
    }

    /// Flutter-compatible controller diagnostics for this menu host.
    #[must_use]
    pub fn debug_properties(&self, menus: &SystemContextMenus) -> [Value; 4] {
        [
            DiagnosticsProperty::new("isVisible", Some(menus.is_visible(self))).to_json(),
            DiagnosticsProperty::flag(
                "onSystemHide",
                Some(self.0.on_system_hide.is_some()),
                Some("callback set"),
                Some("callback null"),
            )
            .show_name(true)
            .to_json(),
            DiagnosticsProperty::new("_hiddenBySystem", Some(self.0.hidden_by_system.get()))
                .to_json(),
            DiagnosticsProperty::new("_isDisposed", Some(self.0.disposed.get())).to_json(),
        ]
    }

    fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

struct VisibleMenu {
    owner: SystemContextMenuController,
    target: Rect,
    items: Vec<SystemContextMenuItem>,
    callbacks: HashMap<String, Rc<dyn Fn()>>,
}

/// The one system menu shared by the controllers on a platform channel.
#[derive(Default)]
pub struct SystemContextMenus {
    visible: Option<VisibleMenu>,
    next_action_id: u64,
}

/// A show or hide operation produced by a synchronous menu state transition.
/// The embedding host sends the operation on its platform messenger.
#[must_use]
pub struct SystemContextMenuCommand {
    method: &'static str,
    arguments: Value,
}

/// What a [`SystemContextMenuCommand`] asks of a host that shows the menu
/// itself instead of sending a channel message.
#[derive(Clone, Debug, PartialEq)]
pub enum SystemContextMenuRequest {
    /// Shows `items` around `target`, in logical window coordinates, in place
    /// of a menu that is already up.
    Show {
        target: Rect,
        items: Vec<SystemContextMenuEntry>,
    },
    Hide,
}

/// One item of a system menu. The system names and performs the entries
/// without a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemContextMenuEntry {
    Copy,
    Cut,
    Paste,
    SelectAll,
    LiveText,
    LookUp(String),
    SearchWeb(String),
    Share(String),
    /// Reports `id` through [`SystemContextMenus::perform_action`].
    Custom {
        id: String,
        title: String,
    },
}

impl SystemContextMenuEntry {
    fn decode(item: &Value) -> Option<Self> {
        let text = |key| item.get(key)?.as_str().map(str::to_owned);
        Some(match item.get("type")?.as_str()? {
            "copy" => Self::Copy,
            "cut" => Self::Cut,
            "paste" => Self::Paste,
            "selectAll" => Self::SelectAll,
            "captureTextFromCamera" => Self::LiveText,
            "lookUp" => Self::LookUp(text("title")?),
            "searchWeb" => Self::SearchWeb(text("title")?),
            "share" => Self::Share(text("title")?),
            "custom" => Self::Custom {
                id: text("id")?,
                title: text("title")?,
            },
            _ => return None,
        })
    }
}

impl SystemContextMenuCommand {
    /// The command for a host without a platform channel.
    #[must_use]
    pub fn request(&self) -> SystemContextMenuRequest {
        if self.method == HIDE {
            return SystemContextMenuRequest::Hide;
        }
        let side = |key| self.arguments["targetRect"][key].as_f64().unwrap_or(0.) as f32;
        SystemContextMenuRequest::Show {
            target: Rect::from_origin_size(
                Offset::new(side("x"), side("y")),
                Size::new(side("width"), side("height")),
            ),
            items: self.arguments["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(SystemContextMenuEntry::decode)
                .collect(),
        }
    }

    pub async fn send<M: FlutterPlatformMessenger>(
        self,
        messenger: &mut M,
    ) -> Result<(), FlutterPlatformChannelError<M::Error>> {
        invoke_optional_json(messenger, CHANNEL, self.method, self.arguments).await
    }
}

/// An editor-facing menu request was rejected before or during delivery.
#[derive(Debug, thiserror::Error)]
pub enum CheckedSystemContextMenuError {
    /// The current editor, platform or effective view capability cannot
    /// display the native editor menu.
    #[error("the focused editor does not support the native system context menu")]
    Unsupported,
    /// The otherwise supported request could not create a platform command.
    #[error(transparent)]
    Protocol(#[from] SystemContextMenuError),
}

#[derive(Debug, thiserror::Error)]
pub enum SystemContextMenuError {
    #[error("the system menu requires an active text input connection")]
    NoTextInput,
    #[error("this system menu controller has been disposed")]
    Disposed,
    #[error("the system menu requires at least one item")]
    EmptyItems,
    #[error("the system menu target must be finite")]
    InvalidTarget,
    #[error("another controller owns the visible system menu")]
    AlreadyVisible,
    #[error("there is no visible system menu to receive a platform message")]
    NoVisibleMenu,
    #[error("the visible system menu has no action with ID {0}")]
    UnknownAction(String),
    #[error("malformed custom context menu action")]
    InvalidAction,
    #[error(transparent)]
    Codec(#[from] JsonMethodCodecError),
}

impl SystemContextMenus {
    pub fn is_visible(&self, controller: &SystemContextMenuController) -> bool {
        self.visible
            .as_ref()
            .is_some_and(|menu| menu.owner.same(controller))
    }

    pub fn show_with_items(
        &mut self,
        controller: &SystemContextMenuController,
        active_client: Option<TextInputClientId>,
        target: Rect,
        items: Vec<SystemContextMenuItem>,
    ) -> Result<Option<SystemContextMenuCommand>, SystemContextMenuError> {
        if controller.0.disposed.get() {
            return Err(SystemContextMenuError::Disposed);
        }
        if items.is_empty() {
            return Err(SystemContextMenuError::EmptyItems);
        }
        if active_client.is_none() {
            return Err(SystemContextMenuError::NoTextInput);
        }
        let (x, y, width, height) = (
            target.origin.x,
            target.origin.y,
            target.size.width,
            target.size.height,
        );
        if ![x, y, width, height].into_iter().all(f32::is_finite) {
            return Err(SystemContextMenuError::InvalidTarget);
        }
        if let Some(visible) = &self.visible {
            if target == visible.target && items == visible.items {
                return Ok(None);
            }
            if !visible.owner.same(controller) {
                return Err(SystemContextMenuError::AlreadyVisible);
            }
        }

        let mut callbacks = HashMap::new();
        let mut encoded = Vec::with_capacity(items.len());
        for item in &items {
            if let SystemContextMenuItem::Custom { title, on_pressed } = item {
                let id = self.next_action_id.to_string();
                self.next_action_id += 1;
                encoded.push(json!({"id": id, "title": title, "type": "custom"}));
                callbacks.insert(id, on_pressed.clone());
            } else {
                encoded.push(item.encode());
            }
        }
        controller.0.hidden_by_system.set(false);
        self.visible = Some(VisibleMenu {
            owner: controller.clone(),
            target,
            items,
            callbacks,
        });
        Ok(Some(SystemContextMenuCommand {
            method: SHOW,
            arguments: json!({
                "targetRect": {"x": x, "y": y, "width": width, "height": height},
                "items": encoded,
            }),
        }))
    }

    pub fn hide(
        &mut self,
        controller: &SystemContextMenuController,
    ) -> Option<SystemContextMenuCommand> {
        if !self.is_visible(controller) {
            return None;
        }
        self.visible = None;
        Some(SystemContextMenuCommand {
            method: HIDE,
            arguments: Value::Null,
        })
    }

    /// Retires the controller. Returns one hide operation when it was visible.
    pub fn dispose_controller(
        &mut self,
        controller: &SystemContextMenuController,
    ) -> Option<SystemContextMenuCommand> {
        if controller.0.disposed.replace(true) {
            return None;
        }
        self.hide(controller)
    }

    /// The system took the visible menu away, for example after an item was
    /// chosen or a touch landed outside it.
    pub fn dismissed_by_system(&mut self) -> Result<(), SystemContextMenuError> {
        let menu = self
            .visible
            .take()
            .ok_or(SystemContextMenuError::NoVisibleMenu)?;
        menu.owner.0.hidden_by_system.set(true);
        if let Some(callback) = &menu.owner.0.on_system_hide {
            callback();
        }
        Ok(())
    }

    /// Runs the visible menu's custom item with this
    /// [`id`](SystemContextMenuEntry::Custom).
    pub fn perform_action(&self, id: &str) -> Result<(), SystemContextMenuError> {
        let callback = self
            .visible
            .as_ref()
            .ok_or(SystemContextMenuError::NoVisibleMenu)?
            .callbacks
            .get(id)
            .ok_or_else(|| SystemContextMenuError::UnknownAction(id.to_owned()))?;
        callback();
        Ok(())
    }

    /// Handles a corresponding inbound method call. Other platform methods
    /// remain available for the embedding host to dispatch.
    pub fn handle_platform_message(
        &mut self,
        payload: &[u8],
    ) -> Result<bool, SystemContextMenuError> {
        let call = JsonMethodCodec::decode_method_call(payload)?;
        match call.method.as_str() {
            DISMISS => self.dismissed_by_system()?,
            ACTION => {
                let id = call
                    .arguments
                    .get(1)
                    .and_then(Value::as_str)
                    .ok_or(SystemContextMenuError::InvalidAction);
                if self.visible.is_none() {
                    return Err(SystemContextMenuError::NoVisibleMenu);
                }
                self.perform_action(id?)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Replies to an inbound `flutter/platform` method using a JSON method
    /// envelope. Late messages and unknown action IDs report a diagnostic
    /// in checked builds and are ignored in release. A method for another
    /// service returns `None` so the host can route it.
    pub fn reply_to_platform_message(
        &mut self,
        payload: &[u8],
    ) -> Result<Option<Vec<u8>>, JsonMethodCodecError> {
        match self.handle_platform_message(payload) {
            Ok(true) => JsonMethodCodec::encode_success_envelope(&Value::Null).map(Some),
            Ok(false) => Ok(None),
            Err(SystemContextMenuError::Codec(error)) => Err(error),
            Err(
                SystemContextMenuError::NoVisibleMenu | SystemContextMenuError::UnknownAction(_),
            ) if !cfg!(debug_assertions) => {
                JsonMethodCodec::encode_success_envelope(&Value::Null).map(Some)
            }
            Err(error) => JsonMethodCodec::encode_error_envelope(&PlatformException {
                code: "error".into(),
                message: Some(error.to_string()),
                details: Value::Null,
                stacktrace: None,
            })
            .map(Some),
        }
    }
}
