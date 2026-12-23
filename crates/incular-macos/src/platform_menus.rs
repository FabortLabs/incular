use incular_desktop::{
    NativeMenuCommandRegistry, NativeMenuMessage, matching_menu_shortcut,
    native_menu_structure_equal,
};
use incular_widgets::{
    MenuItemId, MenuOwnerId, PlatformMenuDelegate, PlatformMenuEvent, PlatformMenuSnapshot,
    PlatformMenuSnapshotNode, PlatformMenuUpdate, PlatformProvidedMenuItemType, ShortcutModifiers,
};
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuDelegate, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSProcessInfo, NSString};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
};

struct DispatcherIvars {
    messages: Rc<RefCell<VecDeque<NativeMenuMessage<usize>>>>,
}

define_class!(
    // SAFETY:
    // - NSObject has no additional subclassing requirements.
    // - AppKit targets/delegates are main-thread-only objects.
    // - The dispatcher owns only ordinary Rust ivars and implements no custom
    //   deallocation contract.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularPlatformMenuDispatcher"]
    #[ivars = DispatcherIvars]
    struct PlatformMenuDispatcher;

    unsafe impl NSObjectProtocol for PlatformMenuDispatcher {}

    impl PlatformMenuDispatcher {
        #[unsafe(method(incularMenuItemSelected:))]
        fn selected(&self, sender: &NSMenuItem) {
            // AppKit invokes this action with the NSMenuItem whose tag
            // was assigned from the generation-safe native command registry.
            let tag = sender.tag();
            if let Ok(command) = u32::try_from(tag) {
                self.ivars()
                    .messages
                    .borrow_mut()
                    .push_back(NativeMenuMessage::Command(command));
            }
        }
    }

    unsafe impl NSMenuDelegate for PlatformMenuDispatcher {
        #[unsafe(method(menuWillOpen:))]
        fn menu_will_open(&self, menu: &NSMenu) {
            self.ivars()
                .messages
                .borrow_mut()
                .push_back(NativeMenuMessage::Opened(menu as *const NSMenu as usize));
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, menu: &NSMenu) {
            self.ivars()
                .messages
                .borrow_mut()
                .push_back(NativeMenuMessage::Closed(menu as *const NSMenu as usize));
        }
    }
);

impl PlatformMenuDispatcher {
    fn new(
        messages: Rc<RefCell<VecDeque<NativeMenuMessage<usize>>>>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = mtm.alloc().set_ivars(DispatcherIvars { messages });
        // SAFETY: NSObject's designated init is valid for this subclass after
        // the Rust ivars have been initialized.
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Default)]
struct MacosMenuState {
    owner: Option<MenuOwnerId>,
    snapshot: Option<PlatformMenuSnapshot>,
    event_handler: Option<Rc<dyn Fn(PlatformMenuEvent)>>,
    registry: NativeMenuCommandRegistry,
    baseline: Option<BaselineMainMenu>,
    menu_ids: HashMap<usize, MenuItemId>,
    dispatcher: Option<Retained<PlatformMenuDispatcher>>,
}

struct BaselineMainMenu {
    /// `None` only when the embedding NSApplication had no main menu before
    /// Incular attached. Winit normally installs one with About/Services/Hide/
    /// Quit, but embedders remain supported without inventing one as baseline.
    original: Option<Retained<NSMenu>>,
    /// Root menu Incular appends its owned top-level entries to. When an
    /// original menu exists this is the exact same NSMenu, preserving all
    /// platform/application items and their native identity.
    root: Retained<NSMenu>,
    /// Used instead of `root` while the app's first menu is its own
    /// application menu, so that there aren't two.
    replacement: Retained<NSMenu>,
    original_item_count: usize,
}

/// Application-global AppKit main-menu backend. Native menu actions never run
/// retained Rust callbacks from the Objective-C stack; the dispatcher queues
/// stable native command/menu identities and the desktop loop flushes them.
pub(crate) struct MacosPlatformMenuDelegate {
    state: RefCell<MacosMenuState>,
    native_messages: Rc<RefCell<VecDeque<NativeMenuMessage<usize>>>>,
}

impl Default for MacosPlatformMenuDelegate {
    fn default() -> Self {
        Self {
            state: RefCell::new(MacosMenuState::default()),
            native_messages: Rc::new(RefCell::new(VecDeque::new())),
        }
    }
}

impl MacosPlatformMenuDelegate {
    pub(crate) fn flush_events(&self) {
        let messages = self
            .native_messages
            .borrow_mut()
            .drain(..)
            .collect::<Vec<_>>();
        if messages.is_empty() {
            return;
        }
        let (handler, events) = {
            let state = self.state.borrow();
            let Some(handler) = state.event_handler.clone() else {
                return;
            };
            (
                handler,
                state.registry.resolve_messages(messages, &state.menu_ids),
            )
        };
        for event in events {
            handler(event);
        }
    }
}

impl PlatformMenuDelegate for MacosPlatformMenuDelegate {
    fn acquire(&self, owner: MenuOwnerId) -> PlatformMenuUpdate {
        let mut state = self.state.borrow_mut();
        match state.owner {
            None => {
                state.owner = Some(owner);
                PlatformMenuUpdate::Applied
            }
            Some(active) if active == owner => PlatformMenuUpdate::Applied,
            Some(_) => PlatformMenuUpdate::RejectedOwnedByOther,
        }
    }

    fn provides(&self, item: PlatformProvidedMenuItemType) -> bool {
        item.available_on(incular_config::TargetPlatform::MacOs)
    }

    fn set_menus(&self, owner: MenuOwnerId, snapshot: PlatformMenuSnapshot) -> PlatformMenuUpdate {
        let Some(mtm) = MainThreadMarker::new() else {
            return PlatformMenuUpdate::RejectedByPlatform;
        };
        let mut state = self.state.borrow_mut();
        if state.owner != Some(owner) {
            return PlatformMenuUpdate::RejectedOwnedByOther;
        }
        if state.snapshot.as_ref() == Some(&snapshot) {
            return PlatformMenuUpdate::Unchanged;
        }

        let mut next_registry = state.registry.clone();
        if next_registry.synchronize(&snapshot).is_err() {
            return PlatformMenuUpdate::RejectedByPlatform;
        }
        let dispatcher = state
            .dispatcher
            .get_or_insert_with(|| PlatformMenuDispatcher::new(self.native_messages.clone(), mtm))
            .clone();
        let application = NSApplication::sharedApplication(mtm);
        if state.baseline.is_none() {
            state.baseline = Some(capture_baseline_main_menu(&application, mtm));
        }

        if state
            .snapshot
            .as_ref()
            .is_some_and(|current| native_menu_structure_equal(current, &snapshot))
        {
            let baseline = state
                .baseline
                .as_ref()
                .expect("AppKit baseline captured before update");
            // The same structure has the same application menu.
            let (root, first) = baseline.target(&snapshot);
            if !update_menu_nodes(root, first, &snapshot.menus, &next_registry) {
                if let Some(previous) = state.snapshot.as_ref() {
                    let _ = update_menu_nodes(root, first, &previous.menus, &state.registry);
                }
                return PlatformMenuUpdate::RejectedByPlatform;
            }
        } else {
            let mut menu_ids = HashMap::new();
            let items = build_menu_items(
                &snapshot.menus,
                &next_registry,
                &dispatcher,
                mtm,
                &mut menu_ids,
            );
            let baseline = state
                .baseline
                .as_ref()
                .expect("AppKit baseline captured before replacement");
            baseline.remove_owned_items();
            let (root, _) = baseline.target(&snapshot);
            for item in items {
                root.addItem(&item);
            }
            application.setMainMenu(Some(root));
            state.menu_ids = menu_ids;
        }

        state.registry = next_registry;
        state.snapshot = Some(snapshot);
        PlatformMenuUpdate::Applied
    }

    fn clear_menus(&self, owner: MenuOwnerId) -> PlatformMenuUpdate {
        let mut state = self.state.borrow_mut();
        if state.owner != Some(owner) {
            return PlatformMenuUpdate::RejectedOwnedByOther;
        }
        if let (Some(mtm), Some(baseline)) = (MainThreadMarker::new(), state.baseline.as_ref()) {
            baseline.remove_owned_items();
            NSApplication::sharedApplication(mtm).setMainMenu(baseline.original.as_deref());
        }
        state.menu_ids.clear();
        let _ = state
            .registry
            .synchronize(&PlatformMenuSnapshot { menus: Vec::new() });
        state.snapshot = None;
        PlatformMenuUpdate::Applied
    }

    fn release(&self, owner: MenuOwnerId) -> PlatformMenuUpdate {
        let mut state = self.state.borrow_mut();
        if state.owner != Some(owner) {
            return PlatformMenuUpdate::RejectedOwnedByOther;
        }
        state.owner = None;
        state.event_handler = None;
        PlatformMenuUpdate::Applied
    }

    fn set_event_handler(
        &self,
        owner: MenuOwnerId,
        handler: Option<Rc<dyn Fn(PlatformMenuEvent)>>,
    ) -> PlatformMenuUpdate {
        let mut state = self.state.borrow_mut();
        if state.owner != Some(owner) {
            return PlatformMenuUpdate::RejectedOwnedByOther;
        }
        state.event_handler = handler;
        PlatformMenuUpdate::Applied
    }

    fn handle_shortcut(&self, key: &str, modifiers: ShortcutModifiers) -> bool {
        // AppKit's main menu is the shortcut authority. If Winit surfaces the
        // same key event after native handling, consume it without invoking the
        // retained callback a second time.
        self.state
            .borrow()
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| matching_menu_shortcut(snapshot, key, modifiers).is_some())
    }
}

impl BaselineMainMenu {
    /// The main menu to show for `snapshot`, and how many of its items were
    /// there before Incular added any.
    fn target(&self, snapshot: &PlatformMenuSnapshot) -> (&NSMenu, usize) {
        if has_application_menu(snapshot) {
            (&self.replacement, 0)
        } else {
            (&self.root, self.original_item_count)
        }
    }

    fn remove_owned_items(&self) {
        remove_owned_top_level_items(&self.root, self.original_item_count);
        remove_owned_top_level_items(&self.replacement, 0);
    }
}

/// Whether the first menu is the application's own application menu.
fn has_application_menu(snapshot: &PlatformMenuSnapshot) -> bool {
    snapshot.menus.first().is_some_and(|menu| {
        menu.children.iter().any(|node| {
            node.provided
                .is_some_and(PlatformProvidedMenuItemType::is_application_command)
        })
    })
}

/// What AppKit needs to know about one of its standard menu items. The
/// actions go to the first responder that handles them, as in a menu loaded
/// from a nib. `None` is the services submenu, which AppKit fills.
struct StandardItem {
    title: String,
    action: Option<Sel>,
    key: &'static str,
    modifiers: ShortcutModifiers,
}

fn standard_item(item: PlatformProvidedMenuItemType) -> StandardItem {
    use PlatformProvidedMenuItemType as Item;
    let application = || NSProcessInfo::processInfo().processName().to_string();
    let command = ShortcutModifiers::META;
    let (title, action, key, modifiers) = match item {
        Item::About => (
            format!("About {}", application()),
            sel!(orderFrontStandardAboutPanel:),
            "",
            ShortcutModifiers::empty(),
        ),
        Item::Quit => (
            format!("Quit {}", application()),
            sel!(terminate:),
            "q",
            command,
        ),
        Item::ServicesSubmenu => {
            return StandardItem {
                title: "Services".to_owned(),
                action: None,
                key: "",
                modifiers: ShortcutModifiers::empty(),
            };
        }
        Item::Hide => (format!("Hide {}", application()), sel!(hide:), "h", command),
        Item::HideOtherApplications => (
            "Hide Others".to_owned(),
            sel!(hideOtherApplications:),
            "h",
            command | ShortcutModifiers::ALT,
        ),
        Item::ShowAllApplications => (
            "Show All".to_owned(),
            sel!(unhideAllApplications:),
            "",
            ShortcutModifiers::empty(),
        ),
        Item::StartSpeaking => (
            "Start Speaking".to_owned(),
            sel!(startSpeaking:),
            "",
            ShortcutModifiers::empty(),
        ),
        Item::StopSpeaking => (
            "Stop Speaking".to_owned(),
            sel!(stopSpeaking:),
            "",
            ShortcutModifiers::empty(),
        ),
        Item::ToggleFullScreen => (
            "Enter Full Screen".to_owned(),
            sel!(toggleFullScreen:),
            "f",
            command | ShortcutModifiers::CONTROL,
        ),
        Item::MinimizeWindow => (
            "Minimize".to_owned(),
            sel!(performMiniaturize:),
            "m",
            command,
        ),
        Item::ZoomWindow => (
            "Zoom".to_owned(),
            sel!(performZoom:),
            "",
            ShortcutModifiers::empty(),
        ),
        Item::ArrangeWindowsInFront => (
            "Bring All to Front".to_owned(),
            sel!(arrangeInFront:),
            "",
            ShortcutModifiers::empty(),
        ),
    };
    StandardItem {
        title,
        action: Some(action),
        key,
        modifiers,
    }
}

fn build_provided_item(
    item: PlatformProvidedMenuItemType,
    node: &PlatformMenuSnapshotNode,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    let standard = standard_item(item);
    let title = NSString::from_str(&standard.title);
    // SAFETY: every selector is a standard AppKit action taking the sender,
    // and this runs on the main thread.
    let native = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &title,
            standard.action,
            &NSString::from_str(standard.key),
        )
    };
    native.setKeyEquivalentModifierMask(appkit_modifiers(standard.modifiers));
    native.setEnabled(node.enabled);
    if let Some(tooltip) = &node.tooltip {
        native.setToolTip(Some(&NSString::from_str(tooltip)));
    }
    if standard.action.is_none() {
        let services = NSMenu::initWithTitle(mtm.alloc(), &title);
        native.setSubmenu(Some(&services));
        NSApplication::sharedApplication(mtm).setServicesMenu(Some(&services));
    }
    native
}

fn capture_baseline_main_menu(
    application: &NSApplication,
    mtm: MainThreadMarker,
) -> BaselineMainMenu {
    let original = application.mainMenu();
    let root = original.clone().unwrap_or_else(|| {
        let title = NSString::from_str("");
        NSMenu::initWithTitle(mtm.alloc(), &title)
    });
    let original_item_count = usize::try_from(root.numberOfItems()).unwrap_or(0);
    BaselineMainMenu {
        original,
        root,
        replacement: NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("")),
        original_item_count,
    }
}

fn remove_owned_top_level_items(root: &NSMenu, original_item_count: usize) {
    // Remove from the end so every original item keeps its exact index and
    // identity. Incular owns only entries appended after the captured baseline.
    loop {
        let count = usize::try_from(root.numberOfItems()).unwrap_or(0);
        if count <= original_item_count {
            break;
        }
        root.removeItemAtIndex(isize::try_from(count - 1).expect("NSMenu index fits"));
    }
}

fn build_menu_items(
    nodes: &[PlatformMenuSnapshotNode],
    registry: &NativeMenuCommandRegistry,
    dispatcher: &PlatformMenuDispatcher,
    mtm: MainThreadMarker,
    menu_ids: &mut HashMap<usize, MenuItemId>,
) -> Vec<Retained<NSMenuItem>> {
    nodes
        .iter()
        .map(|node| build_menu_item(node, registry, dispatcher, mtm, menu_ids))
        .collect()
}

fn append_menu_nodes(
    parent: &NSMenu,
    nodes: &[PlatformMenuSnapshotNode],
    registry: &NativeMenuCommandRegistry,
    dispatcher: &PlatformMenuDispatcher,
    mtm: MainThreadMarker,
    menu_ids: &mut HashMap<usize, MenuItemId>,
) {
    for item in build_menu_items(nodes, registry, dispatcher, mtm, menu_ids) {
        parent.addItem(&item);
    }
}

fn build_menu_item(
    node: &PlatformMenuSnapshotNode,
    registry: &NativeMenuCommandRegistry,
    dispatcher: &PlatformMenuDispatcher,
    mtm: MainThreadMarker,
    menu_ids: &mut HashMap<usize, MenuItemId>,
) -> Retained<NSMenuItem> {
    if node.separator {
        return NSMenuItem::separatorItem(mtm);
    }
    if let Some(item) = node.provided {
        return build_provided_item(item, node, mtm);
    }

    let title = NSString::from_str(&node.label);
    let key = NSString::from_str(
        node.shortcut
            .as_ref()
            .filter(|_| node.selectable)
            .map_or("", |shortcut| shortcut.key.as_str()),
    );
    let action = node.selectable.then_some(sel!(incularMenuItemSelected:));
    // SAFETY: the selector belongs to PlatformMenuDispatcher and AppKit menu
    // construction occurs on the main thread.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &title, action, &key)
    };
    item.setEnabled(node.enabled);
    if let Some(tooltip) = &node.tooltip {
        item.setToolTip(Some(&NSString::from_str(tooltip)));
    }

    if node.selectable {
        let command = registry
            .command_for(&node.id)
            .expect("selectable AppKit menu node has native command ID");
        // SAFETY: main-thread AppKit call on a menu item owned by this build pass.
        unsafe {
            item.setTag(isize::try_from(command.get()).expect("AppKit NSInteger fits u32"));
            item.setTarget(Some(dispatcher));
        }
        item.setKeyEquivalentModifierMask(appkit_modifiers(
            node.shortcut
                .as_ref()
                .map_or(ShortcutModifiers::empty(), |shortcut| shortcut.modifiers),
        ));
    } else {
        let submenu_title = NSString::from_str(&node.label);
        let submenu = NSMenu::initWithTitle(mtm.alloc(), &submenu_title);
        submenu.setAutoenablesItems(false);
        submenu.setDelegate(Some(ProtocolObject::from_ref(dispatcher)));
        append_menu_nodes(
            &submenu,
            &node.children,
            registry,
            dispatcher,
            mtm,
            menu_ids,
        );
        menu_ids.insert(&*submenu as *const NSMenu as usize, node.id.clone());
        item.setSubmenu(Some(&submenu));
    }
    item
}

fn update_menu_nodes(
    parent: &NSMenu,
    start_index: usize,
    nodes: &[PlatformMenuSnapshotNode],
    registry: &NativeMenuCommandRegistry,
) -> bool {
    for (index, node) in nodes.iter().enumerate() {
        let Some(index) = start_index.checked_add(index) else {
            return false;
        };
        let Ok(index) = isize::try_from(index) else {
            return false;
        };
        let Some(item) = parent.itemAtIndex(index) else {
            return false;
        };
        if node.separator {
            if !item.isSeparatorItem() {
                return false;
            }
            continue;
        }
        if node.provided.is_some() {
            item.setEnabled(node.enabled);
            continue;
        }
        item.setTitle(&NSString::from_str(&node.label));
        item.setEnabled(node.enabled);
        item.setToolTip(
            node.tooltip
                .as_ref()
                .map(|value| NSString::from_str(value))
                .as_deref(),
        );
        if node.selectable {
            let Some(command) = registry.command_for(&node.id) else {
                return false;
            };
            let shortcut = node.shortcut.as_ref();
            item.setTag(isize::try_from(command.get()).expect("AppKit NSInteger fits u32"));
            item.setKeyEquivalent(&NSString::from_str(
                shortcut.map_or("", |value| value.key.as_str()),
            ));
            item.setKeyEquivalentModifierMask(appkit_modifiers(
                shortcut.map_or(ShortcutModifiers::empty(), |value| value.modifiers),
            ));
        } else {
            let Some(submenu) = item.submenu() else {
                return false;
            };
            if !update_menu_nodes(&submenu, 0, &node.children, registry) {
                return false;
            }
        }
    }
    true
}

fn appkit_modifiers(modifiers: ShortcutModifiers) -> NSEventModifierFlags {
    let mut native = NSEventModifierFlags::empty();
    if modifiers.contains(ShortcutModifiers::SHIFT) {
        native |= NSEventModifierFlags::Shift;
    }
    if modifiers.contains(ShortcutModifiers::CONTROL) {
        native |= NSEventModifierFlags::Control;
    }
    if modifiers.contains(ShortcutModifiers::ALT) {
        native |= NSEventModifierFlags::Option;
    }
    if modifiers.contains(ShortcutModifiers::META) {
        native |= NSEventModifierFlags::Command;
    }
    native
}
