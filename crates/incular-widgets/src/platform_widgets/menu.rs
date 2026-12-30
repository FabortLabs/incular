//! Platform menu descriptions, ownership, and deterministic backend bridges.
//!
//! Flutter's `PlatformMenuBar` is a retained top-level menu owner: one
//! delegate receives the current menu tree, owns the platform command IDs,
//! and is cleared when the widget leaves the tree.  Incular keeps that
//! lifecycle independent of any one native menu API.  A platform crate can
//! implement [`PlatformMenuDelegate`] by translating the portable snapshot to
//! its native commands; [`NoopPlatformMenuDelegate`] explicitly reports an
//! unsupported capability without pretending that menus were installed.

use super::{SizedBox, Widget};
use incular_core::{
    DiagnosticsNode, DiagnosticsProperty, ErrorDescription, FlutterError, FlutterErrorDetails,
    IdGenerator,
};
use incular_gestures::{CommandId, ErasedIntent, Intent};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fmt,
    rc::{Rc, Weak},
};

static NEXT_MENU_OWNER: IdGenerator = IdGenerator::new();

/// Stable identity for a platform menu command.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MenuItemId(String);

impl MenuItemId {
    /// Creates an application-owned stable command ID.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Returns the stable command string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn generated(path: &str) -> Self {
        Self(format!("incular.path.{path}"))
    }
}

impl From<&str> for MenuItemId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for MenuItemId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

/// Identity of the current menu-bar owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MenuOwnerId(u64);

impl MenuOwnerId {
    #[must_use]
    pub fn new() -> Self {
        Self(NEXT_MENU_OWNER.next())
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Default for MenuOwnerId {
    fn default() -> Self {
        Self::new()
    }
}

bitflags::bitflags! {
    /// Portable modifier flags for a platform menu shortcut.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct ShortcutModifiers: u8 {
        const ALT = 1 << 0;
        const CONTROL = 1 << 1;
        const META = 1 << 2;
        const SHIFT = 1 << 3;
    }
}

/// A portable keyboard shortcut attached to a menu item.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlatformMenuShortcut {
    pub key: String,
    pub modifiers: ShortcutModifiers,
}

impl PlatformMenuShortcut {
    #[must_use]
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            modifiers: ShortcutModifiers::empty(),
        }
    }

    #[must_use]
    pub fn modifiers(mut self, modifiers: ShortcutModifiers) -> Self {
        self.modifiers = modifiers;
        self
    }
}

#[derive(Clone)]
enum MenuSelection {
    Callback(Rc<dyn Fn()>),
    Intent(ErasedIntent),
}

/// Resolves a type-erased menu command in the live retained focus context.
#[derive(Clone)]
pub(crate) struct PlatformMenuIntentSink(pub(crate) Rc<dyn Fn(ErasedIntent)>);

/// A menu item the operating system supplies: its title, its shortcut and
/// what it does.
///
/// Only macOS has these. A menu bar on another system leaves them out, so the
/// same menus work everywhere; [`Self::available_on`] tells an app that wants
/// to offer something of its own instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlatformProvidedMenuItemType {
    /// Opens the standard About panel.
    About,
    /// Quits the application, after windows were asked whether they may close.
    Quit,
    /// The submenu of services other applications offer.
    ServicesSubmenu,
    /// Hides the application.
    Hide,
    /// Hides every other application.
    HideOtherApplications,
    /// Shows all hidden applications.
    ShowAllApplications,
    /// Reads the selected text aloud.
    StartSpeaking,
    /// Stops reading aloud.
    StopSpeaking,
    /// Enters or leaves fullscreen.
    ToggleFullScreen,
    /// Minimizes the active window.
    MinimizeWindow,
    /// Zooms the active window.
    ZoomWindow,
    /// Brings all of the application's windows to the front.
    ArrangeWindowsInFront,
}

impl PlatformProvidedMenuItemType {
    /// Whether `platform` supplies this item (Flutter's
    /// `PlatformProvidedMenuItem.hasMenu`).
    #[must_use]
    pub const fn available_on(self, platform: incular_config::TargetPlatform) -> bool {
        matches!(platform, incular_config::TargetPlatform::MacOs)
    }

    /// Whether the item belongs to the application menu, the first one in a
    /// macOS menu bar.
    #[must_use]
    pub const fn is_application_command(self) -> bool {
        matches!(
            self,
            Self::About
                | Self::Quit
                | Self::ServicesSubmenu
                | Self::Hide
                | Self::HideOtherApplications
                | Self::ShowAllApplications
        )
    }
}

/// A selectable platform menu item.
pub struct PlatformMenuItem {
    id: Option<MenuItemId>,
    label: String,
    tooltip: Option<String>,
    shortcut: Option<PlatformMenuShortcut>,
    enabled: bool,
    selection: Option<MenuSelection>,
    provided: Option<PlatformProvidedMenuItemType>,
}

impl Clone for PlatformMenuItem {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            label: self.label.clone(),
            tooltip: self.tooltip.clone(),
            shortcut: self.shortcut.clone(),
            enabled: self.enabled,
            selection: self.selection.clone(),
            provided: self.provided,
        }
    }
}

impl fmt::Debug for PlatformMenuItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatformMenuItem")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("tooltip", &self.tooltip)
            .field("shortcut", &self.shortcut)
            .field("enabled", &self.enabled)
            .field("provided", &self.provided)
            .field(
                "has_callback",
                &matches!(self.selection, Some(MenuSelection::Callback(_))),
            )
            .field(
                "has_intent",
                &matches!(self.selection, Some(MenuSelection::Intent(_))),
            )
            .finish()
    }
}

impl PlatformMenuItem {
    /// Creates an item with no selection handler. It is disabled until it
    /// has either an [`on_selected`](Self::on_selected) callback or an
    /// [`on_selected_intent`](Self::on_selected_intent) command.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            tooltip: None,
            shortcut: None,
            enabled: true,
            selection: None,
            provided: None,
        }
    }

    /// An item the operating system supplies (Flutter's
    /// `PlatformProvidedMenuItem`). It needs no label or callback, and a
    /// label, shortcut or callback given to it is ignored. A menu bar on a
    /// system without the item leaves it out.
    #[must_use]
    pub fn provided(item: PlatformProvidedMenuItemType) -> Self {
        Self {
            provided: Some(item),
            ..Self::new("")
        }
    }

    /// Describes the command that the developer configured, including
    /// whether the backend can dispatch it.
    #[must_use]
    pub fn diagnostics(&self) -> DiagnosticsNode {
        let mut properties = vec![menu_string("label", &self.label)];
        if let Some(tooltip) = &self.tooltip {
            properties.push(menu_string("tooltip", tooltip));
        }
        if let Some(shortcut) = &self.shortcut {
            let mut keys = Vec::new();
            for (flag, name) in [
                (ShortcutModifiers::CONTROL, "Control"),
                (ShortcutModifiers::ALT, "Alt"),
                (ShortcutModifiers::META, "Meta"),
                (ShortcutModifiers::SHIFT, "Shift"),
            ] {
                if shortcut.modifiers.contains(flag) {
                    keys.push(name);
                }
            }
            keys.push(&shortcut.key);
            properties.push(DiagnosticsNode::property(&DiagnosticsProperty::new(
                "shortcut",
                Some(keys.join(" + ")),
            )));
        }
        properties.push(disabled_menu_flag(self.can_dispatch()));
        DiagnosticsNode::new(
            format!("PlatformMenuItem({})", self.label),
            "PlatformMenuItem",
        )
        .with_properties(properties)
    }

    fn can_dispatch(&self) -> bool {
        self.enabled && (self.selection.is_some() || self.provided.is_some())
    }

    #[must_use]
    pub fn id(mut self, id: impl Into<MenuItemId>) -> Self {
        self.id = Some(id.into());
        self
    }

    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    #[must_use]
    pub fn shortcut(mut self, shortcut: PlatformMenuShortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// Runs a callback when selected, replacing any previously set intent.
    #[must_use]
    pub fn on_selected(mut self, callback: impl Fn() + 'static) -> Self {
        self.selection = Some(MenuSelection::Callback(Rc::new(callback)));
        self
    }

    /// Invokes an action using the primary focus at selection time, rather
    /// than an action captured when the menu was installed. This replaces
    /// any callback previously supplied by [Self::on_selected].
    #[must_use]
    pub fn on_selected_intent<C: CommandId>(mut self, intent: Intent<C>) -> Self {
        self.selection = Some(MenuSelection::Intent(ErasedIntent::from_intent(&intent)));
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }

    #[must_use]
    pub fn item_id(&self) -> Option<&MenuItemId> {
        self.id.as_ref()
    }

    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The item the operating system supplies here, if it is one of those.
    #[must_use]
    pub fn provided_type(&self) -> Option<PlatformProvidedMenuItemType> {
        self.provided
    }
}

/// A group of leaf menu items separated from adjacent items by dividers.
#[derive(Clone, Debug)]
pub struct PlatformMenuItemGroup {
    items: Vec<PlatformMenuItem>,
}

impl PlatformMenuItemGroup {
    #[must_use]
    pub fn new(items: impl Into<Vec<PlatformMenuItem>>) -> Self {
        Self {
            items: items.into(),
        }
    }

    #[must_use]
    pub fn items(&self) -> &[PlatformMenuItem] {
        &self.items
    }
}

/// One entry below a platform menu.
#[derive(Clone, Debug)]
pub enum PlatformMenuEntry {
    Menu(PlatformMenu),
    Item(PlatformMenuItem),
    Group(PlatformMenuItemGroup),
    Divider,
}

impl From<PlatformMenu> for PlatformMenuEntry {
    fn from(value: PlatformMenu) -> Self {
        Self::Menu(value)
    }
}

impl From<PlatformMenuItem> for PlatformMenuEntry {
    fn from(value: PlatformMenuItem) -> Self {
        Self::Item(value)
    }
}

impl From<PlatformMenuItemGroup> for PlatformMenuEntry {
    fn from(value: PlatformMenuItemGroup) -> Self {
        Self::Group(value)
    }
}

/// A top-level or nested platform menu.
pub struct PlatformMenu {
    id: Option<MenuItemId>,
    label: String,
    tooltip: Option<String>,
    entries: Vec<PlatformMenuEntry>,
    on_open: Option<Rc<dyn Fn()>>,
    on_close: Option<Rc<dyn Fn()>>,
}

impl Clone for PlatformMenu {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            label: self.label.clone(),
            tooltip: self.tooltip.clone(),
            entries: self.entries.clone(),
            on_open: self.on_open.clone(),
            on_close: self.on_close.clone(),
        }
    }
}

impl fmt::Debug for PlatformMenu {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatformMenu")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("tooltip", &self.tooltip)
            .field("entries", &self.entries)
            .field("has_on_open", &self.on_open.is_some())
            .field("has_on_close", &self.on_close.is_some())
            .finish()
    }
}

impl PlatformMenu {
    /// Creates a menu with its nested entries.
    #[must_use]
    pub fn new(label: impl Into<String>, entries: impl Into<Vec<PlatformMenuEntry>>) -> Self {
        Self {
            id: None,
            label: label.into(),
            tooltip: None,
            entries: entries.into(),
            on_open: None,
            on_close: None,
        }
    }

    /// Creates a menu from leaf items.
    #[must_use]
    pub fn with_items(label: impl Into<String>, items: impl Into<Vec<PlatformMenuItem>>) -> Self {
        Self::new(
            label,
            items
                .into()
                .into_iter()
                .map(PlatformMenuEntry::Item)
                .collect::<Vec<_>>(),
        )
    }

    /// Describes this submenu and its configured children before native
    /// separators and IDs are generated.
    #[must_use]
    pub fn diagnostics(&self) -> DiagnosticsNode {
        let children = self
            .entries
            .iter()
            .map(|entry| match entry {
                PlatformMenuEntry::Menu(menu) => menu.diagnostics(),
                PlatformMenuEntry::Item(item) => item.diagnostics(),
                PlatformMenuEntry::Group(group) => {
                    DiagnosticsNode::new("PlatformMenuItemGroup", "PlatformMenuItemGroup")
                        .with_children(
                            group
                                .items
                                .iter()
                                .map(PlatformMenuItem::diagnostics)
                                .collect(),
                        )
                }
                PlatformMenuEntry::Divider => {
                    DiagnosticsNode::new("PlatformMenuDivider", "PlatformMenuDivider")
                }
            })
            .collect();
        DiagnosticsNode::new("PlatformMenu", "PlatformMenu")
            .with_properties(vec![
                menu_string("label", &self.label),
                disabled_menu_flag(!self.entries.is_empty()),
            ])
            .with_children(children)
    }

    #[must_use]
    pub fn id(mut self, id: impl Into<MenuItemId>) -> Self {
        self.id = Some(id.into());
        self
    }

    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    #[must_use]
    pub fn on_open(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_open = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_close(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_close = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn entries(&self) -> &[PlatformMenuEntry] {
        &self.entries
    }

    #[must_use]
    pub fn menu_id(&self) -> Option<&MenuItemId> {
        self.id.as_ref()
    }
}

fn menu_string(name: &str, value: &str) -> DiagnosticsNode {
    DiagnosticsNode::property(&DiagnosticsProperty::string(name, Some(value.to_owned())))
}

fn disabled_menu_flag(enabled: bool) -> DiagnosticsNode {
    DiagnosticsNode::property(&DiagnosticsProperty::flag(
        "enabled",
        Some(enabled),
        None,
        Some("DISABLED"),
    ))
}

/// A callback-free menu snapshot sent across the platform boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformMenuSnapshot {
    pub menus: Vec<PlatformMenuSnapshotNode>,
}

/// A serialized menu node. `selectable` distinguishes command items from menu
/// containers even when a menu is empty; `separator` distinguishes dividers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformMenuSnapshotNode {
    pub id: MenuItemId,
    pub label: String,
    pub tooltip: Option<String>,
    pub shortcut: Option<PlatformMenuShortcut>,
    pub enabled: bool,
    pub selectable: bool,
    pub separator: bool,
    /// The item the operating system supplies here. Such a node has no label
    /// and is not `selectable`: the system handles it.
    pub provided: Option<PlatformProvidedMenuItemType>,
    pub children: Vec<Self>,
}

/// Capability and ownership result from a menu delegate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformMenuUpdate {
    Applied,
    Unchanged,
    NoOpUnsupported,
    RejectedOwnedByOther,
    /// The backend owns the requested platform but could not safely apply the
    /// native mutation (for example native command-space exhaustion or an OS
    /// menu construction failure). Existing installed state remains current.
    RejectedByPlatform,
}

fn report_menu_mutation_failure(update: PlatformMenuUpdate, operation: &str) {
    if update == PlatformMenuUpdate::RejectedByPlatform && !std::thread::panicking() {
        FlutterError::report_error(
            &FlutterErrorDetails::new(format!("Platform menu backend rejected {operation}."))
                .library("widget library")
                .context(ErrorDescription::new("while setting the platform menu")),
        );
    }
}

/// One event produced by a native application-menu backend.
///
/// Native adapters report retained IDs rather than labels, positions, or
/// backend command integers. The controller resolves the event against its
/// current callback generation, so a command removed by an update cannot
/// accidentally call a replacement callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformMenuEvent {
    Selected(MenuItemId),
    Opened(MenuItemId),
    Closed(MenuItemId),
}

type PlatformMenuEventHandler = Rc<dyn Fn(PlatformMenuEvent)>;

/// Native menu bridge implemented by a platform crate.
pub trait PlatformMenuDelegate: 'static {
    /// Acquires exclusive top-level menu ownership.
    fn acquire(&self, owner: MenuOwnerId) -> PlatformMenuUpdate;

    /// Whether this backend can supply `item`. Items it can't are left out of
    /// the tree it receives.
    fn provides(&self, _item: PlatformProvidedMenuItemType) -> bool {
        false
    }

    /// Sends the current callback-free menu tree.
    fn set_menus(&self, owner: MenuOwnerId, snapshot: PlatformMenuSnapshot) -> PlatformMenuUpdate;

    /// Clears menus if this owner is still active.
    fn clear_menus(&self, owner: MenuOwnerId) -> PlatformMenuUpdate;

    /// Releases ownership after clear.
    fn release(&self, owner: MenuOwnerId) -> PlatformMenuUpdate;

    /// Installs or removes the retained event sink for this owner.
    ///
    /// Backends that are driven only through explicit controller dispatch may
    /// keep the default. Production native backends override this and emit
    /// [`PlatformMenuEvent`] after resolving their private native command IDs.
    fn set_event_handler(
        &self,
        _owner: MenuOwnerId,
        _handler: Option<PlatformMenuEventHandler>,
    ) -> PlatformMenuUpdate {
        PlatformMenuUpdate::Applied
    }

    /// Handles one desktop keyboard accelerator before ordinary retained key
    /// dispatch. Returning `true` makes the application-menu shortcut the
    /// authority for that key event, preventing a second in-tree shortcut from
    /// firing the same command.
    fn handle_shortcut(&self, _key: &str, _modifiers: ShortcutModifiers) -> bool {
        false
    }
}

/// Delegate that consistently no-ops when a backend has no menu capability.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPlatformMenuDelegate;

impl PlatformMenuDelegate for NoopPlatformMenuDelegate {
    fn acquire(&self, _owner: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::NoOpUnsupported
    }

    fn set_menus(
        &self,
        _owner: MenuOwnerId,
        _snapshot: PlatformMenuSnapshot,
    ) -> PlatformMenuUpdate {
        PlatformMenuUpdate::NoOpUnsupported
    }

    fn clear_menus(&self, _owner: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::NoOpUnsupported
    }

    fn release(&self, _owner: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::NoOpUnsupported
    }

    fn set_event_handler(
        &self,
        _owner: MenuOwnerId,
        _handler: Option<PlatformMenuEventHandler>,
    ) -> PlatformMenuUpdate {
        PlatformMenuUpdate::NoOpUnsupported
    }
}

/// Late-bound per-menu bridge used by the default `PlatformMenuBar` path.
///
/// The application builds and mounts retained roots before a desktop event
/// loop owns native windows. Keeping this bridge in the retained tree lets the
/// desktop adapter attach the correct OS delegate later without a process
/// global or any application-supplied native handle.
#[derive(Default)]
struct DeferredPlatformMenuDelegate {
    target: RefCell<Option<Rc<dyn PlatformMenuDelegate>>>,
}

impl DeferredPlatformMenuDelegate {
    fn bind(&self, delegate: Rc<dyn PlatformMenuDelegate>) -> bool {
        let mut target = self.target.borrow_mut();
        if target
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, &delegate))
        {
            return false;
        }
        *target = Some(delegate);
        true
    }

    fn unbind(&self) -> bool {
        self.target.borrow_mut().take().is_some()
    }

    fn is_bound(&self) -> bool {
        self.target.borrow().is_some()
    }

    fn is_bound_to(&self, delegate: &Rc<dyn PlatformMenuDelegate>) -> bool {
        self.target
            .borrow()
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, delegate))
    }

    fn forward(
        &self,
        call: impl FnOnce(&dyn PlatformMenuDelegate) -> PlatformMenuUpdate,
    ) -> PlatformMenuUpdate {
        let delegate = self.target.borrow().clone();
        delegate.map_or(PlatformMenuUpdate::NoOpUnsupported, |delegate| {
            call(delegate.as_ref())
        })
    }
}

impl PlatformMenuDelegate for DeferredPlatformMenuDelegate {
    fn provides(&self, item: PlatformProvidedMenuItemType) -> bool {
        self.target
            .borrow()
            .as_ref()
            .is_some_and(|delegate| delegate.provides(item))
    }

    fn acquire(&self, owner: MenuOwnerId) -> PlatformMenuUpdate {
        self.forward(|delegate| delegate.acquire(owner))
    }

    fn set_menus(&self, owner: MenuOwnerId, snapshot: PlatformMenuSnapshot) -> PlatformMenuUpdate {
        self.forward(|delegate| delegate.set_menus(owner, snapshot))
    }

    fn clear_menus(&self, owner: MenuOwnerId) -> PlatformMenuUpdate {
        self.forward(|delegate| delegate.clear_menus(owner))
    }

    fn release(&self, owner: MenuOwnerId) -> PlatformMenuUpdate {
        self.forward(|delegate| delegate.release(owner))
    }

    fn set_event_handler(
        &self,
        owner: MenuOwnerId,
        handler: Option<PlatformMenuEventHandler>,
    ) -> PlatformMenuUpdate {
        self.forward(|delegate| delegate.set_event_handler(owner, handler))
    }

    fn handle_shortcut(&self, key: &str, modifiers: ShortcutModifiers) -> bool {
        let delegate = self.target.borrow().clone();
        delegate.is_some_and(|delegate| delegate.handle_shortcut(key, modifiers))
    }
}

/// Failure while flattening a menu tree into stable command IDs.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlatformMenuBuildError {
    #[error("duplicate platform menu id {}", .0.as_str())]
    DuplicateId(MenuItemId),
}

#[derive(Clone, Default)]
pub(crate) struct MenuCallbackSet {
    selected: BTreeMap<MenuItemId, MenuSelection>,
    include_focus_intents: bool,
    opened: BTreeMap<MenuItemId, Rc<dyn Fn()>>,
    closed: BTreeMap<MenuItemId, Rc<dyn Fn()>>,
}

impl MenuCallbackSet {
    pub(crate) fn dispatch(&self, event: &PlatformMenuEvent) -> MenuDispatchResult {
        match event {
            PlatformMenuEvent::Selected(id) => {
                dispatch_selection(self.selected.get(id).cloned(), None)
            }
            PlatformMenuEvent::Opened(id) => dispatch_owned_callback(self.opened.get(id).cloned()),
            PlatformMenuEvent::Closed(id) => dispatch_owned_callback(self.closed.get(id).cloned()),
        }
    }
}

struct PlatformMenuBarState {
    installed: Option<PlatformMenuSnapshot>,
    callbacks: MenuCallbackSet,
    last_update: Option<PlatformMenuUpdate>,
}

struct PlatformMenuBarInner {
    owner: MenuOwnerId,
    delegate: Rc<dyn PlatformMenuDelegate>,
    state: RefCell<PlatformMenuBarState>,
    /// Bumped by every install and detach, so a binding can tell whether
    /// anything replaced the tree it last installed.
    revision: std::cell::Cell<u64>,
    intent_sink: RefCell<Option<PlatformMenuIntentSink>>,
}

impl Drop for PlatformMenuBarInner {
    fn drop(&mut self) {
        if self.state.get_mut().installed.is_none() {
            return;
        }
        let update = self.delegate.clear_menus(self.owner);
        let _ = self.delegate.set_event_handler(self.owner, None);
        let _ = self.delegate.release(self.owner);
        report_menu_mutation_failure(update, "clearing menus");
    }
}

/// Retained ownership of one platform menu bar.
#[derive(Clone)]
pub struct PlatformMenuBarController {
    inner: Rc<PlatformMenuBarInner>,
}

impl fmt::Debug for PlatformMenuBarController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatformMenuBarController")
            .field("owner", &self.owner())
            .field("installed", &self.inner.state.borrow().installed.is_some())
            .finish()
    }
}

impl PlatformMenuBarController {
    #[must_use]
    pub fn new(delegate: Rc<dyn PlatformMenuDelegate>) -> Self {
        Self {
            inner: Rc::new(PlatformMenuBarInner {
                owner: MenuOwnerId::new(),
                delegate,
                state: RefCell::new(PlatformMenuBarState {
                    installed: None,
                    callbacks: MenuCallbackSet::default(),
                    last_update: None,
                }),
                revision: std::cell::Cell::new(0),
                intent_sink: RefCell::default(),
            }),
        }
    }

    #[must_use]
    pub fn owner(&self) -> MenuOwnerId {
        self.inner.owner
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<PlatformMenuSnapshot> {
        self.inner.state.borrow().installed.clone()
    }

    #[must_use]
    pub fn last_update(&self) -> Option<PlatformMenuUpdate> {
        self.inner.state.borrow().last_update
    }

    /// Installs or updates menus, retaining callbacks locally for command
    /// dispatch even when the native delegate only sees a serializable tree.
    pub fn install(
        &self,
        menus: &[PlatformMenu],
    ) -> Result<PlatformMenuUpdate, PlatformMenuBuildError> {
        let (snapshot, callbacks) =
            build_snapshot(menus, true, &|item| self.inner.delegate.provides(item))?;
        self.bump_revision();
        let had_installed = self.inner.state.borrow().installed.is_some();
        if self.inner.state.borrow().installed.as_ref() == Some(&snapshot) {
            // Callback-only changes are intentionally committed even when the
            // native snapshot is unchanged. Native command identity remains
            // stable while future events resolve against the newest closure.
            let mut state = self.inner.state.borrow_mut();
            state.callbacks = callbacks;
            state.last_update = Some(PlatformMenuUpdate::Unchanged);
            return Ok(PlatformMenuUpdate::Unchanged);
        }
        let acquire = self.inner.delegate.acquire(self.inner.owner);
        if matches!(
            acquire,
            PlatformMenuUpdate::NoOpUnsupported
                | PlatformMenuUpdate::RejectedOwnedByOther
                | PlatformMenuUpdate::RejectedByPlatform
        ) {
            self.inner.state.borrow_mut().last_update = Some(acquire);
            return Ok(acquire);
        }
        let handler_update = self.inner.delegate.set_event_handler(
            self.inner.owner,
            Some(menu_event_handler(Rc::downgrade(&self.inner))),
        );
        if matches!(
            handler_update,
            PlatformMenuUpdate::NoOpUnsupported
                | PlatformMenuUpdate::RejectedOwnedByOther
                | PlatformMenuUpdate::RejectedByPlatform
        ) {
            if !had_installed {
                let _ = self.inner.delegate.release(self.inner.owner);
            }
            self.inner.state.borrow_mut().last_update = Some(handler_update);
            return Ok(handler_update);
        }
        let update = self
            .inner
            .delegate
            .set_menus(self.inner.owner, snapshot.clone());
        if matches!(
            update,
            PlatformMenuUpdate::Applied | PlatformMenuUpdate::Unchanged
        ) {
            let mut state = self.inner.state.borrow_mut();
            state.installed = Some(snapshot);
            state.callbacks = callbacks;
        } else if !had_installed {
            // Backend mutation is transactional from the controller's point of
            // view. When first installation fails, remove the provisional sink
            // and ownership. A rejected replacement keeps the previous sink and
            // callback generation because the previous native tree is still
            // authoritative.
            let _ = self
                .inner
                .delegate
                .set_event_handler(self.inner.owner, None);
            let _ = self.inner.delegate.release(self.inner.owner);
        }
        self.inner.state.borrow_mut().last_update = Some(update);
        report_menu_mutation_failure(update, "installing menus");
        Ok(update)
    }

    /// Clears native menus while keeping this controller reusable.
    pub fn detach(&self) -> PlatformMenuUpdate {
        self.bump_revision();
        let update = self.inner.delegate.clear_menus(self.inner.owner);
        let _ = self
            .inner
            .delegate
            .set_event_handler(self.inner.owner, None);
        let _ = self.inner.delegate.release(self.inner.owner);
        {
            let mut state = self.inner.state.borrow_mut();
            state.installed = None;
            state.callbacks = MenuCallbackSet::default();
            state.last_update = Some(update);
        }
        report_menu_mutation_failure(update, "clearing menus");
        update
    }

    fn bump_revision(&self) {
        self.inner.revision.set(self.inner.revision.get() + 1);
    }

    /// Dispatches a native command to the retained callback or focus intent.
    #[must_use]
    pub fn dispatch(&self, id: &MenuItemId) -> MenuDispatchResult {
        dispatch_menu_selection(&self.inner, id)
    }

    /// Runs the retained submenu-open callback.
    #[must_use]
    pub fn open(&self, id: &MenuItemId) -> MenuDispatchResult {
        let callback = self.inner.state.borrow().callbacks.opened.get(id).cloned();
        dispatch_owned_callback(callback)
    }

    /// Runs the retained submenu-close callback.
    #[must_use]
    pub fn close(&self, id: &MenuItemId) -> MenuDispatchResult {
        let callback = self.inner.state.borrow().callbacks.closed.get(id).cloned();
        dispatch_owned_callback(callback)
    }
}

fn menu_event_handler(inner: Weak<PlatformMenuBarInner>) -> PlatformMenuEventHandler {
    Rc::new(move |event| {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let callback = match event {
            PlatformMenuEvent::Selected(id) => {
                let _ = dispatch_menu_selection(&inner, &id);
                return;
            }
            PlatformMenuEvent::Opened(id) => {
                inner.state.borrow().callbacks.opened.get(&id).cloned()
            }
            PlatformMenuEvent::Closed(id) => {
                inner.state.borrow().callbacks.closed.get(&id).cloned()
            }
        };
        let _ = dispatch_owned_callback(callback);
    })
}

fn dispatch_menu_selection(inner: &PlatformMenuBarInner, id: &MenuItemId) -> MenuDispatchResult {
    let selected = inner.state.borrow().callbacks.selected.get(id).cloned();
    let sink = inner.intent_sink.borrow().clone();
    dispatch_selection(selected, sink)
}

fn dispatch_selection(
    selected: Option<MenuSelection>,
    sink: Option<PlatformMenuIntentSink>,
) -> MenuDispatchResult {
    match selected {
        Some(MenuSelection::Callback(callback)) => dispatch_owned_callback(Some(callback)),
        Some(MenuSelection::Intent(intent)) => sink.map_or(MenuDispatchResult::Unknown, |sink| {
            (sink.0)(intent);
            MenuDispatchResult::Handled
        }),
        None => MenuDispatchResult::Unknown,
    }
}

fn dispatch_owned_callback(callback: Option<Rc<dyn Fn()>>) -> MenuDispatchResult {
    callback.map_or(MenuDispatchResult::Unknown, |callback| {
        callback();
        MenuDispatchResult::Handled
    })
}

/// Result of dispatching a platform command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuDispatchResult {
    Handled,
    Unknown,
}

/// A top-level retained menu-bar widget.
///
/// On macOS the menus follow the application menu the system starts with. If
/// the first menu holds one of the application commands itself (see
/// [`PlatformProvidedMenuItemType::is_application_command`]), it takes the
/// place of that menu.
#[derive(Clone)]
pub struct PlatformMenuBar {
    menus: Vec<PlatformMenu>,
    child: Option<Widget>,
    controller: PlatformMenuBarController,
    deferred_delegate: Rc<DeferredPlatformMenuDelegate>,
    auto_connect_native_delegate: bool,
}

impl fmt::Debug for PlatformMenuBar {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatformMenuBar")
            .field("menus", &self.menus)
            .field("has_child", &self.child.is_some())
            .field("controller", &self.controller)
            .finish()
    }
}

impl PlatformMenuBar {
    /// Creates a menu bar that is late-bound to the active platform menu
    /// backend when mounted by a native runner. Unsupported hosts retain the
    /// model and report [`PlatformMenuUpdate::NoOpUnsupported`].
    #[must_use]
    pub fn new(menus: impl Into<Vec<PlatformMenu>>, child: impl Into<Widget>) -> Self {
        let deferred_delegate = Rc::new(DeferredPlatformMenuDelegate::default());
        let controller = PlatformMenuBarController::new(deferred_delegate.clone());
        Self {
            menus: menus.into(),
            child: Some(child.into()),
            controller,
            deferred_delegate,
            auto_connect_native_delegate: true,
        }
    }

    /// Creates a menu bar connected to a native delegate.
    #[must_use]
    pub fn with_delegate(
        menus: impl Into<Vec<PlatformMenu>>,
        child: impl Into<Widget>,
        delegate: Rc<dyn PlatformMenuDelegate>,
    ) -> Self {
        let deferred_delegate = Rc::new(DeferredPlatformMenuDelegate::default());
        let _ = deferred_delegate.bind(delegate);
        Self {
            menus: menus.into(),
            child: Some(child.into()),
            controller: PlatformMenuBarController::new(deferred_delegate.clone()),
            deferred_delegate,
            auto_connect_native_delegate: false,
        }
    }

    /// Creates a menu bar with no visual child.
    #[must_use]
    pub fn without_child(menus: impl Into<Vec<PlatformMenu>>) -> Self {
        let deferred_delegate = Rc::new(DeferredPlatformMenuDelegate::default());
        Self {
            menus: menus.into(),
            child: None,
            controller: PlatformMenuBarController::new(deferred_delegate.clone()),
            deferred_delegate,
            auto_connect_native_delegate: true,
        }
    }

    /// Describes the configured native menu tree, not the bar's visual child.
    #[must_use]
    pub fn diagnostics(&self) -> DiagnosticsNode {
        DiagnosticsNode::new("PlatformMenuBar", "PlatformMenuBar")
            .with_children(self.menus.iter().map(PlatformMenu::diagnostics).collect())
    }

    #[must_use]
    pub fn controller(&self) -> PlatformMenuBarController {
        self.controller.clone()
    }

    #[must_use]
    pub fn menus(&self) -> &[PlatformMenu] {
        &self.menus
    }

    /// Replaces the menu tree through the retained owner.
    pub fn update(
        &mut self,
        menus: impl Into<Vec<PlatformMenu>>,
    ) -> Result<PlatformMenuUpdate, PlatformMenuBuildError> {
        self.menus = menus.into();
        self.controller.install(&self.menus)
    }

    /// Installs the menu tree and returns the visual child unchanged.
    #[must_use]
    pub fn into_widget(self) -> Widget {
        let child = self.child.unwrap_or_else(|| SizedBox::shrink().into());
        let binding = PlatformMenuBinding::new(
            self.controller,
            self.deferred_delegate,
            self.menus,
            self.auto_connect_native_delegate,
        );
        Widget::environment_scope(PlatformMenuRetainedMarker { binding }, child)
    }

    /// Alias for [`Self::into_widget`].
    #[must_use]
    pub fn widget(self) -> Widget {
        self.into_widget()
    }
}

struct PlatformMenuMountLease {
    controller: PlatformMenuBarController,
}

impl Drop for PlatformMenuMountLease {
    fn drop(&mut self) {
        self.controller.inner.intent_sink.borrow_mut().take();
        let _ = self.controller.detach();
    }
}

/// Retained bridge discovered by desktop runners after the native window has
/// been created. This is an implementation seam, not application API.
#[doc(hidden)]
#[derive(Clone)]
pub struct PlatformMenuBinding {
    controller: PlatformMenuBarController,
    delegate: Rc<DeferredPlatformMenuDelegate>,
    state: Rc<RefCell<PlatformMenuBindingState>>,
    _lease: Rc<PlatformMenuMountLease>,
}

struct PlatformMenuBindingState {
    menus: Rc<[PlatformMenu]>,
    auto_connect_native_delegate: bool,
    explicit_delegate: Option<Rc<dyn PlatformMenuDelegate>>,
    /// The menus and controller revision of this binding's last accepted
    /// [`PlatformMenuBinding::connect`]. While both still hold and the same
    /// delegate is bound, reconnecting would rebuild an identical snapshot
    /// only to find it unchanged.
    connected: Option<(Rc<[PlatformMenu]>, u64)>,
}

impl PlatformMenuBinding {
    pub(crate) fn set_intent_sink(&self, sink: Option<PlatformMenuIntentSink>) {
        self.controller.inner.intent_sink.replace(sink);
    }

    fn new(
        controller: PlatformMenuBarController,
        delegate: Rc<DeferredPlatformMenuDelegate>,
        menus: Vec<PlatformMenu>,
        auto_connect_native_delegate: bool,
    ) -> Self {
        let lease = Rc::new(PlatformMenuMountLease {
            controller: controller.clone(),
        });
        let explicit_delegate = (!auto_connect_native_delegate)
            .then(|| delegate.target.borrow().clone())
            .flatten();
        Self {
            controller,
            delegate,
            state: Rc::new(RefCell::new(PlatformMenuBindingState {
                menus: menus.into(),
                auto_connect_native_delegate,
                explicit_delegate,
                connected: None,
            })),
            _lease: lease,
        }
    }

    /// Keeps the retained owner/delegate while replacing the declarative menu
    /// model from a compatible widget rebuild. An already-bound delegate is
    /// synchronized immediately; a not-yet-bound native delegate is applied at
    /// the desktop adapter's next synchronization point.
    pub(crate) fn reconcile_from(&self, incoming: &Self) {
        let (menus, auto_connect_native_delegate, explicit_delegate) = {
            let incoming = incoming.state.borrow();
            (
                incoming.menus.clone(),
                incoming.auto_connect_native_delegate,
                incoming.explicit_delegate.clone(),
            )
        };
        let (mode_changed, explicit_target_changed) = {
            let current = self.state.borrow();
            (
                current.auto_connect_native_delegate != auto_connect_native_delegate,
                !auto_connect_native_delegate
                    && match (&current.explicit_delegate, &explicit_delegate) {
                        (Some(current), Some(incoming)) => !Rc::ptr_eq(current, incoming),
                        (None, None) => false,
                        _ => true,
                    },
            )
        };

        if mode_changed || explicit_target_changed {
            if self.delegate.is_bound() {
                let _ = self.controller.detach();
            }
            if auto_connect_native_delegate {
                let _ = self.delegate.unbind();
            } else if let Some(delegate) = explicit_delegate.clone() {
                let _ = self.delegate.bind(delegate);
            }
        }

        {
            let mut current = self.state.borrow_mut();
            current.menus = menus;
            current.auto_connect_native_delegate = auto_connect_native_delegate;
            current.explicit_delegate = explicit_delegate;
        }
        self.install_if_bound();
    }

    pub(crate) fn install_if_bound(&self) {
        if self.delegate.is_bound() {
            let menus = Rc::clone(&self.state.borrow().menus);
            let _ = self.controller.install(&menus);
        }
    }

    #[must_use]
    pub(crate) fn auto_connect_native_delegate(&self) -> bool {
        self.state.borrow().auto_connect_native_delegate
    }

    #[must_use]
    pub fn owner(&self) -> MenuOwnerId {
        self.controller.owner()
    }

    /// Connects the retained owner to one application-scoped native delegate.
    /// Repeated synchronization is cheap and retries owners that were
    /// previously rejected while another window held the application menu.
    pub fn connect(
        &self,
        delegate: Rc<dyn PlatformMenuDelegate>,
    ) -> Result<PlatformMenuUpdate, PlatformMenuBuildError> {
        if !self.auto_connect_native_delegate() {
            return Ok(self
                .controller
                .last_update()
                .unwrap_or(PlatformMenuUpdate::NoOpUnsupported));
        }
        if self.delegate.is_bound_to(&delegate) {
            let state = self.state.borrow();
            if state.connected.as_ref().is_some_and(|(menus, revision)| {
                Rc::ptr_eq(menus, &state.menus) && *revision == self.controller.inner.revision.get()
            }) {
                return Ok(PlatformMenuUpdate::Unchanged);
            }
        } else if self.delegate.is_bound() {
            let _ = self.controller.detach();
        }
        let _ = self.delegate.bind(delegate);
        let menus = Rc::clone(&self.state.borrow().menus);
        let update = self.controller.install(&menus)?;
        // Only an accepted tree is final: a rejected owner, for example one
        // whose window lost the application menu, retries on every turn.
        self.state.borrow_mut().connected = matches!(
            update,
            PlatformMenuUpdate::Applied | PlatformMenuUpdate::Unchanged
        )
        .then(|| (menus, self.controller.inner.revision.get()));
        Ok(update)
    }
}

#[derive(Clone)]
pub(crate) struct PlatformMenuRetainedMarker {
    pub binding: PlatformMenuBinding,
}

impl From<PlatformMenuBar> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PlatformMenuBar) -> Self {
        value.into_widget()
    }
}

/// Whether the backend supplies one of the system's own items.
type ProvidesMenuItem<'a> = dyn Fn(PlatformProvidedMenuItemType) -> bool + 'a;

pub(crate) fn build_snapshot(
    menus: &[PlatformMenu],
    include_focus_intents: bool,
    provides: &ProvidesMenuItem<'_>,
) -> Result<(PlatformMenuSnapshot, MenuCallbackSet), PlatformMenuBuildError> {
    let mut ids = BTreeSet::new();
    let mut callbacks = MenuCallbackSet {
        include_focus_intents,
        ..MenuCallbackSet::default()
    };
    let mut path = String::new();
    let mut nodes = Vec::with_capacity(menus.len());
    for (index, menu) in menus.iter().enumerate() {
        nodes.push(with_path(
            &mut path,
            format_args!("menu.{index}"),
            |path| build_menu_node(menu, path, &mut ids, &mut callbacks, provides),
        )?);
    }
    Ok((PlatformMenuSnapshot { menus: nodes }, callbacks))
}

/// Appends one segment to the reusable path buffer for the duration of `f`.
fn with_path<T>(
    path: &mut String,
    segment: fmt::Arguments<'_>,
    f: impl FnOnce(&mut String) -> T,
) -> T {
    let len = path.len();
    fmt::Write::write_fmt(path, segment).expect("writing to a String cannot fail");
    let value = f(&mut *path);
    path.truncate(len);
    value
}

fn build_menu_node(
    menu: &PlatformMenu,
    path: &mut String,
    ids: &mut BTreeSet<MenuItemId>,
    callbacks: &mut MenuCallbackSet,
    provides: &ProvidesMenuItem<'_>,
) -> Result<PlatformMenuSnapshotNode, PlatformMenuBuildError> {
    let shown = |item: &PlatformMenuItem| item.provided.is_none_or(provides);
    let id = menu
        .id
        .clone()
        .unwrap_or_else(|| MenuItemId::generated(path.as_str()));
    insert_id(ids, id.clone())?;
    if let Some(callback) = menu.on_open.clone() {
        callbacks.opened.insert(id.clone(), callback);
    }
    if let Some(callback) = menu.on_close.clone() {
        callbacks.closed.insert(id.clone(), callback);
    }
    let mut children = Vec::with_capacity(menu.entries.len());
    // Keep the first pending divider across group boundaries, but materialize
    // it only when another actual item follows. This drops leading, adjacent,
    // and trailing dividers without allocating nodes for them.
    let mut pending_divider = None;
    for (index, entry) in menu.entries.iter().enumerate() {
        match entry {
            PlatformMenuEntry::Menu(child) => {
                append_menu_divider(&mut pending_divider, path, ids, &mut children)?;
                children.push(with_path(path, format_args!(".menu.{index}"), |path| {
                    build_menu_node(child, path, ids, callbacks, provides)
                })?);
            }
            PlatformMenuEntry::Item(item) if shown(item) => {
                append_menu_divider(&mut pending_divider, path, ids, &mut children)?;
                children.push(with_path(path, format_args!(".item.{index}"), |path| {
                    build_item_node(item, path.as_str(), ids, callbacks)
                })?);
            }
            PlatformMenuEntry::Group(group) if group.items.iter().any(shown) => {
                if !children.is_empty() {
                    pending_divider.get_or_insert((index, "group-start"));
                }
                append_menu_divider(&mut pending_divider, path, ids, &mut children)?;
                for (group_index, item) in group.items.iter().enumerate() {
                    if !shown(item) {
                        continue;
                    }
                    children.push(with_path(
                        path,
                        format_args!(".group.{index}.item.{group_index}"),
                        |path| build_item_node(item, path.as_str(), ids, callbacks),
                    )?);
                }
                pending_divider = Some((index, "group-end"));
            }
            PlatformMenuEntry::Divider if !children.is_empty() => {
                pending_divider.get_or_insert((index, "divider"));
            }
            PlatformMenuEntry::Item(_)
            | PlatformMenuEntry::Group(_)
            | PlatformMenuEntry::Divider => {}
        }
    }
    Ok(PlatformMenuSnapshotNode {
        id,
        label: menu.label.clone(),
        tooltip: menu.tooltip.clone(),
        shortcut: None,
        enabled: !menu.entries.is_empty(),
        selectable: false,
        separator: false,
        provided: None,
        children,
    })
}

fn append_menu_divider(
    pending: &mut Option<(usize, &'static str)>,
    path: &mut String,
    ids: &mut BTreeSet<MenuItemId>,
    children: &mut Vec<PlatformMenuSnapshotNode>,
) -> Result<(), PlatformMenuBuildError> {
    let Some((index, source)) = pending.take() else {
        return Ok(());
    };
    let id = with_path(path, format_args!(".{source}.{index}"), |path| {
        MenuItemId::generated(path.as_str())
    });
    insert_id(ids, id.clone())?;
    children.push(PlatformMenuSnapshotNode {
        id,
        label: String::new(),
        tooltip: None,
        shortcut: None,
        enabled: false,
        selectable: false,
        separator: true,
        provided: None,
        children: Vec::new(),
    });
    Ok(())
}

fn build_item_node(
    item: &PlatformMenuItem,
    path: &str,
    ids: &mut BTreeSet<MenuItemId>,
    callbacks: &mut MenuCallbackSet,
) -> Result<PlatformMenuSnapshotNode, PlatformMenuBuildError> {
    let id = item
        .id
        .clone()
        .unwrap_or_else(|| MenuItemId::generated(path));
    insert_id(ids, id.clone())?;
    if item.provided.is_some() {
        return Ok(PlatformMenuSnapshotNode {
            id,
            label: String::new(),
            tooltip: item.tooltip.clone(),
            shortcut: None,
            enabled: item.enabled,
            selectable: false,
            separator: false,
            provided: item.provided,
            children: Vec::new(),
        });
    }
    let selection = item.selection.as_ref().filter(|selection| {
        item.enabled
            && (callbacks.include_focus_intents || matches!(selection, MenuSelection::Callback(_)))
    });
    if let Some(selection) = selection {
        callbacks.selected.insert(id.clone(), selection.clone());
    }
    Ok(PlatformMenuSnapshotNode {
        id,
        label: item.label.clone(),
        tooltip: item.tooltip.clone(),
        shortcut: item.shortcut.clone(),
        enabled: selection.is_some(),
        selectable: true,
        separator: false,
        provided: None,
        children: Vec::new(),
    })
}

fn insert_id(ids: &mut BTreeSet<MenuItemId>, id: MenuItemId) -> Result<(), PlatformMenuBuildError> {
    if ids.insert(id.clone()) {
        Ok(())
    } else {
        Err(PlatformMenuBuildError::DuplicateId(id))
    }
}
