//! Explicit root and unmanaged restoration-scope ownership.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use crate::{BuildContext, SizedBox, Widget, tree::RetainedState};
use incular_core::{
    RestorationKey, RestorationNamespaceLease, RestorationScope as CoreRestorationScope,
    ValueNotifier,
};

#[derive(Clone)]
pub(crate) struct RestorationEnvironment(ScopeSource);

#[derive(Clone)]
enum ScopeSource {
    Fixed(Option<CoreRestorationScope>),
    Tracked(Rc<TrackedScope>),
}

#[derive(Default)]
struct TrackedScope {
    scope: RefCell<Option<CoreRestorationScope>>,
    changes: incular_core::reactivity::DependencySource,
}

impl RestorationEnvironment {
    fn fixed(scope: Option<CoreRestorationScope>) -> Self {
        Self(ScopeSource::Fixed(scope))
    }

    pub(crate) fn tracked() -> Self {
        Self(ScopeSource::Tracked(Rc::default()))
    }

    pub(crate) fn update(&self, next: Option<CoreRestorationScope>) {
        let ScopeSource::Tracked(current) = &self.0 else {
            return;
        };
        let unchanged = match (current.scope.borrow().as_ref(), next.as_ref()) {
            (Some(current), Some(next)) => current.same_location(next),
            (None, None) => true,
            _ => false,
        };
        if !unchanged {
            *current.scope.borrow_mut() = next;
            current.changes.notify();
        }
    }

    fn read(&self) -> Option<CoreRestorationScope> {
        match &self.0 {
            ScopeSource::Fixed(scope) => scope.clone(),
            ScopeSource::Tracked(tracked) => {
                tracked.changes.track();
                tracked.scope.borrow().clone()
            }
        }
    }
}

/// Reads the nearest explicit restoration scope while a deferred descendant
/// is being materialized.
#[must_use]
pub fn current_restoration_scope(context: &BuildContext<'_>) -> Option<CoreRestorationScope> {
    if let Some(environment) = context.depend_on::<RestorationEnvironment>() {
        environment.read()
    } else {
        context.depend_on::<CoreRestorationScope>()
    }
}

/// Restoration is unavailable because no enabled scope is visible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("State restoration must be enabled for a RestorationScope to exist")]
pub struct RestorationScopeUnavailable;

/// Requires an enabled restoration scope and registers the same dependency as
/// [`current_restoration_scope`]. A nearer disabled scope masks enabled ancestors.
pub fn require_restoration_scope(
    context: &BuildContext<'_>,
) -> Result<CoreRestorationScope, RestorationScopeUnavailable> {
    current_restoration_scope(context).ok_or(RestorationScopeUnavailable)
}

pub(crate) fn render_restoration_scope(
    context: &incular_core::BuildContext,
) -> Option<CoreRestorationScope> {
    if let Some(environment) = context.depend::<RestorationEnvironment>() {
        environment.read()
    } else {
        context.depend::<CoreRestorationScope>()
    }
}

/// Establishes an explicitly owned restoration scope without asking the
/// runtime to register or synchronize it.
///
/// Widget descriptors can be inside a scope, but are not saved values in the
/// Flutter-compatible restoration codec:
///
/// ```compile_fail,E0308
/// use incular_platform::debug_is_serializable_for_restoration;
/// use incular_widgets::{Text, Widget};
/// let widget: Widget = Text::new("Hello").into();
/// debug_is_serializable_for_restoration(&widget);
/// ```
#[derive(Clone)]
pub struct UnmanagedRestorationScope {
    scope: Option<CoreRestorationScope>,
    child: Widget,
}

impl UnmanagedRestorationScope {
    /// Creates a disabled unmanaged scope.  Use [`Self::with_scope`] when the
    /// caller owns an actual runtime/core restoration location.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            scope: None,
            child: child.into(),
        }
    }

    /// Creates an unmanaged scope around an explicitly owned core scope.
    #[must_use]
    pub fn with_scope(scope: CoreRestorationScope, child: impl Into<Widget>) -> Self {
        Self {
            scope: Some(scope),
            child: child.into(),
        }
    }

    /// Creates an unmanaged scope from an optional scope; `None` deliberately
    /// shadows an outer scope and disables restoration below this node.
    #[must_use]
    pub fn with_optional_scope(
        scope: Option<CoreRestorationScope>,
        child: impl Into<Widget>,
    ) -> Self {
        Self {
            scope,
            child: child.into(),
        }
    }

    /// Supplies/replaces the explicitly owned scope.
    #[must_use]
    pub fn scope(mut self, scope: Option<CoreRestorationScope>) -> Self {
        self.scope = scope;
        self
    }

    /// Returns the owned scope, if restoration is enabled.
    #[must_use]
    pub fn restoration_scope(&self) -> Option<CoreRestorationScope> {
        self.scope.clone()
    }

    /// Returns the wrapped child descriptor.
    #[must_use]
    pub fn child(&self) -> &Widget {
        &self.child
    }
}

impl From<UnmanagedRestorationScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: UnmanagedRestorationScope) -> Self {
        Widget::environment_scope(RestorationEnvironment::fixed(value.scope), value.child)
    }
}

/// Whether an embedded restoration root is still loading or has resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootRestorationState {
    /// No fallback root has resolved yet.
    Pending,
    /// The load has resolved. `None` means restoration is disabled.
    Ready(Option<CoreRestorationScope>),
}

#[derive(Clone)]
enum RootScopeSource {
    Explicit(Option<CoreRestorationScope>),
    Observed(ValueNotifier<RootRestorationState>),
}

#[derive(Default)]
struct MountedRootScope {
    has_presented_child: Cell<bool>,
    first_frame: RefCell<Option<crate::internal::FirstFrameHold>>,
    namespace: RefCell<Option<RootNamespace>>,
}

struct RootNamespace {
    scope: CoreRestorationScope,
    lease: Option<Box<dyn RestorationNamespaceLease>>,
}

impl MountedRootScope {
    fn update_namespace(&self, scope: Option<&CoreRestorationScope>) {
        let Some(scope) = scope else {
            self.namespace.take();
            return;
        };
        if self
            .namespace
            .borrow()
            .as_ref()
            .is_some_and(|old| old.scope.same_location(scope))
        {
            return;
        }
        let old = self.namespace.replace(Some(RootNamespace {
            scope: scope.clone(),
            lease: scope.mount_namespace(),
        }));
        if let Some(old) = old
            && let Some(lease) = old.lease
        {
            lease.retire_empty();
        }
    }
}

impl RetainedState for MountedRootScope {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.first_frame.take();
        self.namespace.take();
    }

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

/// Establishes a root restoration scope and exposes a stable child path.
///
/// The explicit root scope is preferred only when no outer restoration scope
/// is visible.  This mirrors Flutter's nested-root behavior and lets the
/// runtime supply an ambient root while embedded callers provide one directly.
#[derive(Clone)]
pub struct RootRestorationScope {
    source: RootScopeSource,
    restoration_id: Option<String>,
    child: Widget,
}

impl RootRestorationScope {
    /// Creates a root scope that resolves its root from the nearest ambient
    /// scope.  Without an ambient or explicit scope, restoration is disabled.
    #[must_use]
    pub fn new(restoration_id: impl Into<String>, child: impl Into<Widget>) -> Self {
        Self {
            source: RootScopeSource::Explicit(None),
            restoration_id: Some(restoration_id.into()),
            child: child.into(),
        }
    }

    /// Creates a root scope with explicit scope ownership.
    #[must_use]
    pub fn with_scope(
        root_scope: CoreRestorationScope,
        restoration_id: impl Into<String>,
        child: impl Into<Widget>,
    ) -> Self {
        Self {
            source: RootScopeSource::Explicit(Some(root_scope)),
            restoration_id: Some(restoration_id.into()),
            child: child.into(),
        }
    }

    /// Creates a root scope from an optional owned root; `None` leaves lookup
    /// to an ambient runtime scope.
    #[must_use]
    pub fn with_optional_scope(
        root_scope: Option<CoreRestorationScope>,
        restoration_id: Option<impl Into<String>>,
        child: impl Into<Widget>,
    ) -> Self {
        Self {
            source: RootScopeSource::Explicit(root_scope),
            restoration_id: restoration_id.map(Into::into),
            child: child.into(),
        }
    }

    /// Replaces the fallback with an explicitly owned, ready root.
    #[must_use]
    pub fn scope(mut self, root_scope: CoreRestorationScope) -> Self {
        self.source = RootScopeSource::Explicit(Some(root_scope));
        self
    }

    /// Uses a reactive fallback root when there is no enabled ambient scope.
    ///
    /// Only an initially enabled scope with a pending fallback delays mounting
    /// its child. A mounted child stays visible across a later pending load,
    /// replacement, or a transition to disabled restoration. A runtime
    /// window also defers initial frame delivery until its pending scopes
    /// are resolved or removed.
    #[must_use]
    pub fn root_state(mut self, state: ValueNotifier<RootRestorationState>) -> Self {
        self.source = RootScopeSource::Observed(state);
        self
    }

    /// Disables restoration below this root.
    #[must_use]
    pub fn without_restoration_id(mut self) -> Self {
        self.restoration_id = None;
        self
    }

    /// Returns the declared restoration identifier.
    #[must_use]
    pub fn restoration_id(&self) -> Option<&str> {
        self.restoration_id.as_deref()
    }

    /// Returns the explicitly owned root scope, if any.
    #[must_use]
    pub fn root_scope(&self) -> Option<CoreRestorationScope> {
        match &self.source {
            RootScopeSource::Explicit(scope) => scope.clone(),
            RootScopeSource::Observed(_) => None,
        }
    }

    /// Returns the wrapped child descriptor.
    #[must_use]
    pub fn child(&self) -> &Widget {
        &self.child
    }
}

impl From<RootRestorationScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RootRestorationScope) -> Self {
        let RootRestorationScope {
            source,
            restoration_id,
            child,
        } = value;
        let key = restoration_id.and_then(|id| RestorationKey::new(id).ok());
        Widget::mount_scoped_builder(
            |_| MountedRootScope::default(),
            move |state, context| {
                let root = if key.is_none() {
                    RootRestorationState::Ready(None)
                } else if let Some(parent) = current_restoration_scope(context) {
                    RootRestorationState::Ready(Some(parent))
                } else {
                    match &source {
                        RootScopeSource::Explicit(root) => {
                            RootRestorationState::Ready(root.clone())
                        }
                        RootScopeSource::Observed(source) => source.value(),
                    }
                };
                let scope = match root {
                    RootRestorationState::Pending => {
                        if state.first_frame.borrow().is_none() {
                            state.first_frame.replace(context.hold_first_frame());
                        }
                        if !state.has_presented_child.get() {
                            return SizedBox::shrink().into();
                        }
                        None
                    }
                    RootRestorationState::Ready(root) => {
                        state.first_frame.take();
                        let scope = root
                            .zip(key.as_ref())
                            .map(|(root, key)| root.child(key.clone()));
                        state.update_namespace(scope.as_ref());
                        scope
                    }
                };
                state.has_presented_child.set(true);
                Widget::environment_scope(RestorationEnvironment::fixed(scope), child.clone())
            },
        )
    }
}
