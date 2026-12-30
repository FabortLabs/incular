//! Flutter's `RawMenuAnchor`, `RawMenuAnchorGroup` and `MenuController`
//! (`widgets/raw_menu_anchor.dart`): unstyled menus whose overlays the
//! application builds from the anchor's geometry.

use std::{
    cell::{Cell, RefCell},
    marker::PhantomData,
    rc::{Rc, Weak},
};

use incular_animation::scheduler::{add_post_frame_callback, schedule_frame};
use incular_core::{
    ChangeNotifierSubscription, DiagnosticValue, DiagnosticsNode, DiagnosticsProperty, IdGenerator,
    Offset, Rect, Size, reactivity::DependencySource,
};
use incular_gestures::{Action, ActionResult, CommandId, Intent};
use incular_scroll::ScrollController;

use crate::{
    BuildContext, Builder, FocusNode, MediaQuery, OverlayChildLayoutInfo, OverlayPortal, TapRegion,
    TapRegionGroupId, TransientDismissPolicy, TransientPresentation, TransientRole, Widget,
};
use crate::{scroll_aware_image_provider::ScrollableScope, tree::RetainedState};

/// Flutter's `RawMenuOverlayInfo`: what a [`RawMenuAnchor`] overlay
/// builder receives.
#[derive(Clone, Debug, PartialEq)]
pub struct RawMenuOverlayInfo {
    /// The anchor's bounds in the overlay.
    pub anchor_rect: Rect,
    pub overlay_size: Size,
    /// The position [`MenuController::open`] was given, relative to the
    /// anchor.
    pub position: Option<Offset>,
    /// The tap region group the menu tree shares; overlay content wrapped
    /// in a [`TapRegion`] of this group counts as inside the menu.
    pub tap_region_group_id: TapRegionGroupId,
}

type Callback = Rc<dyn Fn()>;
/// `RawMenuAnchor.onOpenRequested`: receives the position and a callback
/// that shows the overlay.
pub type MenuOpenRequested = Rc<dyn Fn(Option<Offset>, Rc<dyn Fn()>)>;
/// `RawMenuAnchor.onCloseRequested`: receives a callback that hides the
/// overlay.
pub type MenuCloseRequested = Rc<dyn Fn(Rc<dyn Fn()>)>;

#[derive(Default)]
struct Callbacks {
    on_open: Option<Callback>,
    on_close: Option<Callback>,
    on_open_requested: Option<MenuOpenRequested>,
    on_close_requested: Option<MenuCloseRequested>,
}

/// One anchor or group in a menu tree.
struct AnchorNode {
    is_group: bool,
    open: Cell<bool>,
    position: Cell<Option<Offset>>,
    parent: RefCell<Weak<AnchorNode>>,
    controller: RefCell<Option<MenuController>>,
    children: RefCell<Vec<Weak<AnchorNode>>>,
    callbacks: RefCell<Callbacks>,
    /// `childFocusNode`: focused when a root overlay anchor opens.
    child_focus_node: RefCell<Option<FocusNode>>,
    /// The view size a root saw at its last build; a change closes it.
    view_size: Cell<Option<Size>>,
    root_overlay: Cell<bool>,
    overlay_changes: RefCell<Option<DependencySource>>,
    scrolling: RefCell<Option<(ScrollController, ChangeNotifierSubscription)>>,
    group_id: u64,
    revision: RefCell<Rc<Cell<u64>>>,
}

impl AnchorNode {
    fn new(is_group: bool, revision: Rc<Cell<u64>>) -> Rc<Self> {
        static NEXT: IdGenerator = IdGenerator::new();
        Rc::new(Self {
            is_group,
            open: Cell::new(false),
            position: Cell::new(None),
            parent: RefCell::new(Weak::new()),
            controller: RefCell::new(None),
            children: RefCell::new(Vec::new()),
            callbacks: RefCell::new(Callbacks::default()),
            child_focus_node: RefCell::new(None),
            view_size: Cell::new(None),
            root_overlay: Cell::new(false),
            overlay_changes: RefCell::new(None),
            scrolling: RefCell::new(None),
            group_id: NEXT.next(),
            revision: RefCell::new(revision),
        })
    }

    fn rebuild(&self) {
        let revision = self.revision.borrow().clone();
        revision.set(revision.get().wrapping_add(1));
    }

    fn parent(&self) -> Option<Rc<Self>> {
        self.parent.borrow().upgrade()
    }

    fn root(self: &Rc<Self>) -> Rc<Self> {
        let mut node = self.clone();
        while let Some(parent) = node.parent() {
            node = parent;
        }
        node
    }

    fn live_children(&self) -> Vec<Rc<Self>> {
        let mut children = self.children.borrow_mut();
        children.retain(|child| child.strong_count() > 0);
        children.iter().filter_map(Weak::upgrade).collect()
    }

    fn resolve_overlay(&self, requested: bool) -> bool {
        let effective =
            self.parent()
                .filter(|parent| !parent.is_group)
                .map_or(requested, |parent| {
                    parent
                        .overlay_changes
                        .borrow_mut()
                        .get_or_insert_with(DependencySource::default)
                        .track();
                    parent.root_overlay.get()
                });
        if self.root_overlay.replace(effective) != effective {
            let current = self.overlay_changes.borrow().clone();
            if let Some(changes) = current {
                changes.notify();
            }
        }
        effective
    }

    /// A group is open while any of its menus is.
    fn is_open(&self) -> bool {
        if self.is_group {
            self.children
                .borrow_mut()
                .retain(|child| child.strong_count() > 0);
            self.children
                .borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .any(|child| child.is_open())
        } else {
            self.open.get()
        }
    }

    fn attach(self: &Rc<Self>, parent: Option<Rc<Self>>) {
        let current = self.parent();
        if current.as_ref().map(Rc::as_ptr) == parent.as_ref().map(Rc::as_ptr) {
            return;
        }
        if let Some(current) = current {
            current
                .children
                .borrow_mut()
                .retain(|child| !std::ptr::eq(child.as_ptr(), Rc::as_ptr(self)));
        }
        if let Some(parent) = &parent {
            parent.children.borrow_mut().push(Rc::downgrade(self));
        }
        *self.parent.borrow_mut() = parent.as_ref().map_or_else(Weak::new, Rc::downgrade);
    }

    /// Replaces the controller's ownership without replacing the retained
    /// menu. Detaching a node must not clear a controller another node owns.
    fn bind_controller(self: &Rc<Self>, controller: &MenuController) {
        let mut bound = self.controller.borrow_mut();
        if bound
            .as_ref()
            .is_some_and(|old| Rc::ptr_eq(&old.anchor, &controller.anchor))
        {
            return;
        }
        if let Some(old) = bound.replace(controller.clone()) {
            let mut anchor = old.anchor.borrow_mut();
            if std::ptr::eq(anchor.as_ptr(), Rc::as_ptr(self)) {
                *anchor = Weak::new();
            }
        }
        *controller.anchor.borrow_mut() = Rc::downgrade(self);
    }

    /// An actual close hides every descendant, regardless of whether it
    /// would defer a direct close request.
    fn close_children(&self) {
        for child in self.live_children() {
            child.close();
        }
    }

    /// Asks each child to run its own close sequence.
    fn request_children_close(&self) {
        for child in self.live_children() {
            child.request_close();
        }
    }

    /// `_childChangedOpenState`: the ancestors' open state may have
    /// changed with this menu's.
    fn child_changed_open_state(&self) {
        let mut ancestor = self.parent();
        while let Some(node) = ancestor {
            node.rebuild();
            ancestor = node.parent();
        }
    }

    /// `_isRootOverlayAnchor`: no anchor above this one shows an overlay.
    fn is_root_overlay_anchor(&self) -> bool {
        self.parent().is_none_or(|parent| parent.is_group)
    }

    /// `_RawMenuAnchorState.open`: an open menu closes before it reopens,
    /// opening closes the open siblings, and a root overlay anchor focuses
    /// its `childFocusNode`.
    fn open(&self, position: Option<Offset>) {
        if self.is_group || self.controller.borrow().is_none() {
            return;
        }
        if self.open.get() {
            self.close();
        }
        if let Some(parent) = self.parent() {
            parent.request_children_close();
        }
        self.position.set(position);
        self.open.set(true);
        self.child_changed_open_state();
        self.rebuild();
        if self.is_root_overlay_anchor() {
            let focus = self.child_focus_node.borrow().clone();
            if let Some(focus) = focus {
                focus.request_focus();
            }
        }
        let on_open = self.callbacks.borrow().on_open.clone();
        if let Some(on_open) = on_open {
            on_open();
        }
    }

    /// `close`: closes the submenus first.
    fn close(&self) {
        if self.is_group {
            self.close_children();
            return;
        }
        if !self.open.get() {
            return;
        }
        self.close_children();
        self.open.set(false);
        self.child_changed_open_state();
        self.rebuild();
        let on_close = self.callbacks.borrow().on_close.clone();
        if let Some(on_close) = on_close {
            on_close();
        }
    }

    /// `requestOpen`: asks `onOpenRequested`, which shows the overlay
    /// when it is ready; without it the menu opens at once.
    fn request_open(self: &Rc<Self>, position: Option<Offset>) {
        let requested = self.callbacks.borrow().on_open_requested.clone();
        match requested {
            Some(requested) => {
                let weak = Rc::downgrade(self);
                requested(
                    position,
                    Rc::new(move || {
                        if let Some(node) = weak.upgrade() {
                            node.open(position);
                        }
                    }),
                );
            }
            None => self.open(position),
        }
    }

    /// `handleOutsideTap`: a tap outside the menu tree closes this menu's
    /// submenus. The menu itself closes only if its overlay asks, as
    /// Flutter's does from a [`TapRegion`] in `tapRegionGroupId`.
    fn handle_outside_tap(&self) {
        if self.is_open() {
            self.request_children_close();
        }
    }

    /// Only roots observe the nearest scroll position and ambient view size.
    fn track_root_dependencies(self: &Rc<Self>, context: &BuildContext<'_>) {
        if self.parent().is_some() {
            self.scrolling.borrow_mut().take();
            return;
        }
        let scroll = context
            .depend_on::<ScrollableScope>()
            .map(|scope| scope.controller().clone());
        let observed = self.scrolling.borrow();
        if observed.as_ref().map(|(controller, _)| controller) != scroll.as_ref() {
            drop(observed);
            let next = scroll.map(|controller| {
                let weak = Rc::downgrade(self);
                let subscription = controller.add_scrolling_listener(move || {
                    if let Some(node) = weak.upgrade().filter(|node| node.is_open()) {
                        if incular_core::reactivity::try_assert_mutation_allowed().is_err() {
                            node.request_close_after_frame();
                        } else {
                            node.request_close();
                        }
                    }
                });
                (controller, subscription)
            });
            self.scrolling.replace(next);
        }
        let size = MediaQuery::maybe_size_of(context).unwrap_or_else(|| context.viewport());
        let previous = self.view_size.replace(Some(size));
        if previous.is_some_and(|previous| previous != size) && self.is_open() {
            self.request_close_after_frame();
        }
    }

    fn request_close_after_frame(self: &Rc<Self>) {
        // User callbacks may mutate state, so don't deliver them in build.
        let node = Rc::downgrade(self);
        add_post_frame_callback(move |_| {
            let Some(node) = node.upgrade().filter(|node| node.is_open()) else {
                return;
            };
            let before = node.revision.borrow().get();
            node.request_close();
            if node.revision.borrow().get() != before {
                schedule_frame();
            }
        });
    }

    /// `requestClose`, through `onCloseRequested` as for opening.
    fn request_close(self: &Rc<Self>) {
        if self.is_group {
            self.request_children_close();
            return;
        }
        let requested = self.callbacks.borrow().on_close_requested.clone();
        match requested {
            Some(requested) => {
                let weak = Rc::downgrade(self);
                requested(Rc::new(move || {
                    if let Some(node) = weak.upgrade() {
                        node.close();
                    }
                }));
            }
            None => self.close(),
        }
        // A deferred parent's request still reaches its existing children.
        self.request_children_close();
    }
}

/// Application-defined open and close behavior on a shared MenuController.
///
/// Each operation may invoke its normal behavior once or consume the
/// request without doing so. Internal anchor-tree dismissal still uses
/// the anchor's normal lifecycle callbacks.
pub trait MenuControllerDelegate: 'static {
    fn open(&self, request: MenuControllerOpen<'_>) {
        request.proceed();
    }

    fn close(&self, request: MenuControllerClose<'_>) {
        request.proceed();
    }
}

/// One call to [MenuController::open], before its default behavior.
pub struct MenuControllerOpen<'a> {
    controller: &'a MenuController,
    position: Option<Offset>,
}

impl MenuControllerOpen<'_> {
    /// The requested position relative to the anchor, if supplied.
    #[must_use]
    pub const fn position(&self) -> Option<Offset> {
        self.position
    }

    /// Opens normally, honoring the anchor's opening callback.
    pub fn proceed(self) {
        let position = self.position;
        self.proceed_at(position);
    }

    /// Opens normally with a replacement position.
    pub fn proceed_at(self, position: Option<Offset>) {
        if let Some(node) = self.controller.node() {
            node.request_open(position);
        }
    }
}

/// One call to [MenuController::close], before its default behavior.
pub struct MenuControllerClose<'a> {
    controller: &'a MenuController,
}

impl MenuControllerClose<'_> {
    /// Closes normally, honoring the anchor's closing callback.
    pub fn proceed(self) {
        if let Some(node) = self.controller.node() {
            node.request_close();
        }
    }
}

/// Flutter's `MenuController`: opens and closes the [`RawMenuAnchor`] or
/// [`RawMenuAnchorGroup`] it is given to. Clones control the same menu.
#[derive(Clone, Default)]
pub struct MenuController {
    anchor: Rc<RefCell<Weak<AnchorNode>>>,
    delegate: Option<Rc<dyn MenuControllerDelegate>>,
}

impl PartialEq for MenuController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.anchor, &other.anchor)
    }
}

impl Eq for MenuController {}

impl MenuController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a controller with overridable programmatic operations.
    /// Clones and inherited lookups share the same delegate.
    #[must_use]
    pub fn with_delegate(delegate: impl MenuControllerDelegate) -> Self {
        Self {
            delegate: Some(Rc::new(delegate)),
            ..Self::default()
        }
    }

    fn node(&self) -> Option<Rc<AnchorNode>> {
        self.anchor.borrow().upgrade()
    }

    /// Whether the menu is open; for a group, whether any of its menus is.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.node().is_some_and(|node| node.is_open())
    }

    /// Opens the menu, at `position` relative to the anchor when given.
    /// Open sibling menus close. A group cannot be opened.
    pub fn open(&self, position: Option<Offset>) {
        let request = MenuControllerOpen {
            controller: self,
            position,
        };
        if let Some(delegate) = &self.delegate {
            delegate.open(request);
        } else {
            request.proceed();
        }
    }

    /// Closes the menu and its submenus; for a group, all of its menus.
    pub fn close(&self) {
        let request = MenuControllerClose { controller: self };
        if let Some(delegate) = &self.delegate {
            delegate.close(request);
        } else {
            request.proceed();
        }
    }

    /// Closes the submenus and leaves this menu open.
    pub fn close_children(&self) {
        let node = self.node();
        debug_assert!(
            node.is_some(),
            "MenuController must be attached (_anchor != null)"
        );
        if let Some(node) = node {
            node.request_children_close();
        }
    }

    /// `MenuController.maybeOf`: reads the nearest controller without
    /// subscribing to menu state or controller replacements.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context
            .find_shared::<AnchorScope>()
            .and_then(|scope| scope.node.controller.borrow().clone())
    }

    /// `MenuController.maybeIsOpenOf`: observes the open state of the
    /// nearest inherited anchor or group, or returns None outside a menu.
    /// Replacing its controller without changing visibility never notifies.
    #[must_use]
    pub fn maybe_is_open_of(context: &BuildContext<'_>) -> Option<bool> {
        context
            .depend_on_shared::<AnchorScope>()
            .map(|scope| scope.open)
    }
}

/// The standard command for dismissing the current scoped UI.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DismissIntent;

/// Flutter's `DismissMenuAction`: dismisses the entire menu tree of the
/// supplied controller, even when it belongs to a nested submenu.
#[derive(Clone)]
pub struct DismissMenuAction {
    controller: MenuController,
}

impl DismissMenuAction {
    #[must_use]
    pub fn new(controller: MenuController) -> Self {
        Self { controller }
    }

    /// A mounted (even currently hidden) anchor enables the action.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.controller.node().is_some()
    }

    /// Requests closure from the root, honoring delays through onCloseRequested.
    #[must_use]
    pub fn invoke(&self) -> ActionResult {
        let Some(node) = self.controller.node() else {
            return ActionResult::Ignored;
        };
        node.root().request_close();
        ActionResult::Handled
    }

    /// Binds the menu to the application's dismissal command in an Actions
    /// registry, without imposing a keyword or trapping its other shortcuts.
    #[must_use]
    pub fn into_action<C: CommandId>(self, intent: impl Into<Intent<C>>) -> Action<C> {
        let check = self.clone();
        Action::with_handler(intent, move |_| self.invoke())
            .enabled_when(move || check.is_enabled())
    }
}

/// The anchor identity and the open state visible to its descendants.
pub(crate) struct AnchorScope {
    node: Rc<AnchorNode>,
    open: bool,
}

impl AnchorScope {
    pub(crate) fn dismiss_if_open(&self) -> bool {
        if !self.open || self.node.controller.borrow().is_none() {
            return false;
        }
        self.node.root().request_close();
        true
    }
}

struct AnchorState {
    node: Rc<AnchorNode>,
    scopes: [Rc<AnchorScope>; 2],
}

impl AnchorState {
    fn new(is_group: bool, revision: Rc<Cell<u64>>) -> Self {
        let node = AnchorNode::new(is_group, revision);
        let scopes = [false, true].map(|open| {
            Rc::new(AnchorScope {
                node: node.clone(),
                open,
            })
        });
        Self { node, scopes }
    }

    fn scope(&self, child: Widget) -> Widget {
        // Shared identity implements updateShouldNotify: only a changed
        // open bit invalidates descendants that deliberately depend on it.
        Widget::shared_environment_scope(
            self.scopes[usize::from(self.node.is_open())].clone(),
            child,
        )
    }
}

impl RetainedState for AnchorState {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.node.revision.borrow_mut() = revision;
    }

    fn dispose(&self) {
        let node = &self.node;
        node.open.set(false);
        node.scrolling.borrow_mut().take();
        if let Some(controller) = node.controller.borrow_mut().take() {
            let mut anchor = controller.anchor.borrow_mut();
            if std::ptr::eq(anchor.as_ptr(), Rc::as_ptr(node)) {
                *anchor = Weak::new();
            }
        }
        node.attach(None);
    }
}

impl Drop for AnchorState {
    fn drop(&mut self) {
        self.dispose();
    }
}

/// Builds the anchor from the context, its controller and the optional child.
pub type RawMenuAnchorChildBuilder =
    Rc<dyn for<'a> Fn(&BuildContext<'a>, &MenuController, Option<Widget>) -> Widget>;
/// Builds the open menu's overlay.
pub type RawMenuAnchorOverlayBuilder =
    Rc<dyn for<'a> Fn(&BuildContext<'a>, &RawMenuOverlayInfo) -> Widget>;

trait MenuDiagnosticObject: PartialEq {
    const NAME: &'static str;
}

impl MenuDiagnosticObject for FocusNode {
    const NAME: &'static str = "FocusNode";
}

impl MenuDiagnosticObject for MenuController {
    const NAME: &'static str = "MenuController";
}

#[derive(PartialEq)]
struct ObjectPresent<T>(PhantomData<fn() -> T>);

impl<T: MenuDiagnosticObject> DiagnosticValue for ObjectPresent<T> {
    const TYPE_NAME: &'static str = T::NAME;

    fn to_diagnostic_json(&self) -> serde_json::Value {
        serde_json::Value::Null
    }

    fn has_json_value(&self) -> bool {
        false
    }

    fn diagnostic_text(&self) -> String {
        T::NAME.to_owned()
    }
}

fn object_flag<T: MenuDiagnosticObject>(name: &str, object: Option<&T>) -> DiagnosticsNode {
    DiagnosticsNode::property(&DiagnosticsProperty::has(
        name,
        object.map(|_| ObjectPresent::<T>(PhantomData)),
    ))
}

/// Flutter's `RawMenuAnchor`: an anchor whose menu overlay the application
/// builds and positions from a [`RawMenuOverlayInfo`]. Anchors built inside
/// an open menu are its submenus: they close with it, and opening one
/// closes its open siblings. Escape closes the whole tree. A tap outside the
/// tree closes the submenus; the overlay closes the menu itself by wrapping
/// its panel in a [`TapRegion`] of [`RawMenuOverlayInfo::tap_region_group_id`]
/// whose `on_tap_outside` calls [`MenuController::close`].
pub struct RawMenuAnchor {
    controller: MenuController,
    overlay_builder: RawMenuAnchorOverlayBuilder,
    builder: Option<RawMenuAnchorChildBuilder>,
    child: Option<Widget>,
    consume_outside_taps: bool,
    use_root_overlay: bool,
    child_focus_node: Option<FocusNode>,
    callbacks: Rc<CallbackSet>,
}

#[derive(Default)]
struct CallbackSet {
    on_open: Option<Callback>,
    on_close: Option<Callback>,
    on_open_requested: Option<MenuOpenRequested>,
    on_close_requested: Option<MenuCloseRequested>,
}

impl RawMenuAnchor {
    #[must_use]
    pub fn new(
        controller: MenuController,
        overlay_builder: impl for<'a> Fn(&BuildContext<'a>, &RawMenuOverlayInfo) -> Widget + 'static,
    ) -> Self {
        Self {
            controller,
            overlay_builder: Rc::new(overlay_builder),
            builder: None,
            child: None,
            consume_outside_taps: false,
            use_root_overlay: false,
            child_focus_node: None,
            callbacks: Rc::new(CallbackSet::default()),
        }
    }

    /// Describes the focus-node and overlay choices without retaining
    /// or exposing the focus node itself.
    #[must_use]
    pub fn diagnostics(&self) -> DiagnosticsNode {
        DiagnosticsNode::new("RawMenuAnchor", "RawMenuAnchor").with_properties(vec![
            object_flag("focusNode", self.child_focus_node.as_ref()),
            DiagnosticsNode::property(&DiagnosticsProperty::flag(
                "useRootOverlay",
                Some(self.use_root_overlay),
                Some("use root overlay"),
                Some("use nearest overlay"),
            )),
        ])
    }

    /// Builds the anchor; without it the anchor is [`Self::child`].
    #[must_use]
    pub fn builder(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, &MenuController, Option<Widget>) -> Widget + 'static,
    ) -> Self {
        self.builder = Some(Rc::new(builder));
        self
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Whether a tap outside the open menu tree reaches nothing else.
    /// Defaults to false.
    #[must_use]
    pub fn consume_outside_taps(mut self, consume: bool) -> Self {
        self.consume_outside_taps = consume;
        self
    }

    /// Targets the outermost manual overlay in this view instead of the
    /// nearest one. Without a manual overlay it also lets a menu escape
    /// its enclosing transient. Submenus use their root menu's choice.
    /// Defaults to false.
    #[must_use]
    pub fn use_root_overlay(mut self, root: bool) -> Self {
        self.use_root_overlay = root;
        self
    }

    /// `childFocusNode`: the node of the widget that takes focus when the
    /// menu opens. A root menu, or one directly in a group, requests it on
    /// opening; without it the anchor does not retain focus.
    #[must_use]
    pub fn child_focus_node(mut self, node: FocusNode) -> Self {
        self.child_focus_node = Some(node);
        self
    }

    fn callbacks_mut(&mut self) -> &mut CallbackSet {
        Rc::get_mut(&mut self.callbacks).expect("callbacks are set before conversion")
    }

    /// Called after the menu opens.
    #[must_use]
    pub fn on_open(mut self, callback: impl Fn() + 'static) -> Self {
        self.callbacks_mut().on_open = Some(Rc::new(callback));
        self
    }

    /// Called after the menu closes.
    #[must_use]
    pub fn on_close(mut self, callback: impl Fn() + 'static) -> Self {
        self.callbacks_mut().on_close = Some(Rc::new(callback));
        self
    }

    /// Called instead of opening; calling the given callback shows the
    /// overlay, so an opening animation can run first or the open can be
    /// refused.
    #[must_use]
    pub fn on_open_requested(
        mut self,
        callback: impl Fn(Option<Offset>, Rc<dyn Fn()>) + 'static,
    ) -> Self {
        self.callbacks_mut().on_open_requested = Some(Rc::new(callback));
        self
    }

    /// Called instead of closing; calling the given callback hides the
    /// overlay, so a closing animation can run first.
    #[must_use]
    pub fn on_close_requested(mut self, callback: impl Fn(Rc<dyn Fn()>) + 'static) -> Self {
        self.callbacks_mut().on_close_requested = Some(Rc::new(callback));
        self
    }

    fn build(&self, state: &AnchorState, context: &BuildContext<'_>) -> Widget {
        let node = &state.node;
        node.attach(
            context
                .depend_on_shared::<AnchorScope>()
                .map(|scope| scope.node.clone()),
        );
        node.bind_controller(&self.controller);
        node.child_focus_node.replace(self.child_focus_node.clone());
        *node.callbacks.borrow_mut() = Callbacks {
            on_open: self.callbacks.on_open.clone(),
            on_close: self.callbacks.on_close.clone(),
            on_open_requested: self.callbacks.on_open_requested.clone(),
            on_close_requested: self.callbacks.on_close_requested.clone(),
        };
        node.track_root_dependencies(context);
        let root = node.root();
        let group = TapRegionGroupId::Numeric(root.group_id);
        let anchor = match &self.builder {
            Some(builder) => {
                let builder = builder.clone();
                let controller = self.controller.clone();
                let child = self.child.clone();
                Builder::new(move |context| builder(context, &controller, child.clone())).into()
            }
            None => self
                .child
                .clone()
                .unwrap_or_else(|| crate::SizedBox::shrink().into()),
        };
        // Every anchor and overlay of the tree is in the root's group, so a
        // tap is outside only when it misses them all.
        let weak = Rc::downgrade(node);
        let anchor = TapRegion::new(anchor)
            .group_id(group.clone())
            .consume_outside_taps(self.consume_outside_taps && root.is_open())
            .on_tap_outside(move |_| {
                if let Some(node) = weak.upgrade() {
                    node.handle_outside_tap();
                }
            });
        let overlay_builder = self.overlay_builder.clone();
        let position = node.position.get();
        let overlay_group = group.clone();
        let presentation = if crate::navigation_scopes::has_measured_overlay(context) {
            TransientPresentation::Overlay
        } else {
            TransientPresentation::Auto
        };
        let portal = OverlayPortal::new(anchor)
            .show(node.open.get())
            .role(TransientRole::Menu)
            .presentation(presentation)
            .root_overlay(node.resolve_overlay(self.use_root_overlay))
            .dismiss_policy(TransientDismissPolicy {
                outside_pointer: false,
                // Escape resolves the nearest open menu in the focus
                // route, rather than closing every window transient.
                escape: false,
                back: false,
                focus_loss: false,
                parent_deactivation: true,
            })
            .overlay_child_bounds_builder(move |context, layout: OverlayChildLayoutInfo| {
                let info = RawMenuOverlayInfo {
                    anchor_rect: layout.anchor_rect,
                    overlay_size: layout.overlay_size,
                    position,
                    tap_region_group_id: overlay_group.clone(),
                };
                overlay_builder(context, &info)
            });
        state.scope(portal.into())
    }
}

impl From<RawMenuAnchor> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RawMenuAnchor) -> Self {
        Widget::retained_builder(
            |revision| AnchorState::new(false, revision),
            move |state, context, _| value.build(state, context),
            false,
        )
    }
}

/// Flutter's `RawMenuAnchorGroup`: groups the anchors below it, as a menu
/// bar does, so that opening one menu closes the others. Its controller
/// reports whether any menu is open and closes them all; it cannot open.
pub struct RawMenuAnchorGroup {
    controller: MenuController,
    child: Widget,
}

impl RawMenuAnchorGroup {
    #[must_use]
    pub fn new(controller: MenuController, child: impl Into<Widget>) -> Self {
        Self {
            controller,
            child: child.into(),
        }
    }

    /// Describes the controller binding without retaining the controller.
    #[must_use]
    pub fn diagnostics(&self) -> DiagnosticsNode {
        DiagnosticsNode::new("RawMenuAnchorGroup", "RawMenuAnchorGroup")
            .with_properties(vec![object_flag("controller", Some(&self.controller))])
    }
}

impl From<RawMenuAnchorGroup> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RawMenuAnchorGroup) -> Self {
        Widget::retained_builder(
            |revision| AnchorState::new(true, revision),
            move |state, context, _| {
                let node = &state.node;
                node.attach(
                    context
                        .depend_on_shared::<AnchorScope>()
                        .map(|scope| scope.node.clone()),
                );
                node.bind_controller(&value.controller);
                node.track_root_dependencies(context);
                let root = node.root();
                // A tap outside the tree closes the group's menus.
                let weak = Rc::downgrade(node);
                let region = TapRegion::new(value.child.clone())
                    .group_id(TapRegionGroupId::Numeric(root.group_id))
                    .on_tap_outside(move |_| {
                        if let Some(node) = weak.upgrade() {
                            node.handle_outside_tap();
                        }
                    });
                state.scope(region.into())
            },
            false,
        )
    }
}
