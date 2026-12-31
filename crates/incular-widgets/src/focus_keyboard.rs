//! Focus, focus traversal, and raw keyboard listener widgets.

use std::rc::Rc;

use incular_core::KeyboardEvent;
pub use incular_gestures::{
    Action, ActionContext, ActionDispatchInvocation, ActionDispatcher, ActionInvocationPhase,
    ActionOutput, ActionOverrideIntentError, ActionOverrideInvocation, ActionResult, Actions,
    CallbackAction, Command, CommandId, FocusBehavior, FocusManager, FocusNode, FocusOrder,
    FocusScopeNode, FocusScopeSubscription, FocusTraversalPolicy, FocusTraversalPolicyKind, Intent,
    KeyEventResult, LockState, LogicalKeySet, LogicalShortcutKey, OrderedTraversalPolicy,
    ReadingOrderTraversalPolicy, ScopedActionDispatcher, ShortcutActivator, ShortcutKey,
    ShortcutManager, ShortcutTrigger, Shortcuts, SingleActivator, UnfocusDisposition,
    VoidCallbackAction, VoidCallbackIntent, WidgetOrderTraversalPolicy,
};

use crate::{Widget, WidgetKind};

/// Suppresses an enclosing shortcut and consumes the key in WidgetsApp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DoNothingIntent;

/// Suppresses an enclosing shortcut but hands the key to the native host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DoNothingAndStopPropagationIntent;

/// A no-op that can shadow any command without changing focus or editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoNothingAction {
    consumes_key: bool,
}

impl Default for DoNothingAction {
    fn default() -> Self {
        Self::new(true)
    }
}

impl DoNothingAction {
    #[must_use]
    pub const fn new(consumes_key: bool) -> Self {
        Self { consumes_key }
    }

    #[must_use]
    pub fn bind<C: CommandId>(self, command: C) -> Action<C> {
        Action::new(command, || {}).with_key_consumption(self.consumes_key)
    }
}

/// A required action lookup found no mapping in any enclosing scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("no enclosing action maps command type {command_type}")]
pub struct ActionLookupError {
    pub command_type: &'static str,
}

/// Supplies an inherited command-to-action mapping without claiming focus.
///
/// Commands resolved from its descendants use the nearest mapping. An
/// absent mapping falls through to an ancestor, while a disabled action
/// still shadows the same command in outer scopes.
#[derive(Clone)]
pub struct ActionScope {
    actions: Rc<incular_gestures::ErasedActionScope>,
    child: Widget,
}

impl ActionScope {
    #[must_use]
    pub fn new<C: CommandId>(actions: Rc<Actions<C>>, child: impl Into<Widget>) -> Self {
        Self::from_erased(
            incular_gestures::ErasedActionScope::from_actions(actions),
            child.into(),
        )
    }

    pub(crate) fn from_erased(
        actions: Rc<incular_gestures::ErasedActionScope>,
        child: Widget,
    ) -> Self {
        Self { actions, child }
    }

    /// Describes the explicit dispatcher and the effective typed action map.
    #[must_use]
    pub fn debug_properties(&self) -> Vec<incular_core::DiagnosticsNode> {
        self.actions.debug_properties()
    }

    /// Installs an explicit dispatcher for this scope and descendants with
    /// mappings but no nearer dispatcher.
    #[must_use]
    pub fn dispatcher(mut self, dispatcher: Rc<ScopedActionDispatcher>) -> Self {
        self.actions = self.actions.with_dispatcher(dispatcher);
        self
    }
}

impl From<ActionScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(scope: ActionScope) -> Self {
        Widget::from_kind(WidgetKind::Gesture {
            behavior: crate::gestures::HitTestBehavior::DeferToChild,
            callbacks: Box::new(incular_gestures::GestureCallbacks {
                action_scope: Some(scope.actions),
                ..Default::default()
            }),
            child: scope.child,
        })
    }
}

/// Installs key-to-command bindings without supplying actions or claiming focus.
/// The actions and dispatcher are looked up from the focused descendant.
#[derive(Clone)]
pub struct ShortcutScope {
    shortcuts: Rc<incular_gestures::ErasedShortcutScope>,
    include_semantics: bool,
    debug_label: Option<Rc<str>>,
    #[cfg(debug_assertions)]
    debug_bindings: Option<Rc<super::shortcut_scope_diagnostics::ReadBindings>>,
    child: Widget,
}

impl ShortcutScope {
    #[must_use]
    pub fn new<C: CommandId>(shortcuts: Rc<Shortcuts<C>>, child: impl Into<Widget>) -> Self {
        let scope = Self::from_erased(shortcuts.erased_scope(), child.into());
        #[cfg(debug_assertions)]
        let scope =
            scope.with_binding_inspector(move || (None, shortcuts.describe_activator_bindings()));
        scope
    }

    /// Installs an externally managed mapping. Changing its bindings does
    /// not remount this focus boundary or its child.
    #[must_use]
    pub fn manager<C: CommandId>(manager: ShortcutManager<C>, child: impl Into<Widget>) -> Self {
        let scope = Self::from_erased(manager.erased_scope(), child.into());
        #[cfg(debug_assertions)]
        let scope = scope.with_binding_inspector(move || {
            let (id, bindings) = manager.describe_bindings();
            (Some(id), bindings)
        });
        scope
    }

    /// Combines two typed maps without forcing unrelated intents into one
    /// application enum. The primary map has precedence on matching keys.
    #[must_use]
    pub fn combine<A: CommandId, B: CommandId>(
        primary: Rc<Shortcuts<A>>,
        fallback: Rc<Shortcuts<B>>,
        child: impl Into<Widget>,
    ) -> Self {
        let scope = Self::from_erased(
            incular_gestures::ErasedShortcutScope::from_shared_shortcut_sets(
                primary.clone(),
                fallback.clone(),
            ),
            child.into(),
        );
        #[cfg(debug_assertions)]
        let scope = scope.with_binding_inspector(move || {
            let mut bindings = primary.describe_activator_bindings();
            let seen: std::collections::HashSet<_> = bindings
                .iter()
                .map(|binding| binding.activator.clone())
                .collect();
            bindings.extend(
                fallback
                    .describe_activator_bindings()
                    .into_iter()
                    .filter(|binding| !seen.contains(&binding.activator)),
            );
            (None, bindings)
        });
        scope
    }

    pub(crate) fn from_erased(
        shortcuts: Rc<incular_gestures::ErasedShortcutScope>,
        child: Widget,
    ) -> Self {
        Self {
            shortcuts,
            include_semantics: true,
            debug_label: None,
            #[cfg(debug_assertions)]
            debug_bindings: None,
            child,
        }
    }

    /// Sets the diagnostic suffix for the passive focus boundary.
    #[must_use]
    pub fn debug_label(mut self, label: impl AsRef<str>) -> Self {
        self.debug_label = Some(Rc::from(label.as_ref()));
        self
    }

    #[cfg(debug_assertions)]
    fn with_binding_inspector(
        mut self,
        inspect: impl Fn() -> super::shortcut_scope_diagnostics::ShortcutInspection + 'static,
    ) -> Self {
        self.debug_bindings = Some(Rc::new(inspect));
        self
    }

    /// Debug properties of the effective shortcut map and any external manager.
    #[must_use]
    pub fn debug_properties(&self) -> Vec<incular_core::DiagnosticsNode> {
        #[cfg(debug_assertions)]
        {
            let snapshot = self
                .debug_bindings
                .as_ref()
                .map(|inspect| inspect())
                .unwrap_or_default();
            super::shortcut_scope_diagnostics::properties(self.debug_label.as_deref(), snapshot)
        }
        #[cfg(not(debug_assertions))]
        Vec::new()
    }

    /// Controls the passive accessibility annotation, not keyboard routing.
    #[must_use]
    pub fn include_semantics(mut self, include: bool) -> Self {
        self.include_semantics = include;
        self
    }
}

impl From<ShortcutScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(scope: ShortcutScope) -> Self {
        passive_shortcut_boundary(
            scope.child,
            incular_gestures::GestureCallbacks {
                shortcut_scope: Some(scope.shortcuts),
                ..Default::default()
            },
            Some(scope.debug_label.map_or_else(
                || Rc::from("Shortcuts"),
                |label| Rc::from(format!("Shortcuts: {label}")),
            )),
            false,
            scope.include_semantics,
        )
    }
}

/// All shortcut wrappers are focus ancestors, but never take primary focus.
pub(crate) fn passive_shortcut_boundary(
    child: Widget,
    mut callbacks: incular_gestures::GestureCallbacks,
    label: Option<Rc<str>>,
    skip_traversal: bool,
    include_semantics: bool,
) -> Widget {
    callbacks.owned_focus_permission = Some(false);
    callbacks.focus_debug_label = label;
    callbacks.annotates_focus = true;
    callbacks.include_semantics = false;
    callbacks.focus_node_widget_properties = Some(incular_gestures::FocusNodeWidgetProperties {
        skip_traversal: Some(skip_traversal),
        ..Default::default()
    });
    let widget = Widget::from_kind(WidgetKind::Gesture {
        behavior: crate::gestures::HitTestBehavior::DeferToChild,
        callbacks: Box::new(callbacks),
        child,
    });
    if include_semantics {
        crate::Semantics::new(widget).focusable(false).into()
    } else {
        widget
    }
}

/// A widget that manages keyboard focus for a subtree.
#[derive(Clone)]
pub struct Focus {
    node: Option<FocusNode>,
    parent_node: Option<FocusNode>,
    autofocus: bool,
    can_request_focus: Option<bool>,
    skip_traversal: Option<bool>,
    descendants_are_focusable: Option<bool>,
    descendants_are_traversable: Option<bool>,
    use_external_properties: bool,
    include_semantics: bool,
    on_key_event: Option<incular_gestures::FocusKeyEventHandler>,
    on_raw_key: Option<incular_gestures::FocusRawKeyEventHandler>,
    on_focus_change: Option<Rc<dyn Fn(bool)>>,
    child: Option<Widget>,
}

impl Default for Focus {
    fn default() -> Self {
        Self {
            node: None,
            parent_node: None,
            autofocus: false,
            can_request_focus: None,
            skip_traversal: None,
            descendants_are_focusable: None,
            descendants_are_traversable: None,
            use_external_properties: false,
            include_semantics: true,
            on_key_event: None,
            on_raw_key: None,
            on_focus_change: None,
            child: None,
        }
    }
}

impl Focus {
    /// Creates a Focus boundary wrapping a child widget.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            ..Self::default()
        }
    }

    /// Attaches an external [`FocusNode`].
    #[must_use]
    pub fn node(mut self, node: FocusNode) -> Self {
        self.node = Some(node);
        self.use_external_properties = false;
        self
    }

    /// Wraps a node without replacing its callbacks or focus permissions.
    #[must_use]
    pub fn with_external_focus_node(child: impl Into<Widget>, node: FocusNode) -> Self {
        Self {
            node: Some(node),
            use_external_properties: true,
            ..Self::new(child)
        }
    }

    /// Uses an explicit parent in the mounted focus tree rather than the
    /// nearest ancestor supplied by the widget tree.
    #[must_use]
    pub fn parent_node(mut self, parent: impl Into<Option<FocusNode>>) -> Self {
        self.parent_node = parent.into();
        self
    }

    /// Requests focus once if enabled on mount or on a retained update.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Returns the nearest enclosing Focus node, not including this element.
    /// Searches stop at the nearest FocusScope; set `scope_ok` to allow that
    /// scope's own node. This retained-tree query does not subscribe to changes.
    #[must_use]
    pub fn maybe_of(
        tree: &crate::tree::WidgetTree,
        element: crate::tree::ElementId,
        scope_ok: bool,
    ) -> Option<FocusNode> {
        let mut ancestor = tree.parent(element);
        while let Some(id) = ancestor {
            if let Some(node) = tree.focus_boundary_at(id) {
                return (scope_ok || node.scope_owner().is_none()).then(|| node.clone());
            }
            ancestor = tree.parent(id);
        }
        None
    }

    /// Resolves the nearest enclosing node with the same scope rules as
    /// [`Self::maybe_of`].
    ///
    /// # Panics
    ///
    /// Panics when there is no eligible enclosing Focus boundary.
    #[must_use]
    pub fn of(
        tree: &crate::tree::WidgetTree,
        element: crate::tree::ElementId,
        scope_ok: bool,
    ) -> FocusNode {
        Self::maybe_of(tree, element, scope_ok).expect("no enclosing Focus boundary")
    }

    /// Resolves the nearest enclosing `Focus` or `FocusScope` during a build.
    ///
    /// Like Flutter's `Focus.maybeOf`, this stops at the first scope even
    /// when `scope_ok` is false. A dependent lookup rebuilds this consumer
    /// when that boundary is replaced or its node reports a focus change.
    /// A nondependent lookup does not subscribe on its own.
    #[must_use]
    pub fn maybe_of_context(
        context: &crate::BuildContext<'_>,
        scope_ok: bool,
        create_dependency: bool,
    ) -> Option<FocusNode> {
        use crate::tree::InheritedFocusNode;
        let boundary: InheritedFocusNode = if create_dependency {
            context.depend_on()
        } else {
            context.find()
        }?;
        let node = boundary.0;
        if create_dependency {
            // Read under the same reactive scope as the inherited lookup.
            // Even an excluded scope is the boundary observed by Flutter.
            let _ = node.has_focus();
        }
        (scope_ok || node.scope_owner().is_none()).then_some(node)
    }

    /// Whether the nearest enclosing `Focus` has focus. Stops at an
    /// enclosing `FocusScope` and subscribes this build to focus changes.
    #[must_use]
    pub fn is_at(context: &crate::BuildContext<'_>) -> bool {
        Self::maybe_of_context(context, false, true).is_some_and(|node| node.has_focus())
    }

    /// Controls whether focus can be requested by user interaction or programmatic focus.
    #[must_use]
    pub fn can_request_focus(mut self, can_request: bool) -> Self {
        self.can_request_focus = Some(can_request);
        self
    }

    /// Controls explicit or implicit focus requests by descendants.
    #[must_use]
    pub fn descendants_are_focusable(mut self, focusable: bool) -> Self {
        self.descendants_are_focusable = Some(focusable);
        self
    }

    /// Controls traversal to descendants without denying explicit requests.
    #[must_use]
    pub fn descendants_are_traversable(mut self, traversable: bool) -> Self {
        self.descendants_are_traversable = Some(traversable);
        self
    }

    /// Excludes only this focus node from traversal, not its descendants.
    #[must_use]
    pub fn skip_traversal(mut self, skip: bool) -> Self {
        self.skip_traversal = Some(skip);
        self
    }

    #[must_use]
    pub fn skips_traversal(&self) -> bool {
        (!self.use_external_properties)
            .then_some(self.skip_traversal)
            .flatten()
            .unwrap_or_else(|| self.node.as_ref().is_some_and(FocusNode::skip_traversal))
    }

    #[must_use]
    pub fn allows_focus_requests(&self) -> bool {
        (!self.use_external_properties)
            .then_some(self.can_request_focus)
            .flatten()
            .unwrap_or_else(|| self.node.as_ref().is_none_or(FocusNode::can_request_focus))
    }

    #[must_use]
    pub fn allows_descendant_focus(&self) -> bool {
        (!self.use_external_properties)
            .then_some(self.descendants_are_focusable)
            .flatten()
            .unwrap_or_else(|| {
                self.node
                    .as_ref()
                    .is_none_or(FocusNode::descendants_are_focusable)
            })
    }

    #[must_use]
    pub fn allows_descendant_traversal(&self) -> bool {
        (!self.use_external_properties)
            .then_some(self.descendants_are_traversable)
            .flatten()
            .unwrap_or_else(|| {
                self.node
                    .as_ref()
                    .is_none_or(FocusNode::descendants_are_traversable)
            })
    }

    /// Includes this widget's focus annotation in the accessibility tree.
    /// This defaults to true and does not affect ordinary keyboard focus.
    #[must_use]
    pub fn include_semantics(mut self, include: bool) -> Self {
        self.include_semantics = include;
        self
    }

    /// Whether this focus widget annotates its child for accessibility.
    #[must_use]
    pub const fn includes_semantics(&self) -> bool {
        self.include_semantics
    }

    /// Handles keys delivered to this node or bubbled from a focused child.
    #[must_use]
    pub fn on_key_event(
        self,
        handler: impl Fn(&FocusNode, KeyboardEvent) -> KeyEventResult + 'static,
    ) -> Self {
        self.with_key_event_handler(Some(Rc::new(handler)))
    }

    /// Installs a shared callback or clears the typed handler.
    #[must_use]
    pub fn with_key_event_handler(
        mut self,
        handler: Option<incular_gestures::FocusKeyEventHandler>,
    ) -> Self {
        self.on_key_event = handler;
        self
    }

    /// Returns the callback that this widget supplies, or the external
    /// node's current callback when the node owns its own properties.
    #[must_use]
    pub fn key_event_handler(&self) -> Option<incular_gestures::FocusKeyEventHandler> {
        if self.use_external_properties {
            self.node.as_ref().and_then(FocusNode::on_key_event)
        } else {
            self.on_key_event.clone()
        }
    }

    /// Handles the deprecated Flutter raw-key route. Prefer `on_key_event`
    /// for new code. Both callbacks may observe the same portable key input.
    #[must_use]
    pub fn on_key(
        self,
        handler: impl Fn(&FocusNode, incular_gestures::RawKeyEvent) -> KeyEventResult + 'static,
    ) -> Self {
        self.with_raw_key_handler(Some(Rc::new(handler)))
    }

    /// Sets or clears the legacy callback for a regular Focus widget.
    #[must_use]
    pub fn with_raw_key_handler(
        mut self,
        handler: Option<incular_gestures::FocusRawKeyEventHandler>,
    ) -> Self {
        self.on_raw_key = handler;
        self
    }

    /// Resolves the widget's raw callback, or reads the externally owned one.
    #[must_use]
    pub fn raw_key_handler(&self) -> Option<incular_gestures::FocusRawKeyEventHandler> {
        if self.use_external_properties {
            self.node.as_ref().and_then(FocusNode::on_key)
        } else {
            self.on_raw_key.clone()
        }
    }

    /// Reports a change in whether the node or one of its descendants has focus.
    #[must_use]
    pub fn on_focus_change(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_focus_change = Some(Rc::new(callback));
        self
    }
}

impl From<Focus> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Focus) -> Self {
        let child = value
            .child
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        // The node owns these permissions. Marking the child widget as
        // excluded as well would block nodes reparented out of this branch.
        let owned_focus_permission = value
            .node
            .is_none()
            .then_some(value.can_request_focus.unwrap_or(true));
        let callbacks = incular_gestures::GestureCallbacks {
            focus_node: value.node,
            focus_parent_node: value.parent_node,
            owned_focus_permission,
            focus_key_handler_owner: if value.use_external_properties {
                incular_gestures::FocusKeyHandlerOwner::FocusNode
            } else {
                incular_gestures::FocusKeyHandlerOwner::FocusWidget
            },
            focus_node_widget_properties: (!value.use_external_properties).then_some(
                incular_gestures::FocusNodeWidgetProperties {
                    can_request_focus: value.can_request_focus,
                    skip_traversal: value.skip_traversal,
                    descendants_are_focusable: value.descendants_are_focusable,
                    descendants_are_traversable: value.descendants_are_traversable,
                },
            ),
            autofocus: value.autofocus,
            on_focus_change: value.on_focus_change,
            on_focus_key_event: value.on_key_event,
            on_focus_raw_key: value.on_raw_key,
            include_semantics: value.include_semantics,
            annotates_focus: true,
            ..incular_gestures::GestureCallbacks::default()
        };
        Widget::from_kind(WidgetKind::Gesture {
            behavior: crate::gestures::HitTestBehavior::DeferToChild,
            callbacks: Box::new(callbacks),
            child,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ScopeAutofocus {
    #[default]
    Off,
    Scope,
    FirstDescendant,
}

/// A widget that establishes a scoped focus tree traversal domain.
///
/// Inherits the surrounding traversal policy, falling back to reading
/// order. Use [`Self::widget_order`] to explicitly select registration order.
#[derive(Clone)]
pub struct FocusScope {
    node: Option<FocusScopeNode>,
    include_semantics: bool,
    debug_label: Option<Rc<str>>,
    parent_node: Option<FocusNode>,
    can_request_focus: Option<bool>,
    skip_traversal: Option<bool>,
    descendants_are_focusable: Option<bool>,
    descendants_are_traversable: Option<bool>,
    use_external_properties: bool,
    autofocus: ScopeAutofocus,
    policy: Option<FocusTraversalPolicyKind>,
    mounted_directional_edge: Option<incular_gestures::TraversalEdgeBehavior>,
    on_focus_change: Option<Rc<dyn Fn(bool)>>,
    child: Option<Widget>,
}

impl Default for FocusScope {
    fn default() -> Self {
        Self {
            node: None,
            parent_node: None,
            can_request_focus: None,
            skip_traversal: None,
            descendants_are_focusable: None,
            descendants_are_traversable: None,
            use_external_properties: false,
            autofocus: ScopeAutofocus::Off,
            include_semantics: true,
            debug_label: None,
            policy: None,
            mounted_directional_edge: None,
            on_focus_change: None,
            child: None,
        }
    }
}

impl FocusScope {
    /// Creates a new FocusScope.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            ..Self::default()
        }
    }

    /// Keeps the scope's children explicit in the semantics tree. This
    /// defaults to true and does not change actual keyboard focus.
    #[must_use]
    pub fn include_semantics(mut self, include: bool) -> Self {
        self.include_semantics = include;
        self
    }

    /// Sets a diagnostic name on the scope's retained focus node.
    #[must_use]
    pub fn debug_label(mut self, label: impl Into<Rc<str>>) -> Self {
        self.debug_label = Some(label.into());
        self
    }

    /// Resolves the nearest focus boundary above this retained element and
    /// returns that boundary's mounted focus scope, if any. A scope boundary
    /// belongs to itself; another focus boundary follows its focus parents.
    #[must_use]
    pub fn maybe_of(
        tree: &crate::tree::WidgetTree,
        element: crate::tree::ElementId,
    ) -> Option<FocusScopeNode> {
        let mut ancestor = tree.parent(element);
        while let Some(id) = ancestor {
            if tree.focus_boundary_at(id).is_some() {
                return tree.scope_of_focus_boundary(id);
            }
            ancestor = tree.parent(id);
        }
        None
    }

    /// Applies a route's directional edge configuration when this scope mounts.
    #[doc(hidden)]
    #[must_use]
    pub fn with_mounted_directional_edge(
        mut self,
        behavior: incular_gestures::TraversalEdgeBehavior,
    ) -> Self {
        self.mounted_directional_edge = Some(behavior);
        self
    }

    /// Binds a scope node and applies any explicitly supplied widget settings.
    #[must_use]
    pub fn node(mut self, node: FocusScopeNode) -> Self {
        self.node = Some(node);
        self.use_external_properties = false;
        self
    }

    /// A scope whose node owns both its callbacks and its permissions.
    #[must_use]
    pub fn with_external_focus_node(child: impl Into<Widget>, node: FocusScopeNode) -> Self {
        Self {
            node: Some(node),
            use_external_properties: true,
            ..Self::new(child)
        }
    }

    #[must_use]
    pub fn key_event_handler(&self) -> Option<incular_gestures::FocusKeyEventHandler> {
        self.node.as_ref()?.scope_focus_node().on_key_event()
    }

    #[must_use]
    pub fn raw_key_handler(&self) -> Option<incular_gestures::FocusRawKeyEventHandler> {
        self.node.as_ref()?.scope_focus_node().on_key()
    }

    #[must_use]
    pub fn allows_focus_requests(&self) -> bool {
        self.scope_widget_properties()
            .and_then(|p| p.can_request_focus)
            .unwrap_or_else(|| {
                self.node
                    .as_ref()
                    .is_none_or(FocusScopeNode::can_request_focus)
            })
    }

    #[must_use]
    pub fn allows_descendant_focus(&self) -> bool {
        self.scope_widget_properties()
            .and_then(|p| p.descendants_are_focusable)
            .unwrap_or_else(|| {
                self.node
                    .as_ref()
                    .is_none_or(FocusScopeNode::descendants_are_focusable)
            })
    }

    #[must_use]
    pub fn allows_descendant_traversal(&self) -> bool {
        self.scope_widget_properties()
            .and_then(|p| p.descendants_are_traversable)
            .unwrap_or_else(|| {
                self.node
                    .as_ref()
                    .is_none_or(FocusScopeNode::descendants_are_traversable)
            })
    }

    #[must_use]
    pub fn skips_traversal(&self) -> bool {
        self.scope_widget_properties()
            .and_then(|p| p.skip_traversal)
            .unwrap_or_else(|| {
                self.node
                    .as_ref()
                    .is_some_and(FocusScopeNode::skip_traversal)
            })
    }

    /// Controls focus eligibility inside this scope. A disabled scope blocks
    /// descendants without changing their own focus settings.
    #[must_use]
    pub fn can_request_focus(mut self, allowed: bool) -> Self {
        self.can_request_focus = Some(allowed);
        self
    }

    /// Excludes this scope's own node from traversal, not its descendants.
    #[must_use]
    pub fn skip_traversal(mut self, skip: bool) -> Self {
        self.skip_traversal = Some(skip);
        self
    }

    /// Controls whether descendants may request focus without disabling the scope.
    #[must_use]
    pub fn descendants_are_focusable(mut self, allowed: bool) -> Self {
        self.descendants_are_focusable = Some(allowed);
        self
    }

    /// Controls traversal to descendants, not their ability to request focus.
    #[must_use]
    pub fn descendants_are_traversable(mut self, allowed: bool) -> Self {
        self.descendants_are_traversable = Some(allowed);
        self
    }

    fn scope_widget_properties(&self) -> Option<incular_gestures::FocusNodeWidgetProperties> {
        let owned = self.node.is_none();
        (!self.use_external_properties).then_some(incular_gestures::FocusNodeWidgetProperties {
            can_request_focus: self.can_request_focus.or(owned.then_some(true)),
            skip_traversal: self.skip_traversal.or(owned.then_some(false)),
            descendants_are_focusable: self.descendants_are_focusable.or(owned.then_some(true)),
            descendants_are_traversable: self.descendants_are_traversable.or(owned.then_some(true)),
        })
    }

    /// Uses an explicit parent in the mounted focus tree. Pass
    /// `scope.scope_focus_node()` when the parent is another scope.
    #[must_use]
    pub fn parent_node(mut self, parent: impl Into<Option<FocusNode>>) -> Self {
        self.parent_node = parent.into();
        self
    }

    /// Requests primary focus for this scope once, at mount or when
    /// enabled for the first time. A descendant with its own autofocus
    /// request can take focus within the scope.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = if autofocus {
            ScopeAutofocus::Scope
        } else {
            ScopeAutofocus::Off
        };
        self
    }

    /// Opts into Incular's first-descendant focus policy instead of
    /// the Flutter scope-node autofocus. The active order is this
    /// scope's traversal policy.
    #[must_use]
    pub fn autofocus_first_descendant(mut self, autofocus: bool) -> Self {
        self.autofocus = if autofocus {
            ScopeAutofocus::FirstDescendant
        } else {
            ScopeAutofocus::Off
        };
        self
    }

    /// Reports when focus enters or leaves this scope, including its
    /// descendants. Moving between children of an already focused scope
    /// does not report a second focus transition.
    #[must_use]
    pub fn on_focus_change(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_focus_change = Some(Rc::new(callback));
        self
    }

    /// Selects the traversal policy for this scope's descendants.
    #[must_use]
    pub fn policy(mut self, policy: FocusTraversalPolicyKind) -> Self {
        self.policy = Some(policy);
        self
    }

    #[must_use]
    pub fn reading_order(self) -> Self {
        self.policy(FocusTraversalPolicyKind::ReadingOrder)
    }

    #[must_use]
    pub fn widget_order(self) -> Self {
        self.policy(FocusTraversalPolicyKind::WidgetOrder)
    }

    #[must_use]
    pub fn ordered(self) -> Self {
        self.policy(FocusTraversalPolicyKind::Ordered)
    }

    /// Uses widget order as the secondary policy for equal or absent
    /// explicit focus orders. [Self::ordered] defaults to reading order.
    #[must_use]
    pub fn ordered_with_widget_order(self) -> Self {
        self.policy(FocusTraversalPolicyKind::OrderedWithWidgetOrder)
    }
}

impl From<FocusScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: FocusScope) -> Self {
        let properties = value.scope_widget_properties();
        let child = value
            .child
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        let scope = if let Some(node) = &value.node {
            let mut focus = Focus::with_external_focus_node(child, node.scope_focus_node())
                .parent_node(value.parent_node)
                .include_semantics(false);
            focus.on_focus_change = value.on_focus_change;
            let mut widget = Widget::from(focus);
            if let WidgetKind::Gesture { callbacks, .. } = widget.kind_mut() {
                callbacks.focus_scope = Some(node.clone());
                callbacks.focus_node_widget_properties = properties;
                callbacks.focus_scope_directional_edge = value.mounted_directional_edge;
                callbacks.focus_debug_label = value.debug_label;
            }
            widget
        } else {
            // Flutter always mounts a scope node, even without a supplied
            // node or explicit focus permission. Mount-owned descriptors
            // retain that identity and its focused-child history on rebuild.
            let mut focus = Focus::new(child)
                .parent_node(value.parent_node)
                .can_request_focus(value.can_request_focus.unwrap_or(true))
                .include_semantics(false);
            focus.on_focus_change = value.on_focus_change;
            let mut widget = Widget::from(focus);
            if let WidgetKind::Gesture { callbacks, .. } = widget.kind_mut() {
                callbacks.owns_focus_scope = true;
                callbacks.focus_node_widget_properties = properties;
                callbacks.focus_scope_directional_edge = value.mounted_directional_edge;
                callbacks.focus_debug_label = value.debug_label;
            }
            widget
        };
        let scope = if value.include_semantics {
            Widget::from(
                crate::Semantics::new(scope)
                    .explicit_child_nodes(true)
                    .focusable(false),
            )
            .with_focus_scope_wrapper()
        } else {
            scope
        };
        let scope = scope.with_focus_scope_autofocus(value.autofocus);
        match value.policy {
            Some(policy) => scope.with_focus_traversal_policy(policy),
            None => scope,
        }
    }
}

/// The standard activation intent for focused controls. WidgetsApp binds
/// the platform's supported logical activation keys to this command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ActivateIntent;

/// Activates a button rather than a general focused control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ButtonActivateIntent;

type RequestFocusCallback = Rc<dyn Fn(&FocusNode)>;

/// Requests focus for a specific node. The node identifies the command for
/// an [`Actions`] mapping; the optional callback is invocation data.
#[derive(Clone)]
pub struct RequestFocusIntent {
    focus_node: FocusNode,
    callback: Option<RequestFocusCallback>,
}

impl RequestFocusIntent {
    #[must_use]
    pub fn new(focus_node: FocusNode) -> Self {
        Self {
            focus_node,
            callback: None,
        }
    }

    #[must_use]
    pub fn focus_node(&self) -> &FocusNode {
        &self.focus_node
    }

    /// Replaces the default focus-and-reveal operation, rather than running
    /// in addition to it. The callback receives the target node.
    #[must_use]
    pub fn request_focus_callback(mut self, callback: impl Fn(&FocusNode) + 'static) -> Self {
        self.callback = Some(Rc::new(callback));
        self
    }
}

impl PartialEq for RequestFocusIntent {
    fn eq(&self, other: &Self) -> bool {
        self.focus_node == other.focus_node
    }
}

impl Eq for RequestFocusIntent {}

impl std::hash::Hash for RequestFocusIntent {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&self.focus_node, state);
    }
}

impl std::fmt::Debug for RequestFocusIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestFocusIntent")
            .field("focus_node", &self.focus_node)
            .field("has_callback", &self.callback.is_some())
            .finish()
    }
}

/// The default mounted [`RequestFocusIntent`] action supplied by WidgetsApp.
#[derive(Clone, Copy, Debug, Default)]
pub struct RequestFocusAction;

impl RequestFocusAction {
    /// Invokes the callback or requests focus and immediately aligns the
    /// target's trailing edge with each enclosing scroll viewport, limited
    /// by the scroll range. Call after layout to reveal the target.
    pub fn invoke(self, tree: &crate::internal::WidgetTree, intent: &RequestFocusIntent) {
        if let Some(callback) = &intent.callback {
            callback(&intent.focus_node);
        } else {
            tree.request_and_reveal_focus_node(&intent.focus_node);
        }
    }
}

/// The mounted owner of sequential focus and traversal history.
pub trait SequentialFocusHost {
    /// Returns whether focus moved. A false result can mean the host stopped
    /// at an edge or offered focus back to the platform.
    fn traverse_sequential_focus(&mut self, reverse: bool) -> bool;
}

/// Requests the next target in the active focus traversal policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NextFocusIntent;

#[derive(Clone, Copy, Debug, Default)]
pub struct NextFocusAction;

impl NextFocusAction {
    pub fn invoke(self, host: &mut impl SequentialFocusHost, _intent: &NextFocusIntent) -> bool {
        host.traverse_sequential_focus(false)
    }

    #[must_use]
    pub const fn to_key_event_result(
        self,
        _intent: &NextFocusIntent,
        moved: bool,
    ) -> KeyEventResult {
        sequential_key_result(moved)
    }
}

/// Requests the previous target in the active focus traversal policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PreviousFocusIntent;

#[derive(Clone, Copy, Debug, Default)]
pub struct PreviousFocusAction;

impl PreviousFocusAction {
    pub fn invoke(
        self,
        host: &mut impl SequentialFocusHost,
        _intent: &PreviousFocusIntent,
    ) -> bool {
        host.traverse_sequential_focus(true)
    }

    #[must_use]
    pub const fn to_key_event_result(
        self,
        _intent: &PreviousFocusIntent,
        moved: bool,
    ) -> KeyEventResult {
        sequential_key_result(moved)
    }
}

const fn sequential_key_result(moved: bool) -> KeyEventResult {
    if moved {
        KeyEventResult::Handled
    } else {
        KeyEventResult::SkipRemainingHandlers
    }
}

/// Requests spatial keyboard focus traversal.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DirectionalFocusIntent {
    pub direction: incular_gestures::TraversalDirection,
    pub ignore_text_fields: bool,
}

impl DirectionalFocusIntent {
    #[must_use]
    pub const fn new(direction: incular_gestures::TraversalDirection) -> Self {
        Self {
            direction,
            ignore_text_fields: true,
        }
    }

    /// Set false to traverse away from an active editable control.
    #[must_use]
    pub const fn ignore_text_fields(mut self, ignore: bool) -> Self {
        self.ignore_text_fields = ignore;
        self
    }
}

/// Moves the caret by one character, or extends the current range by one.
/// The direction is logical, not reversed by right-to-left text.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtendSelectionByCharacterIntent {
    pub forward: bool,
    pub collapse_selection: bool,
}

impl ExtendSelectionByCharacterIntent {
    #[must_use]
    pub const fn new(forward: bool, collapse_selection: bool) -> Self {
        Self {
            forward,
            collapse_selection,
        }
    }
}

/// Moves the selection extent to the next word boundary in the requested
/// logical direction, optionally collapsing it there.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtendSelectionToNextWordBoundaryIntent {
    pub forward: bool,
    pub collapse_selection: bool,
}

impl ExtendSelectionToNextWordBoundaryIntent {
    #[must_use]
    pub const fn new(forward: bool, collapse_selection: bool) -> Self {
        Self {
            forward,
            collapse_selection,
        }
    }
}

/// Moves the selection extent to a visual line boundary, optionally
/// collapsing it there and allowing movement past a soft wrap.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtendSelectionToLineBreakIntent {
    pub forward: bool,
    pub collapse_selection: bool,
    pub continues_at_wrap: bool,
}

impl ExtendSelectionToLineBreakIntent {
    #[must_use]
    pub const fn new(forward: bool, collapse_selection: bool, continues_at_wrap: bool) -> Self {
        Self {
            forward,
            collapse_selection,
            continues_at_wrap,
        }
    }
}

/// Framework default request to move back through the focused history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UndoTextIntent {
    pub cause: incular_text::SelectionChangedCause,
}

impl UndoTextIntent {
    pub const KEYBOARD: Self = Self::new(incular_text::SelectionChangedCause::Keyboard);

    #[must_use]
    pub const fn new(cause: incular_text::SelectionChangedCause) -> Self {
        Self { cause }
    }
}

/// Framework default request to move forward through the focused history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RedoTextIntent {
    pub cause: incular_text::SelectionChangedCause,
}

impl RedoTextIntent {
    pub const KEYBOARD: Self = Self::new(incular_text::SelectionChangedCause::Keyboard);

    #[must_use]
    pub const fn new(cause: incular_text::SelectionChangedCause) -> Self {
        Self { cause }
    }
}

/// Requests selecting all text in the focused action context.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SelectAllTextIntent {
    pub cause: incular_text::SelectionChangedCause,
}

impl SelectAllTextIntent {
    pub const KEYBOARD: Self = Self::new(incular_text::SelectionChangedCause::Keyboard);

    #[must_use]
    pub const fn new(cause: incular_text::SelectionChangedCause) -> Self {
        Self { cause }
    }
}

/// Requests copying the current selection, or cutting it after the
/// clipboard write succeeds.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CopySelectionTextIntent {
    pub cause: incular_text::SelectionChangedCause,
    pub collapse_selection: bool,
}

impl CopySelectionTextIntent {
    pub const COPY: Self = Self {
        cause: incular_text::SelectionChangedCause::Keyboard,
        collapse_selection: false,
    };

    #[must_use]
    pub const fn cut(cause: incular_text::SelectionChangedCause) -> Self {
        Self {
            cause,
            collapse_selection: true,
        }
    }
}

/// Requests pasting clipboard text into the current selection.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PasteTextIntent {
    pub cause: incular_text::SelectionChangedCause,
}

impl PasteTextIntent {
    #[must_use]
    pub const fn new(cause: incular_text::SelectionChangedCause) -> Self {
        Self { cause }
    }
}

/// Extends or collapses the selection at the requested document edge.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtendSelectionToDocumentBoundaryIntent {
    pub forward: bool,
    pub collapse_selection: bool,
}

impl ExtendSelectionToDocumentBoundaryIntent {
    #[must_use]
    pub const fn new(forward: bool, collapse_selection: bool) -> Self {
        Self {
            forward,
            collapse_selection,
        }
    }
}

/// Expands the selection toward a document edge without shrinking it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExpandSelectionToDocumentBoundaryIntent {
    pub forward: bool,
}

impl ExpandSelectionToDocumentBoundaryIntent {
    #[must_use]
    pub const fn new(forward: bool) -> Self {
        Self { forward }
    }
}

/// Moves the selection extent to the adjacent visual line.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtendSelectionVerticallyToAdjacentLineIntent {
    pub forward: bool,
    pub collapse_selection: bool,
}

impl ExtendSelectionVerticallyToAdjacentLineIntent {
    #[must_use]
    pub const fn new(forward: bool, collapse_selection: bool) -> Self {
        Self {
            forward,
            collapse_selection,
        }
    }
}

/// Moves the selection extent by one visible page.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtendSelectionVerticallyToAdjacentPageIntent {
    pub forward: bool,
    pub collapse_selection: bool,
}

impl ExtendSelectionVerticallyToAdjacentPageIntent {
    #[must_use]
    pub const fn new(forward: bool, collapse_selection: bool) -> Self {
        Self {
            forward,
            collapse_selection,
        }
    }
}

/// Moves the selection extent to the next or previous paragraph boundary.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtendSelectionToNextParagraphBoundaryIntent {
    pub forward: bool,
    pub collapse_selection: bool,
}

impl ExtendSelectionToNextParagraphBoundaryIntent {
    #[must_use]
    pub const fn new(forward: bool, collapse_selection: bool) -> Self {
        Self {
            forward,
            collapse_selection,
        }
    }
}

/// Deletes the selection or one character in the requested direction.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DeleteCharacterIntent {
    pub forward: bool,
}

impl DeleteCharacterIntent {
    #[must_use]
    pub const fn new(forward: bool) -> Self {
        Self { forward }
    }
}

/// Deletes the selection or to the next word boundary in the requested direction.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DeleteToNextWordBoundaryIntent {
    pub forward: bool,
}

impl DeleteToNextWordBoundaryIntent {
    #[must_use]
    pub const fn new(forward: bool) -> Self {
        Self { forward }
    }
}

/// Built-in typed actions whose default implementation needs the runtime.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeKeyIntent {
    DirectionalFocus(DirectionalFocusIntent),
    ExtendSelectionByCharacter(ExtendSelectionByCharacterIntent),
    ExtendSelectionToLineBreak(ExtendSelectionToLineBreakIntent),
    ExtendSelectionToNextWordBoundary(ExtendSelectionToNextWordBoundaryIntent),
    ExtendSelectionToDocumentBoundary(ExtendSelectionToDocumentBoundaryIntent),
    ExpandSelectionToDocumentBoundary(ExpandSelectionToDocumentBoundaryIntent),
}

/// A failure reported by a passive raw keyboard listener.
pub struct RawKeyboardListenerError {
    pub event: crate::RawKeyEvent,
    pub payload: Box<dyn std::any::Any + Send + 'static>,
}

impl RawKeyboardListenerError {
    #[doc(hidden)]
    pub fn catch(event: &crate::RawKeyEvent, listener: impl FnOnce()) -> Option<Self> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(listener))
            .err()
            .map(|payload| Self {
                event: event.clone(),
                payload,
            })
    }

    /// Returns the panic's text when it was raised with a string payload.
    #[must_use]
    pub fn message(&self) -> &str {
        self.payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| self.payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload")
    }
}

/// A widget that listens for keyboard events routed from platform input.
#[derive(Clone)]
pub struct KeyboardListener {
    on_key: Option<Rc<dyn Fn(KeyboardEvent) -> bool>>,
    on_key_down: Option<Rc<dyn Fn(KeyboardEvent)>>,
    on_key_repeat: Option<Rc<dyn Fn(KeyboardEvent)>>,
    on_key_up: Option<Rc<dyn Fn(KeyboardEvent)>>,
    shortcut_dispatch: Option<Rc<dyn Fn(KeyboardEvent) -> bool>>,
    shortcut_scope: Option<Rc<incular_gestures::ErasedShortcutScope>>,
    focus_node: Option<FocusNode>,
    autofocus: bool,
    include_semantics: bool,
    child: Option<Widget>,
}

impl Default for KeyboardListener {
    fn default() -> Self {
        Self::new(crate::SizedBox::shrink())
    }
}

impl KeyboardListener {
    /// Creates a KeyboardListener wrapping a child widget.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            on_key: None,
            on_key_down: None,
            on_key_repeat: None,
            on_key_up: None,
            shortcut_dispatch: None,
            shortcut_scope: None,
            focus_node: None,
            autofocus: false,
            include_semantics: true,
            child: Some(child.into()),
        }
    }

    /// Installs an event handler for the complete key stream. Returning
    /// `true` consumes the event; returning `false` lets a parent shortcut or
    /// text editor continue handling it.
    #[must_use]
    pub fn on_key(mut self, callback: impl Fn(KeyboardEvent) -> bool + 'static) -> Self {
        self.on_key = Some(Rc::new(callback));
        self
    }

    /// Alias for [`Self::on_key`] using the platform-neutral event naming.
    #[must_use]
    pub fn on_key_event(self, callback: impl Fn(KeyboardEvent) -> bool + 'static) -> Self {
        self.on_key(callback)
    }

    /// Sets the key-down event handler.
    #[must_use]
    pub fn on_key_down(mut self, callback: impl Fn(KeyboardEvent) + 'static) -> Self {
        self.on_key_down = Some(Rc::new(callback));
        self
    }

    /// Sets the auto-repeat key-down handler. This is called only when
    /// [`KeyboardEvent::repeat`] is true.
    #[must_use]
    pub fn on_key_repeat(mut self, callback: impl Fn(KeyboardEvent) + 'static) -> Self {
        self.on_key_repeat = Some(Rc::new(callback));
        self
    }

    /// Sets the key-up event handler.
    #[must_use]
    pub fn on_key_up(mut self, callback: impl Fn(KeyboardEvent) + 'static) -> Self {
        self.on_key_up = Some(Rc::new(callback));
        self
    }

    /// Connects this listener to a typed shortcut/action scope.
    ///
    /// The registries remain ordinary Rust values owned by the application;
    /// the retained widget stores only a type-erased event dispatcher. This
    /// keeps the runtime independent from every command enum while allowing
    /// real platform key events to reach [`Shortcuts::handle_actions`].
    #[must_use]
    pub fn with_shortcuts<C: CommandId>(
        mut self,
        shortcuts: Rc<Shortcuts<C>>,
        actions: Rc<Actions<C>>,
    ) -> Self {
        self.shortcut_scope = Some(shortcuts.erased_scope());
        self.shortcut_dispatch = Some(Rc::new(move |event| {
            shortcuts.handle_actions(event, &actions)
        }));
        self
    }

    /// Uses an existing focus node for this listener.
    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Alias matching the focus-node builder used by [`Focus`].
    #[must_use]
    pub fn node(self, node: FocusNode) -> Self {
        self.focus_node(node)
    }

    /// Requests the configured focus node when this listener is mounted.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Controls whether this listener contributes its keyboard affordance to
    /// the semantic tree.
    #[must_use]
    pub fn include_semantics(mut self, include: bool) -> Self {
        self.include_semantics = include;
        self
    }

    /// Returns the configured focus node, if any.
    #[must_use]
    pub fn configured_focus_node(&self) -> Option<FocusNode> {
        self.focus_node.clone()
    }

    /// Returns whether autofocus is enabled.
    #[must_use]
    pub const fn is_autofocus(&self) -> bool {
        self.autofocus
    }

    /// Returns whether semantics are included.
    #[must_use]
    pub const fn includes_semantics(&self) -> bool {
        self.include_semantics
    }

    /// Dispatches one keyboard event through the listener callbacks.
    ///
    /// The generic `on_key` callback gets first refusal. The phase-specific
    /// callback then runs for its matching event, with repeat events exposed
    /// separately in addition to the normal key-down callback.
    #[must_use]
    pub fn handle(&self, event: KeyboardEvent) -> bool {
        self.to_callbacks().handle_keyboard(event)
    }
}

/// Observes a mounted action's state changes, with optional Incular
/// invocation callbacks. Replacing the action or unmounting the
/// listener immediately removes the previous registration.
#[derive(Clone)]
pub struct ActionListener<C: CommandId = Command> {
    action: Action<C>,
    listener: Option<Rc<ActionStateCallback<C>>>,
    on_action: Option<Rc<dyn Fn()>>,
    on_action_start: Option<Rc<dyn Fn()>>,
    on_action_end: Option<Rc<dyn Fn()>>,
    child: Widget,
}

type ActionStateCallback<C> = dyn Fn(&Action<C>);

impl<C: CommandId> ActionListener<C> {
    #[must_use]
    pub fn new(action: Action<C>, child: impl Into<Widget>) -> Self {
        Self {
            action,
            listener: None,
            on_action: None,
            on_action_start: None,
            on_action_end: None,
            child: child.into(),
        }
    }

    /// Registers for action-state notifications after mounting. The
    /// callback can read the action's new enabled state and is not invoked
    /// simply because the widget was mounted or an action was invoked.
    #[must_use]
    pub fn listener(mut self, callback: impl Fn(&Action<C>) + 'static) -> Self {
        self.listener = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_action(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_action = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_action_start(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_action_start = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_action_end(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_action_end = Some(Rc::new(callback));
        self
    }
}

impl<C: CommandId> From<ActionListener<C>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ActionListener<C>) -> Self {
        let ActionListener {
            action,
            listener,
            on_action,
            on_action_start,
            on_action_end,
            child,
        } = value;
        let mount_action_listener = Rc::new(move || {
            let state = listener.clone().map(|listener| {
                let observed = action.clone();
                action.add_action_listener(move || listener(&observed))
            });
            let invocation = (on_action.is_some()
                || on_action_start.is_some()
                || on_action_end.is_some())
            .then(|| {
                let on_action = on_action.clone();
                let on_action_start = on_action_start.clone();
                let on_action_end = on_action_end.clone();
                action.add_invocation_listener(move |phase| match phase {
                    ActionInvocationPhase::Start => {
                        if let Some(callback) = &on_action_start {
                            callback();
                        }
                    }
                    ActionInvocationPhase::End => {
                        if let Some(callback) = &on_action {
                            callback();
                        }
                        if let Some(callback) = &on_action_end {
                            callback();
                        }
                    }
                })
            });
            (state, invocation)
        });
        Widget::from_kind(WidgetKind::Gesture {
            behavior: crate::gestures::HitTestBehavior::DeferToChild,
            callbacks: Box::new(incular_gestures::GestureCallbacks {
                mount_action_listener: Some(mount_action_listener),
                include_semantics: false,
                ..Default::default()
            }),
            child,
        })
    }
}

/// A local keyboard shortcut map whose values are callbacks rather than
/// application actions.
#[derive(Clone)]
pub struct CallbackShortcuts {
    bindings: Vec<(ShortcutActivator, Rc<dyn Fn()>)>,
    child: Widget,
}

impl CallbackShortcuts {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            bindings: Vec::new(),
            child: child.into(),
        }
    }

    #[must_use]
    pub fn shortcut(
        mut self,
        activator: impl Into<ShortcutActivator>,
        callback: impl Fn() + 'static,
    ) -> Self {
        let activator = activator.into();
        if let Some((_, existing)) = self.bindings.iter_mut().find(|(key, _)| key == &activator) {
            *existing = Rc::new(callback);
        } else {
            self.bindings.push((activator, Rc::new(callback)));
        }
        self
    }

    #[must_use]
    pub fn shortcuts<I, A, F>(mut self, bindings: I) -> Self
    where
        I: IntoIterator<Item = (A, F)>,
        A: Into<ShortcutActivator>,
        F: Fn() + 'static,
    {
        for (activator, callback) in bindings {
            self = self.shortcut(activator, callback);
        }
        self
    }
}

impl From<CallbackShortcuts> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: CallbackShortcuts) -> Self {
        let bindings = value.bindings;
        let callbacks = incular_gestures::GestureCallbacks {
            on_shortcut_with_keyboard_state: Some(Rc::new(move |event, lock_modes, keyboard| {
                let mut handled = false;
                for (activator, callback) in &bindings {
                    if activator.accepts_with_keyboard_state(&event, lock_modes, keyboard) {
                        callback();
                        handled = true;
                    }
                }
                handled
            })),
            ..incular_gestures::GestureCallbacks::default()
        };
        passive_shortcut_boundary(value.child, callbacks, None, true, true)
    }
}

/// Combines focus, focus-highlight visibility, shortcuts, and actions around a
/// child. It is the retained equivalent of Flutter's
/// `FocusableActionDetector`.
#[derive(Clone)]
pub struct FocusableActionDetector {
    focus_node: FocusNode,
    enabled: bool,
    autofocus: bool,
    skip_traversal: Option<bool>,
    descendants_are_focusable: Option<bool>,
    descendants_are_traversable: Option<bool>,
    include_focus_semantics: bool,
    mouse_cursor: crate::MouseCursor,
    shortcuts: Option<Rc<incular_gestures::ErasedShortcutScope>>,
    actions: Option<Rc<incular_gestures::ErasedActionScope>>,
    on_focus_change: Option<Rc<dyn Fn(bool)>>,
    on_show_focus_highlight: Option<Rc<dyn Fn(bool)>>,
    on_show_hover_highlight: Option<Rc<dyn Fn(bool)>>,
    child: Widget,
}

impl FocusableActionDetector {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            focus_node: FocusNode::new(),
            enabled: true,
            autofocus: false,
            skip_traversal: None,
            descendants_are_focusable: None,
            descendants_are_traversable: None,
            include_focus_semantics: true,
            mouse_cursor: crate::MouseCursor::default(),
            shortcuts: None,
            actions: None,
            on_focus_change: None,
            on_show_focus_highlight: None,
            on_show_hover_highlight: None,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = node;
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Skips this detector in traversal while keeping explicit focus allowed.
    #[must_use]
    pub fn skip_traversal(mut self, skip: bool) -> Self {
        self.skip_traversal = Some(skip);
        self
    }

    /// Whether this detector is skipped in traversal.
    #[must_use]
    pub fn skips_traversal(&self) -> bool {
        self.skip_traversal
            .unwrap_or_else(|| self.focus_node.skip_traversal())
    }

    /// Controls whether descendants can receive either explicit or traversal focus.
    #[must_use]
    pub fn descendants_are_focusable(mut self, focusable: bool) -> Self {
        self.descendants_are_focusable = Some(focusable);
        self
    }

    /// Controls descendant traversal without blocking explicit focus requests.
    #[must_use]
    pub fn descendants_are_traversable(mut self, traversable: bool) -> Self {
        self.descendants_are_traversable = Some(traversable);
        self
    }

    /// Controls the focus contribution without removing child semantics.
    #[must_use]
    pub fn include_focus_semantics(mut self, include: bool) -> Self {
        self.include_focus_semantics = include;
        self
    }

    #[must_use]
    pub const fn includes_focus_semantics(&self) -> bool {
        self.include_focus_semantics
    }

    /// Cursor to use over the detector. By default it defers to ancestors.
    #[must_use]
    pub fn mouse_cursor(mut self, cursor: crate::MouseCursor) -> Self {
        self.mouse_cursor = cursor;
        self
    }

    #[must_use]
    pub fn shortcuts<C: CommandId>(mut self, shortcuts: Rc<Shortcuts<C>>) -> Self {
        self.shortcuts = Some(shortcuts.erased_scope());
        self
    }

    #[must_use]
    pub fn actions<C: CommandId>(mut self, actions: Rc<Actions<C>>) -> Self {
        self.actions = Some(incular_gestures::ErasedActionScope::from_actions(actions));
        self
    }

    #[must_use]
    pub fn on_focus_change(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_focus_change = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_show_focus_highlight(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_show_focus_highlight = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_show_hover_highlight(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_show_hover_highlight = Some(Rc::new(callback));
        self
    }
}

impl From<FocusableActionDetector> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: FocusableActionDetector) -> Self {
        let behavior = FocusBehavior::for_detector(
            value.focus_node.clone(),
            value.enabled,
            value.on_focus_change.clone(),
            value.on_show_focus_highlight.clone(),
            value.on_show_hover_highlight.clone(),
        );
        let callbacks = incular_gestures::GestureCallbacks {
            shortcut_scope: value.shortcuts.filter(|_| value.enabled),
            action_scope: value.actions.filter(|_| value.enabled),
            focus_node: Some(value.focus_node),
            focus_behavior: Some(behavior),
            autofocus: value.autofocus,
            include_semantics: value.include_focus_semantics,
            annotates_focus: true,
            focus_node_widget_properties: Some(incular_gestures::FocusNodeWidgetProperties {
                skip_traversal: value.skip_traversal,
                descendants_are_focusable: value.descendants_are_focusable,
                descendants_are_traversable: value.descendants_are_traversable,
                ..Default::default()
            }),
            ..incular_gestures::GestureCallbacks::default()
        };
        Widget::from_kind(WidgetKind::Gesture {
            behavior: crate::gestures::HitTestBehavior::DeferToChild,
            callbacks: Box::new(callbacks),
            child: crate::MouseRegion::new(value.child)
                .cursor(value.mouse_cursor)
                .into(),
        })
    }
}

impl From<KeyboardListener> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: KeyboardListener) -> Self {
        let callbacks = value.to_callbacks();
        let child = value
            .child
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        Widget::from_kind(WidgetKind::Gesture {
            behavior: crate::gestures::HitTestBehavior::DeferToChild,
            callbacks: Box::new(callbacks),
            child,
        })
    }
}

impl KeyboardListener {
    fn to_callbacks(&self) -> incular_gestures::GestureCallbacks {
        incular_gestures::GestureCallbacks {
            on_key: self.on_key.clone(),
            on_key_down: self.on_key_down.clone(),
            on_key_repeat: self.on_key_repeat.clone(),
            on_key_up: self.on_key_up.clone(),
            on_shortcut: self.shortcut_dispatch.clone(),
            shortcut_scope: self.shortcut_scope.clone(),
            // The Flutter form has an explicit focus node. Incular also
            // supports node-less listeners that only route descendant keys.
            annotates_focus: self.focus_node.is_some(),
            focus_node: self.focus_node.clone(),
            autofocus: self.autofocus,
            include_semantics: self.include_semantics,
            ..incular_gestures::GestureCallbacks::default()
        }
    }
}

/// A focus-bound observer of the raw stream, not typed-only key messages.
/// Portable hardware input may supply its mirrored raw counterpart.
#[derive(Clone)]
pub struct RawKeyboardListener {
    listener: KeyboardListener,
    observer: Option<Rc<dyn Fn(crate::RawKeyEvent)>>,
}

impl RawKeyboardListener {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            listener: KeyboardListener::new(child),
            observer: None,
        }
    }

    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.listener = self.listener.focus_node(node);
        self
    }

    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.listener = self.listener.autofocus(autofocus);
        self
    }

    #[must_use]
    pub fn include_semantics(mut self, include: bool) -> Self {
        self.listener = self.listener.include_semantics(include);
        self
    }

    /// Observe the portable fields of the raw message without consuming it.
    #[must_use]
    pub fn on_key(self, callback: impl Fn(KeyboardEvent) + 'static) -> Self {
        self.on_raw_key(move |event| callback(event.portable().clone()))
    }

    /// Observe the raw message itself. A typed-only or semantic event does
    /// not invoke this listener.
    #[must_use]
    pub fn on_raw_key(mut self, callback: impl Fn(crate::RawKeyEvent) + 'static) -> Self {
        self.observer = Some(Rc::new(callback));
        self
    }
}

impl From<RawKeyboardListener> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RawKeyboardListener) -> Self {
        let mut callbacks = value.listener.to_callbacks();
        callbacks.on_raw_key_observer = value.observer;
        callbacks.annotates_focus = true;
        callbacks.owned_focus_permission = callbacks.focus_node.is_none().then_some(true);
        let child = value
            .listener
            .child
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        Widget::from_kind(WidgetKind::Gesture {
            behavior: crate::gestures::HitTestBehavior::DeferToChild,
            callbacks: Box::new(callbacks),
            child,
        })
        .with_raw_keyboard_listener()
    }
}

/// A visible, eligible member or nested group supplied to a custom sorter.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusTraversalCandidate {
    /// An explicit or widget-owned node, if this member exposes one.
    pub node: Option<FocusNode>,
    /// Logical bounds in the mounted view.
    pub bounds: incular_core::Rect,
    /// A nested group is kept together and sorts its own descendants.
    pub is_group: bool,
}

type FocusSort = dyn Fn(&[FocusTraversalCandidate], Option<&FocusNode>) -> Vec<usize>;

/// A custom sequential policy. Return candidate indices in traversal order,
/// omitting any stops to skip. Returning an index twice or outside the supplied
/// candidates does not add a stop. The current node is supplied even if a
/// caller wants to exclude it from future traversal.
#[derive(Clone)]
pub struct CustomFocusTraversalPolicy(Rc<FocusSort>);

impl CustomFocusTraversalPolicy {
    #[must_use]
    pub fn new(
        sort: impl Fn(&[FocusTraversalCandidate], Option<&FocusNode>) -> Vec<usize> + 'static,
    ) -> Self {
        Self(Rc::new(sort))
    }

    pub(crate) fn sort(
        &self,
        candidates: &[FocusTraversalCandidate],
        current: Option<&FocusNode>,
    ) -> Vec<usize> {
        (self.0)(candidates, current)
    }
}

impl std::fmt::Debug for CustomFocusTraversalPolicy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CustomFocusTraversalPolicy(..)")
    }
}

impl PartialEq for CustomFocusTraversalPolicy {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A focus request picked by traversal. The node is absent only for an
/// implicit native control that does not expose a FocusNode.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusTraversalRequest {
    pub node: Option<FocusNode>,
    pub alignment_policy: crate::ScrollPositionAlignmentPolicy,
}

#[derive(Clone)]
pub(crate) struct CustomFocusRequest(pub(crate) Rc<dyn Fn(FocusTraversalRequest)>);

impl std::fmt::Debug for CustomFocusRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CustomFocusRequest(..)")
    }
}

impl PartialEq for CustomFocusRequest {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// The policy used by a mounted focus traversal group.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusTraversalPolicyData {
    pub(crate) kind: FocusTraversalPolicyKind,
    pub(crate) custom: Option<CustomFocusTraversalPolicy>,
    pub(crate) request: Option<CustomFocusRequest>,
}

impl Default for FocusTraversalPolicyData {
    fn default() -> Self {
        Self {
            kind: FocusTraversalPolicyKind::ReadingOrder,
            custom: None,
            request: None,
        }
    }
}

impl FocusTraversalPolicyData {
    /// The standard policy, or the base policy when a custom sorter is set.
    #[must_use]
    pub fn kind(&self) -> FocusTraversalPolicyKind {
        self.kind
    }

    #[must_use]
    pub fn custom_policy(&self) -> Option<&CustomFocusTraversalPolicy> {
        self.custom.as_ref()
    }
}

/// Establishes a focus traversal policy group for its descendants.
#[derive(Clone)]
pub struct FocusTraversalGroup {
    policy: FocusTraversalPolicyKind,
    custom_policy: Option<CustomFocusTraversalPolicy>,
    request_focus_callback: Option<CustomFocusRequest>,
    descendants_are_focusable: bool,
    descendants_are_traversable: bool,
    parent_node: Option<FocusNode>,
    on_focus_node_created: Option<Rc<dyn Fn(FocusNode)>>,
    child: Option<Widget>,
}

impl Default for FocusTraversalGroup {
    fn default() -> Self {
        Self {
            policy: FocusTraversalPolicyKind::ReadingOrder,
            custom_policy: None,
            request_focus_callback: None,
            descendants_are_focusable: true,
            descendants_are_traversable: true,
            parent_node: None,
            on_focus_node_created: None,
            child: None,
        }
    }
}

impl FocusTraversalGroup {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            policy: FocusTraversalPolicyKind::ReadingOrder,
            custom_policy: None,
            request_focus_callback: None,
            descendants_are_focusable: true,
            descendants_are_traversable: true,
            parent_node: None,
            on_focus_node_created: None,
            child: Some(child.into()),
        }
    }

    /// Flutter `descendantsAreFocusable` (default true): when false, nothing
    /// inside the group can take focus.
    #[must_use]
    pub fn descendants_are_focusable(mut self, focusable: bool) -> Self {
        self.descendants_are_focusable = focusable;
        self
    }

    /// Flutter `descendantsAreTraversable` (default true): when false,
    /// traversal skips the group's descendants, which can still be focused
    /// directly.
    #[must_use]
    pub fn descendants_are_traversable(mut self, traversable: bool) -> Self {
        self.descendants_are_traversable = traversable;
        self
    }

    /// Installs an explicit parent for the group's retained focus node.
    #[must_use]
    pub fn parent_node(mut self, parent: impl Into<Option<FocusNode>>) -> Self {
        self.parent_node = parent.into();
        self
    }

    /// Called once per mount when the group creates its focus node.
    #[must_use]
    pub fn on_focus_node_created(mut self, callback: impl Fn(FocusNode) + 'static) -> Self {
        self.on_focus_node_created = Some(Rc::new(callback));
        self
    }

    /// Replaces traversal's default focus-and-reveal operation. Calling
    /// `request_focus` on the supplied node requests focus without
    /// accepting the default reveal behavior.
    #[must_use]
    pub fn request_focus_callback(
        mut self,
        callback: impl Fn(FocusTraversalRequest) + 'static,
    ) -> Self {
        self.request_focus_callback = Some(CustomFocusRequest(Rc::new(callback)));
        self
    }

    /// Installs a sorter for next/previous traversal. Explicit requests
    /// and directional spatial focus still use the eligible node set.
    #[must_use]
    pub fn custom_policy(mut self, policy: CustomFocusTraversalPolicy) -> Self {
        self.custom_policy = Some(policy);
        self
    }

    /// Reads the policy of the nearest mounted group in the focus ancestry.
    /// Like Flutter, this lookup does not create a rebuild dependency.
    #[must_use]
    pub fn maybe_of(context: &crate::BuildContext<'_>) -> Option<FocusTraversalPolicyData> {
        context.focus_traversal_policy()
    }

    /// Reads the applicable mounted policy.
    ///
    /// # Panics
    /// Panics if no focus traversal group applies to this context.
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> FocusTraversalPolicyData {
        Self::maybe_of(context).expect("FocusTraversalGroup::of found no mounted traversal policy")
    }

    /// Establishes a real focus group with the ancestor's policy, or
    /// Flutter's reading-order default when no group applies.
    #[doc(hidden)]
    #[must_use]
    pub fn with_inherited_policy(child: impl Into<Widget>) -> Widget {
        let child = child.into();
        Self::with_inherited_policy_builder(move |_| child.clone())
    }

    /// Builds an outlet's content and its inherited traversal group from
    /// the same mounted context, without a second Builder wrapper.
    #[doc(hidden)]
    #[must_use]
    pub fn with_inherited_policy_builder(
        child: impl for<'a> Fn(&crate::BuildContext<'a>) -> Widget + 'static,
    ) -> Widget {
        crate::Builder::new(move |ctx| {
            let policy = Self::maybe_of(ctx).unwrap_or_default();
            Self {
                policy: policy.kind,
                custom_policy: policy.custom,
                request_focus_callback: policy.request,
                ..Self::new(child(ctx))
            }
            .into()
        })
        .into()
    }

    /// Reads the nearest mounted focus group's custom policy. An explicitly
    /// reparented focus subtree uses its focus ancestry, not visual nesting.
    #[must_use]
    pub fn maybe_custom_policy_of(
        tree: &crate::tree::WidgetTree,
        element: crate::tree::ElementId,
    ) -> Option<CustomFocusTraversalPolicy> {
        tree.custom_focus_policy_of(element)
    }

    /// Selects the policy used for descendants of this group.
    #[must_use]
    pub fn policy(mut self, policy: FocusTraversalPolicyKind) -> Self {
        self.policy = policy;
        self.custom_policy = None;
        self
    }

    #[must_use]
    pub fn reading_order(self) -> Self {
        self.policy(FocusTraversalPolicyKind::ReadingOrder)
    }

    #[must_use]
    pub fn widget_order(self) -> Self {
        self.policy(FocusTraversalPolicyKind::WidgetOrder)
    }

    #[must_use]
    pub fn ordered(self) -> Self {
        self.policy(FocusTraversalPolicyKind::Ordered)
    }

    /// Uses widget order as the secondary policy for equal or absent
    /// explicit focus orders. [Self::ordered] defaults to reading order.
    #[must_use]
    pub fn ordered_with_widget_order(self) -> Self {
        self.policy(FocusTraversalPolicyKind::OrderedWithWidgetOrder)
    }
}

impl From<FocusTraversalGroup> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: FocusTraversalGroup) -> Self {
        let policy = value.policy;
        let child = value
            .child
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        Widget::from(
            Focus::new(child)
                .can_request_focus(false)
                .skip_traversal(true)
                .include_semantics(false)
                .descendants_are_focusable(value.descendants_are_focusable)
                .descendants_are_traversable(value.descendants_are_traversable)
                .parent_node(value.parent_node),
        )
        .with_focus_traversal_policy(policy)
        .with_owned_focus_group(
            value.on_focus_node_created,
            value.custom_policy,
            value.request_focus_callback,
        )
    }
}

/// Customizes the focus traversal ordering of a widget.
#[derive(Clone, Default)]
pub struct FocusTraversalOrder {
    order: Option<incular_gestures::FocusOrder>,
    child: Option<Widget>,
}

impl FocusTraversalOrder {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            order: None,
            child: Some(child.into()),
        }
    }

    /// Reads the nearest traversal order without registering a rebuild
    /// dependency. Reordering focus does not change descendant layout.
    #[must_use]
    pub fn maybe_of(context: &crate::BuildContext<'_>) -> Option<incular_gestures::FocusOrder> {
        context.find()
    }

    /// Returns the nearest traversal order.
    ///
    /// # Panics
    ///
    /// Panics when the context is outside a FocusTraversalOrder.
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> incular_gestures::FocusOrder {
        Self::maybe_of(context).expect("no enclosing FocusTraversalOrder")
    }

    /// Supplies the explicit numeric order used by an ordered traversal
    /// group. Equal orders retain widget order.
    #[must_use]
    pub fn order(mut self, order: f64) -> Self {
        self.order = order
            .is_finite()
            .then_some(incular_gestures::FocusOrder::Numeric(order));
        self
    }

    /// Flutter's `FocusTraversalOrder(order: NumericFocusOrder(..))` or
    /// `LexicalFocusOrder(..)`.
    #[must_use]
    pub fn focus_order(mut self, order: incular_gestures::FocusOrder) -> Self {
        self.order = order.is_valid().then_some(order);
        self
    }

    /// Flutter's `LexicalFocusOrder`.
    #[must_use]
    pub fn lexical(self, order: impl Into<String>) -> Self {
        self.focus_order(incular_gestures::FocusOrder::Lexical(order.into()))
    }
}

impl From<FocusTraversalOrder> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: FocusTraversalOrder) -> Self {
        let order = value.order;
        let child = value
            .child
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        match order {
            Some(order) => Widget::environment_scope_with_notification(order, child, |_, _| false),
            None => child,
        }
    }
}

/// Excludes a subtree from receiving focus.
#[derive(Clone, Debug, PartialEq)]
pub struct ExcludeFocus {
    excluding: bool,
    child: Widget,
}

impl ExcludeFocus {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            excluding: true,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn excluding(mut self, excluding: bool) -> Self {
        self.excluding = excluding;
        self
    }
}

impl From<ExcludeFocus> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ExcludeFocus) -> Self {
        value.child.with_excluded_focus(value.excluding)
    }
}

/// Excludes a subtree from tab traversal while still allowing direct programmatic focus.
#[derive(Clone, Debug, PartialEq)]
pub struct ExcludeFocusTraversal {
    excluding: bool,
    child: Widget,
}

impl ExcludeFocusTraversal {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            excluding: true,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn excluding(mut self, excluding: bool) -> Self {
        self.excluding = excluding;
        self
    }
}

impl From<ExcludeFocusTraversal> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ExcludeFocusTraversal) -> Self {
        value.child.with_excluded_focus_traversal(value.excluding)
    }
}
