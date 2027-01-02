//! Flutter's widgets-library context menu vocabulary for selectable and
//! editable text: `ContextMenuButtonType`, `ContextMenuButtonItem`,
//! `TextSelectionToolbarAnchors` and `EditableText.contextMenuBuilder`.
//!
//! The widgets layer only decides *when* a menu is shown and *which* buttons
//! it offers. How it looks is the builder's job; Material and Controls
//! install their own desktop toolbars, while a bare [`EditableText`]
//! (like Flutter's) has no builder and therefore no menu.
//!
//! [`EditableText`]: crate::EditableText

use crate::{
    BuildContext, OverlayPortal, SingleChildLayoutDelegate, SizedBox, Stack, StackFit,
    TransientRole, Widget, tree::RetainedState,
};
use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use std::{
    cell::{Cell, RefCell},
    fmt,
    hash::{Hash, Hasher},
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

struct ActiveContextMenu {
    owner: Weak<()>,
    close: Rc<dyn Fn()>,
}

thread_local! {
    static NEXT_EDITABLE_MENU_PRESENTATION: Cell<u64> = const { Cell::new(1) };
    static ACTIVE_CONTEXT_MENU: RefCell<Option<ActiveContextMenu>> = const { RefCell::new(None) };
}

fn claim_context_menu(owner: &Rc<()>, close: Rc<dyn Fn()>) {
    let owner = Rc::downgrade(owner);
    let previous = ACTIVE_CONTEXT_MENU.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|active| active.owner.ptr_eq(&owner))
        {
            return None;
        }
        slot.replace(ActiveContextMenu { owner, close })
    });
    if let Some(previous) = previous {
        (previous.close)();
    }
}

fn release_context_menu(owner: &Rc<()>) {
    let owner = Rc::downgrade(owner);
    let removed = ACTIVE_CONTEXT_MENU.try_with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|active| active.owner.ptr_eq(&owner))
        {
            slot.take()
        } else {
            None
        }
    });
    drop(removed);
}

type MenuBuilder = Rc<dyn for<'a> Fn(&BuildContext<'a>) -> Widget>;

#[derive(Default)]
struct ContextMenuControllerState {
    owner: Rc<()>,
    revision: Rc<Cell<u64>>,
    builder: RefCell<Option<MenuBuilder>>,
    entry: Cell<u64>,
    on_remove: RefCell<Option<Rc<dyn Fn()>>>,
}

impl ContextMenuControllerState {
    fn invalidate(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
        incular_animation::scheduler::schedule_frame();
    }

    fn remove(&self) -> bool {
        let Some(builder) = self.builder.borrow_mut().take() else {
            return false;
        };
        release_context_menu(&self.owner);
        self.invalidate();
        let callback = self.on_remove.borrow().clone();
        drop(builder);
        if let Some(callback) = callback {
            callback();
        }
        true
    }
}

impl Drop for ContextMenuControllerState {
    fn drop(&mut self) {
        release_context_menu(&self.owner);
    }
}

/// Hosts any widget as the current context menu. A controller's [host](Self::host)
/// supplies the retained overlay and inherited context; only one controller
/// or editable text toolbar is visible on the UI thread at a time.
#[derive(Clone, Default)]
pub struct ContextMenuController(Rc<ContextMenuControllerState>);

impl ContextMenuController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the notification fired when this menu is removed or replaced.
    #[must_use]
    pub fn on_remove(self, callback: impl Fn() + 'static) -> Self {
        self.0.on_remove.replace(Some(Rc::new(callback)));
        self
    }

    /// Keeps the anchor unchanged and attaches the menu's root overlay.
    /// Mount one host per controller.
    #[must_use]
    pub fn host(&self, child: impl Into<Widget>) -> Widget {
        self.host_impl(child.into(), false)
    }

    pub(crate) fn host_view_menu(&self, child: Widget) -> Widget {
        self.host_impl(child, true)
    }

    fn host_impl(&self, child: Widget, view_menu: bool) -> Widget {
        let state = self.0.clone();
        Widget::stateful_builder(state.revision.clone(), move |_| {
            let builder = state.builder.borrow().clone();
            let mut portal = OverlayPortal::new(child.clone())
                .role(TransientRole::ContextMenu)
                .root_overlay(true)
                .show(builder.is_some());
            if let Some(builder) = builder {
                let weak = Rc::downgrade(&state);
                let content: Widget = crate::Builder::new(move |context| builder(context)).into();
                let content = content.with_key(state.entry.get());
                portal = if view_menu {
                    // Its anchor is already in overlay coordinates, so do
                    // not also place the whole builder below the target.
                    portal.overlay_child_bounds_builder(move |_, _| content.clone())
                } else {
                    portal.overlay_child(content)
                }
                .on_dismiss(move |_| {
                    if let Some(state) = weak.upgrade() {
                        state.remove();
                    }
                });
            }
            portal.into()
        })
    }

    /// Shows a menu on the next build. Replacing the builder while open
    /// preserves the existing overlay entry and its retained child state.
    pub fn show(&self, builder: impl for<'a> Fn(&BuildContext<'a>) -> Widget + 'static) {
        let previous = self.0.builder.replace(Some(Rc::new(builder)));
        if previous.is_none() {
            self.0.entry.set(self.0.entry.get().wrapping_add(1));
            let weak = Rc::downgrade(&self.0);
            claim_context_menu(
                &self.0.owner,
                Rc::new(move || {
                    if let Some(state) = weak.upgrade() {
                        state.remove();
                    }
                }),
            );
        }
        self.0.invalidate();
    }

    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.0.builder.borrow().is_some()
    }

    /// Schedules a rebuild of the visible menu, returning false if hidden.
    pub fn mark_needs_build(&self) -> bool {
        if !self.is_shown() {
            return false;
        }
        self.0.invalidate();
        true
    }

    /// Removes only this controller's menu.
    pub fn remove(&self) -> bool {
        self.0.remove()
    }

    /// Removes the current context menu, including a built-in toolbar.
    pub fn remove_any() -> bool {
        let menu = ACTIVE_CONTEXT_MENU.with(|slot| slot.borrow_mut().take());
        if let Some(menu) = menu {
            (menu.close)();
            true
        } else {
            false
        }
    }
}

/// The type of a context menu button, which decides its default label
/// (Flutter's `ContextMenuButtonType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContextMenuButtonType {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Delete,
    LookUp,
    SearchWeb,
    Share,
    LiveTextInput,
    /// A button with an application-supplied label.
    Custom,
}

/// Extensible menu action vocabulary. A new action can fall back to
/// `ContextMenuButtonType::Custom` for legacy callers without losing its kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ContextMenuButtonKind {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Delete,
    LookUp,
    SearchWeb,
    Share,
    LiveTextInput,
    Translate,
    /// A platform-labeled action; the host dismisses it upon completion.
    ProcessText,
    #[default]
    Custom,
}

impl ContextMenuButtonKind {
    /// Flutter's `ContextMenuButtonKind.values`. [`Self::ProcessText`] is an
    /// Incular platform extension and is not listed.
    pub const VALUES: [Self; 11] = [
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::SelectAll,
        Self::Delete,
        Self::LookUp,
        Self::SearchWeb,
        Self::Share,
        Self::LiveTextInput,
        Self::Translate,
        Self::Custom,
    ];

    #[must_use]
    pub const fn from_legacy(button_type: ContextMenuButtonType) -> Self {
        match button_type {
            ContextMenuButtonType::Cut => Self::Cut,
            ContextMenuButtonType::Copy => Self::Copy,
            ContextMenuButtonType::Paste => Self::Paste,
            ContextMenuButtonType::SelectAll => Self::SelectAll,
            ContextMenuButtonType::Delete => Self::Delete,
            ContextMenuButtonType::LookUp => Self::LookUp,
            ContextMenuButtonType::SearchWeb => Self::SearchWeb,
            ContextMenuButtonType::Share => Self::Share,
            ContextMenuButtonType::LiveTextInput => Self::LiveTextInput,
            ContextMenuButtonType::Custom => Self::Custom,
        }
    }

    #[must_use]
    pub const fn legacy_type(self) -> ContextMenuButtonType {
        match self {
            Self::Cut => ContextMenuButtonType::Cut,
            Self::Copy => ContextMenuButtonType::Copy,
            Self::Paste => ContextMenuButtonType::Paste,
            Self::SelectAll => ContextMenuButtonType::SelectAll,
            Self::Delete => ContextMenuButtonType::Delete,
            Self::LookUp => ContextMenuButtonType::LookUp,
            Self::SearchWeb => ContextMenuButtonType::SearchWeb,
            Self::Share => ContextMenuButtonType::Share,
            Self::LiveTextInput => ContextMenuButtonType::LiveTextInput,
            Self::Translate | Self::ProcessText | Self::Custom => ContextMenuButtonType::Custom,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::Copy => "copy",
            Self::Paste => "paste",
            Self::SelectAll => "selectAll",
            Self::Delete => "delete",
            Self::LookUp => "lookUp",
            Self::SearchWeb => "searchWeb",
            Self::Share => "share",
            Self::LiveTextInput => "liveTextInput",
            Self::Translate => "translate",
            Self::ProcessText => "processText",
            Self::Custom => "custom",
        }
    }

    #[must_use]
    pub const fn default_label(self) -> Option<&'static str> {
        match self {
            Self::Translate => Some("Translate"),
            _ => self.legacy_type().default_label(),
        }
    }
}

impl From<ContextMenuButtonType> for ContextMenuButtonKind {
    fn from(button_type: ContextMenuButtonType) -> Self {
        Self::from_legacy(button_type)
    }
}

impl ContextMenuButtonType {
    pub const VALUES: [Self; 10] = [
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::SelectAll,
        Self::Delete,
        Self::LookUp,
        Self::SearchWeb,
        Self::Share,
        Self::LiveTextInput,
        Self::Custom,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        ContextMenuButtonKind::from_legacy(self).name()
    }

    /// The English label Flutter's `DefaultMaterialLocalizations` and
    /// `DefaultCupertinoLocalizations` give this button. `Custom` has none.
    #[must_use]
    pub const fn default_label(self) -> Option<&'static str> {
        Some(match self {
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::SelectAll => "Select all",
            Self::Delete => "Delete",
            Self::LookUp => "Look Up",
            Self::SearchWeb => "Search Web",
            Self::Share => "Share",
            Self::LiveTextInput => "Scan text",
            Self::Custom => return None,
        })
    }
}

impl ContextMenuButtonType {
    /// The catalog keys of this button's label: Flutter's resource name, which
    /// [`WidgetsLocalizations`](crate::WidgetsLocalizations) also reads, and
    /// the older `widgets.` form.
    pub(crate) const fn message_keys(self) -> Option<[&'static str; 2]> {
        Some(match self {
            Self::Cut => ["cutButtonLabel", "widgets.cut_button_label"],
            Self::Copy => ["copyButtonLabel", "widgets.copy_button_label"],
            Self::Paste => ["pasteButtonLabel", "widgets.paste_button_label"],
            Self::SelectAll => ["selectAllButtonLabel", "widgets.select_all_button_label"],
            Self::LookUp => ["lookUpButtonLabel", "widgets.look_up_button_label"],
            Self::SearchWeb => ["searchWebButtonLabel", "widgets.search_web_button_label"],
            Self::Share => ["shareButtonLabel", "widgets.share_button_label"],
            Self::Delete | Self::LiveTextInput | Self::Custom => return None,
        })
    }
}

/// One button of a context menu (Flutter's `ContextMenuButtonItem`).
#[derive(Clone, Default)]
pub struct ContextMenuButtonItem {
    kind: ContextMenuButtonKind,
    /// Overrides the kind's default label. Required for `Custom`.
    pub label: Option<String>,
    /// `None` shows a disabled button.
    pub on_pressed: Option<Rc<dyn Fn()>>,
}

/// Overrides for a copy of a context menu button. Pass a legacy type to
/// `kind` with `.into()`; one canonical kind avoids conflicting aliases.
#[derive(Default)]
pub struct ContextMenuButtonItemUpdate {
    pub kind: Option<ContextMenuButtonKind>,
    pub label: Option<String>,
    pub on_pressed: Option<Rc<dyn Fn()>>,
}

impl ContextMenuButtonItem {
    #[must_use]
    pub fn new(kind: impl Into<ContextMenuButtonKind>, on_pressed: impl Fn() + 'static) -> Self {
        Self {
            kind: kind.into(),
            label: None,
            on_pressed: Some(Rc::new(on_pressed)),
        }
    }

    /// A disabled button with the supplied kind or legacy type.
    #[must_use]
    pub fn disabled(kind: impl Into<ContextMenuButtonKind>) -> Self {
        Self {
            kind: kind.into(),
            ..Self::default()
        }
    }

    /// A `Custom` button with its own label.
    #[must_use]
    pub fn custom(label: impl Into<String>, on_pressed: impl Fn() + 'static) -> Self {
        Self {
            kind: ContextMenuButtonKind::Custom,
            label: Some(label.into()),
            on_pressed: Some(Rc::new(on_pressed)),
        }
    }

    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    #[must_use]
    pub const fn kind(&self) -> ContextMenuButtonKind {
        self.kind
    }

    /// Legacy button type. New kinds without an equivalent report `Custom`.
    #[must_use]
    pub const fn button_type(&self) -> ContextMenuButtonType {
        self.kind.legacy_type()
    }

    #[must_use]
    pub fn copy_with(&self, update: ContextMenuButtonItemUpdate) -> Self {
        Self {
            kind: update.kind.unwrap_or(self.kind),
            label: update.label.or_else(|| self.label.clone()),
            on_pressed: update.on_pressed.or_else(|| self.on_pressed.clone()),
        }
    }

    /// The label to show: the explicit one, else the type's default.
    #[must_use]
    pub fn resolved_label(&self) -> String {
        self.label
            .clone()
            .or_else(|| self.kind.default_label().map(str::to_owned))
            .unwrap_or_default()
    }

    /// Runs the button's callback, if it has one.
    pub fn press(&self) {
        if let Some(on_pressed) = &self.on_pressed {
            on_pressed();
        }
    }
}

impl fmt::Debug for ContextMenuButtonItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContextMenuButtonItem")
            .field("kind", &self.kind)
            .field("label", &self.label)
            .field("enabled", &self.on_pressed.is_some())
            .finish()
    }
}

impl PartialEq for ContextMenuButtonItem {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.label == other.label
            && crate::util::same_rc(&self.on_pressed, &other.on_pressed)
    }
}

impl Eq for ContextMenuButtonItem {}

impl Hash for ContextMenuButtonItem {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.label.hash(state);
        self.on_pressed
            .as_ref()
            .map(|callback| Rc::as_ptr(callback).cast::<()>())
            .hash(state);
    }
}

/// Where a text selection toolbar points, in the overlay's coordinates
/// (Flutter's `TextSelectionToolbarAnchors`). A secondary click anchors at
/// the click with no secondary anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionToolbarAnchors {
    pub primary_anchor: Offset,
    pub secondary_anchor: Option<Offset>,
}

impl TextSelectionToolbarAnchors {
    #[must_use]
    pub const fn at(primary_anchor: Offset) -> Self {
        Self {
            primary_anchor,
            secondary_anchor: None,
        }
    }
}

/// What a context menu builder receives: Flutter passes the
/// `EditableTextState` and builders read `contextMenuAnchors` and
/// `contextMenuButtonItems` from it.
#[derive(Clone)]
pub struct TextContextMenu {
    pub anchors: TextSelectionToolbarAnchors,
    pub button_items: Vec<ContextMenuButtonItem>,
    spell_check_span: Option<incular_platform::SuggestionSpan>,
    hide: Rc<dyn Fn()>,
    owner: Weak<TextContextMenuState>,
}

impl TextContextMenu {
    #[doc(hidden)]
    #[must_use]
    pub fn new(
        anchors: TextSelectionToolbarAnchors,
        button_items: Vec<ContextMenuButtonItem>,
        hide: Rc<dyn Fn()>,
    ) -> Self {
        Self {
            anchors,
            button_items,
            spell_check_span: None,
            hide,
            owner: Weak::new(),
        }
    }

    /// The field menu state this presentation belongs to.
    pub(crate) fn owner(&self) -> Weak<TextContextMenuState> {
        self.owner.clone()
    }

    /// The misspelled range and replacements for a suggestions toolbar.
    #[must_use]
    pub fn spell_check_span(&self) -> Option<&incular_platform::SuggestionSpan> {
        self.spell_check_span.as_ref()
    }

    /// Closes the menu (`EditableTextState.hideToolbar`).
    pub fn hide(&self) {
        (self.hide)();
    }
}

impl fmt::Debug for TextContextMenu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextContextMenu")
            .field("anchors", &self.anchors)
            .field("button_items", &self.button_items)
            .finish_non_exhaustive()
    }
}

/// Flutter's `EditableTextContextMenuBuilder`. The returned widget fills
/// the overlay and positions itself from [`TextContextMenu::anchors`], as
/// Flutter's toolbars do with `CustomSingleChildLayout`.
pub type EditableTextContextMenuBuilder =
    Rc<dyn for<'a> Fn(&BuildContext<'a>, &TextContextMenu) -> Widget>;

/// The visible menu of one editable or selectable text element. The runtime
/// opens it on a secondary click; the menu's own buttons and outside clicks
/// close it.
#[doc(hidden)]
pub struct TextContextMenuState {
    owner: Rc<()>,
    menu: RefCell<Option<Rc<TextContextMenu>>>,
    revision: RefCell<Rc<Cell<u64>>>,
    incarnation: Cell<u64>,
    disposed: Cell<bool>,
    system_menu: RefCell<Option<crate::SystemContextMenuRequest>>,
    pending_spell_suggestions: RefCell<Option<Arc<AtomicBool>>>,
}

impl RetainedState for TextContextMenuState {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.disposed.set(true);
        self.cancel_spell_suggestions();
        // A captured menu state may outlive the portal. Retire ownership
        // immediately without scheduling a repaint of a disposed owner.
        self.menu.borrow_mut().take();
        release_context_menu(&self.owner);
    }

    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.revision.borrow_mut() = revision;
    }
}

impl Drop for TextContextMenuState {
    fn drop(&mut self) {
        self.cancel_spell_suggestions();
        release_context_menu(&self.owner);
    }
}

impl TextContextMenuState {
    pub(crate) fn new(revision: Rc<Cell<u64>>) -> Self {
        Self {
            owner: Rc::new(()),
            menu: RefCell::new(None),
            revision: RefCell::new(revision),
            incarnation: Cell::new(0),
            disposed: Cell::new(false),
            system_menu: RefCell::new(None),
            pending_spell_suggestions: RefCell::new(None),
        }
    }

    /// The native menu a mounted [`SystemContextMenu`](crate::SystemContextMenu)
    /// in this field's toolbar asks for.
    #[doc(hidden)]
    #[must_use]
    pub fn system_context_menu_request(&self) -> Option<crate::SystemContextMenuRequest> {
        self.system_menu.borrow().clone()
    }

    pub(crate) fn request_system_context_menu(&self, request: crate::SystemContextMenuRequest) {
        let mut current = self.system_menu.borrow_mut();
        if current.as_ref() != Some(&request) {
            *current = Some(request);
        }
    }

    pub(crate) fn withdraw_system_context_menu(&self, mount: u64) {
        let mut current = self.system_menu.borrow_mut();
        if current
            .as_ref()
            .is_some_and(|request| request.mount == mount)
        {
            *current = None;
        }
    }

    fn bump(&self) {
        let revision = self.revision.borrow().clone();
        revision.set(revision.get().wrapping_add(1));
    }

    /// Whether the menu is showing.
    #[must_use]
    pub fn is_showing(&self) -> bool {
        self.menu.borrow().is_some()
    }

    /// Shows `button_items` at `anchors`, replacing any open menu. Each
    /// editing button closes the menu before running its callback. Mobile
    /// dictionary, search, and share actions leave the menu in place.
    /// Returns false when there is nothing to show.
    pub fn show(
        self: &Rc<Self>,
        anchors: TextSelectionToolbarAnchors,
        button_items: Vec<ContextMenuButtonItem>,
    ) -> bool {
        if button_items.is_empty() {
            return self.hide();
        }
        self.show_menu(anchors, button_items, None)
    }

    /// Opens the editable custom builder even when there are no default
    /// editing actions. A builder may provide its own content entirely.
    #[doc(hidden)]
    pub fn show_editable(
        self: &Rc<Self>,
        anchors: TextSelectionToolbarAnchors,
        button_items: Vec<ContextMenuButtonItem>,
    ) -> bool {
        self.show_menu(anchors, button_items, None)
    }

    /// Shows a spell-check toolbar using the same retained selection portal.
    pub fn show_spell_check(
        self: &Rc<Self>,
        anchors: TextSelectionToolbarAnchors,
        button_items: Vec<ContextMenuButtonItem>,
        span: incular_platform::SuggestionSpan,
    ) -> bool {
        self.show_menu(anchors, button_items, Some(span))
    }

    /// Token for a visible editable toolbar. Deferred host results must
    /// not act on a dismissed or newer presentation (even of the same field).
    #[doc(hidden)]
    pub fn editable_presentation(&self) -> Option<u64> {
        self.menu
            .borrow()
            .as_ref()
            .filter(|menu| menu.spell_check_span.is_none())
            .map(|_| self.incarnation.get())
    }

    fn cancel_spell_suggestions(&self) {
        if let Some(flag) = self.pending_spell_suggestions.borrow_mut().take() {
            flag.store(true, Ordering::Release);
        }
    }

    /// The dedicated presentation and cancellation token for a lazy spelling
    /// menu request. A dismissed or replaced menu cancels the native work.
    #[doc(hidden)]
    pub fn begin_spell_suggestions(&self) -> Option<(u64, Arc<AtomicBool>)> {
        let presentation = self.spell_presentation()?;
        self.cancel_spell_suggestions();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.pending_spell_suggestions
            .replace(Some(cancelled.clone()));
        Some((presentation, cancelled))
    }

    #[doc(hidden)]
    pub fn spell_presentation(&self) -> Option<u64> {
        self.is_spell_check_showing()
            .then(|| self.incarnation.get())
    }

    /// Whether the open toolbar is for spelling rather than editing commands.
    #[must_use]
    pub fn is_spell_check_showing(&self) -> bool {
        self.menu
            .borrow()
            .as_ref()
            .is_some_and(|menu| menu.spell_check_span.is_some())
    }

    fn show_menu(
        self: &Rc<Self>,
        anchors: TextSelectionToolbarAnchors,
        button_items: Vec<ContextMenuButtonItem>,
        spell_check_span: Option<incular_platform::SuggestionSpan>,
    ) -> bool {
        if self.disposed.get() {
            return false;
        }
        self.cancel_spell_suggestions();
        let incarnation = NEXT_EDITABLE_MENU_PRESENTATION.with(|next| {
            let id = next.get();
            next.set(id.wrapping_add(1));
            id
        });
        self.incarnation.set(incarnation);
        let spelling = spell_check_span.is_some();
        let weak = Rc::downgrade(self);
        let hide: Rc<dyn Fn()> = Rc::new({
            let weak = weak.clone();
            move || {
                if let Some(state) = weak.upgrade()
                    && (!spelling || state.incarnation.get() == incarnation)
                {
                    state.hide();
                }
            }
        });
        let button_items = button_items
            .into_iter()
            .map(|item| {
                let Some(on_pressed) = item.on_pressed.clone() else {
                    return item;
                };
                let hide = hide.clone();
                let weak = weak.clone();
                let defer_hide = matches!(
                    item.kind(),
                    ContextMenuButtonKind::LookUp
                        | ContextMenuButtonKind::SearchWeb
                        | ContextMenuButtonKind::Share
                        | ContextMenuButtonKind::ProcessText
                );
                ContextMenuButtonItem {
                    on_pressed: Some(Rc::new(move || {
                        // Retained callbacks cannot edit or send text on behalf
                        // of a dismissed or replaced menu.
                        if spelling || defer_hide {
                            let current = weak.upgrade().is_some_and(|state| {
                                state.incarnation.get() == incarnation
                                    && if spelling {
                                        state.is_spell_check_showing()
                                    } else {
                                        state.is_showing()
                                    }
                            });
                            if !current {
                                return;
                            }
                        }
                        if spelling || !defer_hide {
                            hide();
                        }
                        on_pressed();
                    })),
                    ..item
                }
            })
            .collect();
        *self.menu.borrow_mut() = Some(Rc::new(TextContextMenu {
            anchors,
            button_items,
            spell_check_span,
            hide,
            owner: weak.clone(),
        }));
        claim_context_menu(
            &self.owner,
            Rc::new(move || {
                if let Some(state) = weak.upgrade() {
                    state.hide();
                }
            }),
        );
        self.bump();
        true
    }

    /// Closes the menu. Returns whether one was showing.
    pub fn hide(&self) -> bool {
        self.cancel_spell_suggestions();
        let menu = self.menu.borrow_mut().take();
        if menu.is_some() {
            release_context_menu(&self.owner);
            self.bump();
            incular_animation::scheduler::schedule_frame();
        }
        menu.is_some()
    }

    /// The open menu.
    #[must_use]
    pub fn menu(&self) -> Option<TextContextMenu> {
        self.menu.borrow().as_deref().cloned()
    }
}

/// Lays `child` out unchanged. A zero-size portal beside it presents the
/// builder's menu while `state` shows one. The child's position
/// in the tree never depends on whether the menu is open, so an editor keeps
/// its element (focus, scroll offset, composition) when the menu toggles.
pub(crate) fn with_text_context_menu(
    child: impl Fn(Rc<TextContextMenuState>) -> Widget + 'static,
    builder: EditableTextContextMenuBuilder,
) -> Widget {
    with_editable_toolbars(child, Some(builder), None)
}

pub(crate) fn with_editable_toolbars(
    child: impl Fn(Rc<TextContextMenuState>) -> Widget + 'static,
    context_builder: Option<EditableTextContextMenuBuilder>,
    spell_builder: Option<EditableTextContextMenuBuilder>,
) -> Widget {
    Widget::retained_builder(
        TextContextMenuState::new,
        move |state, _, _| {
            let portal =
                editable_toolbar_portal(state, context_builder.as_ref(), spell_builder.as_ref());
            let child = std::iter::once(child(state.clone()));
            Stack::new(child.chain(portal.zero_sized_while_shown()))
                .fit(StackFit::Passthrough)
                .clip_behavior(incular_config::Clip::None)
                .into()
        },
        false,
    )
}

/// Identifies a hit inside the toolbar itself, not the full overlay host.
pub(crate) struct TextToolbarSurface;

pub(crate) fn editable_toolbar_portal(
    state: &Rc<TextContextMenuState>,
    context_builder: Option<&EditableTextContextMenuBuilder>,
    spell_builder: Option<&EditableTextContextMenuBuilder>,
) -> OverlayPortal {
    let menu_and_builder = state.menu.borrow().clone().and_then(|menu| {
        let builder = if menu.spell_check_span.is_some() {
            spell_builder
        } else {
            context_builder
        };
        builder.map(|builder| (menu, builder.clone()))
    });
    let mut portal = OverlayPortal::new(SizedBox::shrink())
        .role(TransientRole::ContextMenu)
        .show(menu_and_builder.is_some());
    // The dismiss hook and overlay are only needed while the menu
    // shows; a hidden menu costs a field no closures per build.
    if let Some((menu, builder)) = menu_and_builder {
        let weak = Rc::downgrade(state);
        portal = portal
            .on_dismiss(move |_| {
                if let Some(state) = weak.upgrade() {
                    state.hide();
                }
            })
            .anchor_rect(Rect::from_origin_size(
                menu.anchors.primary_anchor,
                Size::ZERO,
            ));
        // Flutter `_SelectionToolbarWrapper`: a press on the menu is
        // inside the field's tap region. Retain one actual Builder
        // so portal placement does not rebuild unaltered artwork.
        let content = Widget::from(crate::Builder::new(move |context| {
            Widget::environment_scope(
                TextToolbarSurface,
                crate::TextFieldTapRegion::new(builder(context, &menu)).into(),
            )
        }));
        portal = portal.overlay_child_bounds_builder(move |_, _| content.clone());
    }
    portal
}

/// Flutter's `DesktopTextSelectionToolbarLayoutDelegate`: the toolbar's
/// top-left corner sits at the anchor, shifted back inside the overlay when
/// it would overhang the right or bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesktopTextSelectionToolbarLayoutDelegate {
    pub anchor: Offset,
}

impl SingleChildLayoutDelegate for DesktopTextSelectionToolbarLayoutDelegate {
    fn get_constraints_for_child(&self, constraints: Constraints) -> Constraints {
        constraints.loosen()
    }

    fn get_position_for_child(&self, size: Size, child_size: Size) -> Offset {
        let overhang_x = self.anchor.x + child_size.width - size.width;
        let overhang_y = self.anchor.y + child_size.height - size.height;
        Offset::new(
            if overhang_x > 0.0 {
                self.anchor.x - overhang_x
            } else {
                self.anchor.x
            },
            if overhang_y > 0.0 {
                self.anchor.y - overhang_y
            } else {
                self.anchor.y
            },
        )
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self.anchor != old.anchor
    }
}

/// Flutter's `TextSelectionToolbarLayoutDelegate`, the touch toolbars'
/// placement: centered on `anchor_above` when the toolbar fits above it,
/// otherwise on `anchor_below`, and moved sideways to stay inside the
/// overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionToolbarLayoutDelegate {
    /// Where the toolbar's bottom center goes when it fits above.
    pub anchor_above: Offset,
    /// Where the toolbar's top center goes otherwise.
    pub anchor_below: Offset,
    /// Whether the toolbar goes above; `None` decides by whether its height
    /// fits above `anchor_above`.
    pub fits_above: Option<bool>,
}

impl TextSelectionToolbarLayoutDelegate {
    /// Flutter `centerOn`: `width` centered on `position`, kept in
    /// `0..max`.
    #[must_use]
    pub fn center_on(position: f32, width: f32, max: f32) -> f32 {
        if position - width / 2.0 < 0.0 {
            0.0
        } else if position + width / 2.0 > max {
            max - width
        } else {
            position - width / 2.0
        }
    }
}

impl SingleChildLayoutDelegate for TextSelectionToolbarLayoutDelegate {
    fn get_constraints_for_child(&self, constraints: Constraints) -> Constraints {
        constraints.loosen()
    }

    fn get_position_for_child(&self, size: Size, child_size: Size) -> Offset {
        let fits_above = self
            .fits_above
            .unwrap_or(self.anchor_above.y >= child_size.height);
        let anchor = if fits_above {
            self.anchor_above
        } else {
            self.anchor_below
        };
        Offset::new(
            Self::center_on(anchor.x, child_size.width, size.width),
            if fits_above {
                (anchor.y - child_size.height).max(0.0)
            } else {
                anchor.y
            },
        )
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}
