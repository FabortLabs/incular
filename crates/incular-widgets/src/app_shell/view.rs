//! Independent view ownership and anchored auxiliary-view coordination.
//!
//! A [`ViewController`] is the widget-layer ownership boundary for one
//! platform view.  It retains metrics, environment, focus, lifecycle, and
//! observers even when a parent widget is rebuilt.  Native window creation is
//! supplied through [`AuxiliaryViewHost`], keeping the widgets crate free of a
//! dependency cycle on `incular-runtime`.

use super::Widget;
use crate::{BuildContext, GlobalObjectKey, Visibility};
use incular_config::RuntimeEnvironment;
use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails, Rect, Size};
use incular_platform::WindowFocusDirection;
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::{Rc, Weak},
};

/// Stable identity for a platform view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ViewId(u64);

impl ViewId {
    /// The primary application view identity.
    pub const PRIMARY: Self = Self(0);

    /// Creates an identity from a runtime-assigned number.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the numeric identity used by platform bridges.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Alias for [`Self::PRIMARY`].
    #[must_use]
    pub const fn primary() -> Self {
        Self::PRIMARY
    }
}

/// Physical view dimensions and scale factor published by a platform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewMetrics {
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
}

impl Default for ViewMetrics {
    fn default() -> Self {
        Self::new(0, 0, 1.0)
    }
}

impl ViewMetrics {
    /// Creates normalized physical metrics.
    #[must_use]
    pub fn new(physical_width: u32, physical_height: u32, scale_factor: f64) -> Self {
        Self {
            physical_width,
            physical_height,
            scale_factor: if scale_factor.is_finite() && scale_factor > 0.0 {
                scale_factor
            } else {
                1.0
            },
        }
    }

    #[must_use]
    pub const fn physical_width(self) -> u32 {
        self.physical_width
    }

    #[must_use]
    pub const fn physical_height(self) -> u32 {
        self.physical_height
    }

    #[must_use]
    pub const fn scale_factor(self) -> f64 {
        self.scale_factor
    }

    /// Converts physical dimensions to logical layout dimensions.
    #[must_use]
    pub fn logical_size(self) -> Size {
        Size::new(
            (f64::from(self.physical_width) / self.scale_factor) as f32,
            (f64::from(self.physical_height) / self.scale_factor) as f32,
        )
    }

    #[must_use]
    pub fn logical_width(self) -> f32 {
        self.logical_size().width
    }

    #[must_use]
    pub fn logical_height(self) -> f32 {
        self.logical_size().height
    }
}

/// Lifecycle state retained for one view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewLifecycle {
    #[default]
    Creating,
    Visible,
    Hidden,
    Focused,
    Unfocused,
    Closing,
    Closed,
}

impl ViewLifecycle {
    #[must_use]
    pub const fn is_closed(self) -> bool {
        matches!(self, Self::Closing | Self::Closed)
    }

    #[must_use]
    pub const fn is_visible(self) -> bool {
        matches!(self, Self::Visible | Self::Focused | Self::Unfocused)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HostViewScope(pub Option<(ViewId, ViewLifecycle)>);

/// The complete widget-facing state of one view.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewData {
    pub id: ViewId,
    pub metrics: ViewMetrics,
    pub environment: RuntimeEnvironment,
    pub lifecycle: ViewLifecycle,
    pub focused: bool,
}

impl ViewData {
    /// Creates a primary or auxiliary view with a normalized environment.
    #[must_use]
    pub fn new(id: ViewId, metrics: ViewMetrics, environment: RuntimeEnvironment) -> Self {
        let metrics = ViewMetrics::new(
            metrics.physical_width(),
            metrics.physical_height(),
            metrics.scale_factor(),
        );
        let mut environment = environment.normalized();
        environment.viewport = metrics.logical_size();
        environment.physical_width = metrics.physical_width();
        environment.physical_height = metrics.physical_height();
        environment.scale_factor = metrics.scale_factor();
        Self {
            id,
            metrics,
            environment,
            lifecycle: ViewLifecycle::Creating,
            focused: false,
        }
    }

    /// Returns whether this view can still receive layout or input.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.lifecycle.is_closed()
    }
}

/// A change emitted by a [`ViewController`].
#[derive(Clone, Debug, PartialEq)]
pub enum ViewEvent {
    MetricsChanged(ViewData),
    EnvironmentChanged(ViewData),
    LifecycleChanged {
        previous: ViewLifecycle,
        current: ViewLifecycle,
    },
    FocusChanged(bool),
    /// A widget in this view took primary focus; the platform should
    /// activate this view if it is not already the focused one.
    FocusRequested {
        view_id: ViewId,
        direction: WindowFocusDirection,
    },
    Disposed(ViewId),
}

/// A retained view observer subscription.
pub struct ViewSubscription {
    _listener: Option<ViewListener>,
}

impl fmt::Debug for ViewSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ViewSubscription(..)")
    }
}

type ViewListener = Rc<dyn Fn(ViewEvent)>;

struct ViewState {
    data: ViewData,
    revision: Rc<Cell<u64>>,
    listeners: Vec<Weak<dyn Fn(ViewEvent)>>,
}

// Keep the framework-owned claim separate from an application's own
// GlobalObjectKey for the same controller allocation.
struct ExplicitViewKey;

/// Retained metrics/lifecycle ownership for one view.
#[derive(Clone)]
pub struct ViewController {
    state: Rc<RefCell<ViewState>>,
}

impl fmt::Debug for ViewController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ViewController")
            .field("data", &self.data())
            .field("revision", &self.revision())
            .finish()
    }
}

impl ViewController {
    /// Creates a controller with the supplied initial metrics/environment.
    #[must_use]
    pub fn new(id: ViewId, metrics: ViewMetrics, environment: RuntimeEnvironment) -> Self {
        Self {
            state: Rc::new(RefCell::new(ViewState {
                data: ViewData::new(id, metrics, environment),
                revision: Rc::new(Cell::new(0)),
                listeners: Vec::new(),
            })),
        }
    }

    /// Creates the primary view using Incular's application environment
    /// defaults until the platform publishes real metrics.
    #[must_use]
    pub fn primary(metrics: ViewMetrics) -> Self {
        Self::new(ViewId::PRIMARY, metrics, RuntimeEnvironment::default())
    }

    #[must_use]
    pub fn id(&self) -> ViewId {
        self.state.borrow().data.id
    }

    #[doc(hidden)]
    pub fn same_view(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }

    /// Requests platform focus without claiming that the host granted it.
    /// A host reports the actual result separately with `set_focused`.
    pub fn request_focus(&self) -> bool {
        let view_id = {
            let state = self.state.borrow();
            if state.data.focused || state.data.is_closed() {
                return false;
            }
            state.data.id
        };
        self.notify(ViewEvent::FocusRequested {
            view_id,
            direction: WindowFocusDirection::Forward,
        });
        true
    }

    #[must_use]
    pub fn data(&self) -> ViewData {
        self.state.borrow().data.clone()
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision.get()
    }

    pub(crate) fn revision_cell(&self) -> Rc<Cell<u64>> {
        self.state.borrow().revision.clone()
    }

    /// Subscribes to metrics, environment, focus, lifecycle, and disposal.
    pub fn subscribe(&self, listener: impl Fn(ViewEvent) + 'static) -> ViewSubscription {
        let listener: ViewListener = Rc::new(listener);
        self.state
            .borrow_mut()
            .listeners
            .push(Rc::downgrade(&listener));
        ViewSubscription {
            _listener: Some(listener),
        }
    }

    /// Publishes platform metrics and updates the logical viewport.
    pub fn update_metrics(&self, metrics: ViewMetrics) -> bool {
        let metrics = ViewMetrics::new(
            metrics.physical_width(),
            metrics.physical_height(),
            metrics.scale_factor(),
        );
        let event = {
            let mut state = self.state.borrow_mut();
            if state.data.metrics == metrics || state.data.is_closed() {
                return false;
            }
            state.data.metrics = metrics;
            state.data.environment.viewport = metrics.logical_size();
            state.data.environment.physical_width = metrics.physical_width();
            state.data.environment.physical_height = metrics.physical_height();
            state.data.environment.scale_factor = metrics.scale_factor();
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            ViewEvent::MetricsChanged(state.data.clone())
        };
        self.notify(event);
        true
    }

    /// Publishes the runtime's normalized environment snapshot.
    pub fn set_environment(&self, environment: RuntimeEnvironment) -> bool {
        let event = {
            let mut state = self.state.borrow_mut();
            let mut environment = environment.normalized();
            let metrics = state.data.metrics;
            environment.viewport = metrics.logical_size();
            environment.physical_width = metrics.physical_width();
            environment.physical_height = metrics.physical_height();
            environment.scale_factor = metrics.scale_factor();
            if state.data.environment == environment || state.data.is_closed() {
                return false;
            }
            state.data.environment = environment;
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            ViewEvent::EnvironmentChanged(state.data.clone())
        };
        self.notify(event);
        true
    }

    /// Changes the retained lifecycle state.
    pub fn set_lifecycle(&self, lifecycle: ViewLifecycle) -> bool {
        let event = {
            let mut state = self.state.borrow_mut();
            let previous = state.data.lifecycle;
            if previous == lifecycle || matches!(previous, ViewLifecycle::Closed) {
                return false;
            }
            state.data.lifecycle = lifecycle;
            state.data.focused = matches!(lifecycle, ViewLifecycle::Focused);
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            ViewEvent::LifecycleChanged {
                previous,
                current: lifecycle,
            }
        };
        self.notify(event);
        true
    }

    /// Updates native focus while preserving the widget subtree.
    pub fn set_focused(&self, focused: bool) -> bool {
        let event = {
            let mut state = self.state.borrow_mut();
            if state.data.focused == focused || state.data.is_closed() {
                return false;
            }
            state.data.focused = focused;
            state.data.lifecycle = if focused {
                ViewLifecycle::Focused
            } else {
                ViewLifecycle::Unfocused
            };
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            ViewEvent::FocusChanged(focused)
        };
        self.notify(event);
        true
    }

    /// Performs the closing/closed transition and emits a disposal event.
    pub fn dispose(&self) -> bool {
        let (closing, disposed) = {
            let mut state = self.state.borrow_mut();
            if matches!(
                state.data.lifecycle,
                ViewLifecycle::Closing | ViewLifecycle::Closed
            ) {
                return false;
            }
            let previous = state.data.lifecycle;
            state.data.lifecycle = ViewLifecycle::Closing;
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            let closing = ViewEvent::LifecycleChanged {
                previous,
                current: ViewLifecycle::Closing,
            };
            state.data.lifecycle = ViewLifecycle::Closed;
            state.data.focused = false;
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            (closing, ViewEvent::Disposed(state.data.id))
        };
        self.notify(closing);
        self.notify(disposed);
        true
    }

    fn notify(&self, event: ViewEvent) {
        let listeners = {
            let mut state = self.state.borrow_mut();
            state
                .listeners
                .retain(|listener| listener.strong_count() > 0);
            state
                .listeners
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for listener in listeners {
            listener(event.clone());
        }
    }
}

/// A widget that installs one view's environment and retains its lifecycle.
///
/// A view cannot contain another view. Mounting one below an explicit `View`
/// reports a framework build error, as in Flutter; use a [`ViewAnchor`] to
/// open a side view from inside a view.
#[derive(Clone)]
pub struct View {
    controller: ViewController,
    child: Widget,
    provide_media_query: bool,
}

impl fmt::Debug for View {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("View")
            .field("controller", &self.controller)
            .field("child", &self.child)
            .finish()
    }
}

impl View {
    /// Creates a view with a fresh controller.
    #[must_use]
    pub fn new(id: ViewId, child: impl Into<Widget>) -> Self {
        Self::with_controller(
            ViewController::new(id, ViewMetrics::default(), RuntimeEnvironment::default()),
            child,
        )
    }

    /// Creates a primary view using a fresh retained controller.
    #[must_use]
    pub fn primary(child: impl Into<Widget>) -> Self {
        Self::new(ViewId::PRIMARY, child)
    }

    /// Uses an existing metrics/lifecycle owner. A widget tree can mount a
    /// controller in at most one explicit view at a time.
    #[must_use]
    pub fn with_controller(controller: ViewController, child: impl Into<Widget>) -> Self {
        Self {
            controller,
            child: child.into(),
            provide_media_query: true,
        }
    }

    /// Installs view identity and metrics without synthesizing MediaQuery
    /// data, as Flutter's RawView does. An existing ancestor MediaQuery
    /// remains available. An ordinary View provides its own by default.
    #[must_use]
    pub fn without_media_query(mut self) -> Self {
        self.provide_media_query = false;
        self
    }

    #[must_use]
    pub fn controller(&self) -> ViewController {
        self.controller.clone()
    }

    #[must_use]
    pub fn id(&self) -> ViewId {
        self.controller.id()
    }

    #[must_use]
    pub fn data(&self) -> ViewData {
        self.controller.data()
    }

    /// Flutter's `View.maybeOf`: the nearest explicit or host view. The
    /// dependency invalidates when the view's metrics or lifecycle changes.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<ViewData> {
        crate::LookupBoundary::depend_on::<ViewData>(context).or_else(|| {
            let HostViewScope(Some((id, lifecycle))) =
                crate::LookupBoundary::depend_on::<HostViewScope>(context)?
            else {
                return None;
            };
            let environment = context.host_view_environment();
            let mut data = ViewData::new(
                id,
                ViewMetrics::new(
                    environment.physical_width,
                    environment.physical_height,
                    environment.scale_factor,
                ),
                environment,
            );
            data.lifecycle = lifecycle;
            data.focused = lifecycle == ViewLifecycle::Focused;
            Some(data)
        })
    }

    /// Flutter's `View.of`.
    ///
    /// # Panics
    /// Panics without an enclosing [`View`], where Flutter throws.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> ViewData {
        Self::maybe_of(context).unwrap_or_else(|| {
            assert!(
                !crate::LookupBoundary::debug_is_hiding_provider::<ViewData>(context)
                    && !(context.find::<HostViewScope>().is_some_and(|scope| scope.0.is_some())
                        && crate::LookupBoundary::debug_is_hiding_provider::<HostViewScope>(context)),
                "The context provided to View::of() does have a View widget ancestor, but it is hidden by a LookupBoundary."
            );
            panic!("View::of was called with a context that has no View ancestor");
        })
    }

    /// Builds a retained environment scope that disappears when the view is
    /// closed while preserving the controller for later native events.
    #[must_use]
    pub fn into_widget(self) -> Widget {
        let controller = self.controller;
        let child = self.child;
        let provide_media_query = self.provide_media_query;
        let revision = controller.revision_cell();
        let owner = controller.clone();
        let claim = GlobalObjectKey::for_class::<ExplicitViewKey>(owner.state.clone());
        let view = Widget::stateful_builder(revision, move |context| {
            // This view's own data is published below this builder, so any
            // found here belongs to a surrounding view. Depending on it
            // builds this again when a key carries it into another view.
            assert!(
                context.depend_on::<ViewData>().is_none(),
                "View cannot be mounted within another View: it cannot maintain an independent \
                 render tree at its current location. Use a ViewAnchor to open a side view",
            );
            let data = controller.data();
            let child: Widget = Visibility::new(child.clone())
                .visible(!data.is_closed())
                .into();
            let media = provide_media_query.then(|| data.environment.clone());
            let child = Widget::environment_scope(data, child);
            if let Some(environment) = media {
                Widget::environment_scope(environment, child)
            } else {
                child
            }
        })
        .with_key(claim);
        // The external widget can have its own key without overriding the
        // controller claim, just as View owns an internally keyed RawView.
        Widget::environment_scope(owner, view)
    }

    /// Alias for [`Self::into_widget`].
    #[must_use]
    pub fn widget(self) -> Widget {
        self.into_widget()
    }
}

impl From<View> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: View) -> Self {
        value.into_widget()
    }
}

struct CollectionMemberKey;

#[derive(Default)]
struct ViewCollectionSnapshot(RefCell<Option<Widget>>);

impl ViewCollectionSnapshot {
    fn build_or_hold(&self, error: Option<&str>, build: impl FnOnce() -> Widget) -> Widget {
        if let Some(message) = error {
            // Copy the prior descriptor before reporting so a report handler
            // cannot re-enter a borrow of the retained snapshot.
            let previous = self.0.borrow().clone();
            let details = FlutterErrorDetails::new(message)
                .library("widgets library")
                .context(ErrorDescription::new("while updating a ViewCollection"));
            FlutterError::report_error(&details);
            return previous
                .unwrap_or_else(|| crate::ErrorWidget::from_build_error(&details, message));
        }
        let next = build();
        let _ = self.0.replace(Some(next.clone()));
        next
    }
}

#[derive(Default)]
struct AnchoredCollectionSnapshot(ViewCollectionSnapshot);

/// A root-level collection of independently owned views.
///
/// The primary view, if present, uses the application's existing host window.
/// Other views use the same native host and lifetime rules as [`ViewAnchor`].
/// An empty collection does not request a window or paint any content; the
/// application still owns its primary host window.
#[derive(Clone, Debug, Default)]
pub struct ViewCollection {
    views: Vec<View>,
    groups: Vec<ViewCollection>,
}

impl ViewCollection {
    /// Collects an ordered snapshot of view descriptors.
    ///
    /// An ordinary render widget cannot occupy a view slot:
    ///
    /// ```compile_fail
    /// use incular_widgets::{Color, ColoredBox, ViewCollection};
    /// let _ = ViewCollection::new([ColoredBox::empty(Color::WHITE)]);
    /// ```
    #[must_use]
    pub fn new(views: impl IntoIterator<Item = View>) -> Self {
        Self {
            views: views.into_iter().collect(),
            groups: Vec::new(),
        }
    }

    /// The collection's direct view descriptors in their declared order.
    #[must_use]
    pub fn views(&self) -> &[View] {
        &self.views
    }

    /// Adds a nested group after the direct views and any previous groups.
    #[must_use]
    pub fn with_group(mut self, group: Self) -> Self {
        self.groups.push(group);
        self
    }

    /// Nested groups in declaration order.
    #[must_use]
    pub fn groups(&self) -> &[Self] {
        &self.groups
    }

    fn find_view_id(&self, predicate: &mut impl FnMut(ViewId) -> bool) -> Option<ViewId> {
        self.views
            .iter()
            .map(View::id)
            .find(|id| predicate(*id))
            .or_else(|| {
                self.groups
                    .iter()
                    .find_map(|group| group.find_view_id(predicate))
            })
    }

    fn duplicate_id(&self) -> Option<ViewId> {
        let mut ids = std::collections::HashSet::new();
        self.find_view_id(&mut |id| !ids.insert(id))
    }

    fn widgets(&self, inline_primary: bool) -> impl Iterator<Item = Widget> + '_ {
        self.views
            .iter()
            .cloned()
            .map(move |view| {
                let inline = inline_primary && view.id() == ViewId::PRIMARY;
                Self::member(view, inline)
            })
            .chain(
                self.groups
                    .iter()
                    .map(move |group| group.branch(inline_primary)),
            )
    }

    fn branch(&self, inline_primary: bool) -> Widget {
        let fit = if inline_primary {
            incular_config::StackFit::Expand
        } else {
            incular_config::StackFit::Passthrough
        };
        let stack = crate::Stack::new(self.widgets(inline_primary)).fit(fit);
        if inline_primary {
            stack.into()
        } else {
            stack.clip_behavior(incular_config::Clip::None).into()
        }
    }

    fn member(view: View, inline: bool) -> Widget {
        let key = GlobalObjectKey::for_class::<CollectionMemberKey>(view.controller.state.clone());
        let child = if inline {
            view.into_widget()
        } else {
            ViewAnchor::with_view(view, crate::SizedBox::shrink()).into_widget()
        };
        child.with_key(key)
    }

    /// Mounts the collection. An explicit [`View`] ancestor or a repeated
    /// ID reports a framework build error before a new member is attached.
    /// A duplicate-ID update leaves an already mounted valid snapshot in place.
    /// Use [`ViewAnchor::with_view_collection`] for side views.
    #[must_use]
    pub fn into_widget(self) -> Widget {
        let error = self
            .duplicate_id()
            .map(|id| format!("ViewCollection contains view {} more than once", id.get()));
        Widget::with_mounted_value(ViewCollectionSnapshot::default, move |snapshot, context| {
            assert!(
                context.find::<ViewController>().is_none(),
                "ViewCollection cannot be mounted within an explicit View",
            );
            snapshot.build_or_hold(error.as_deref(), || self.branch(true))
        })
    }
}

impl From<ViewCollection> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ViewCollection) -> Self {
        value.into_widget()
    }
}

/// Request sent to an auxiliary-view host for a view anchor.
#[derive(Clone, Debug, PartialEq)]
pub struct AuxiliaryViewRequest {
    pub view_id: ViewId,
    pub child: Widget,
    pub metrics: ViewMetrics,
    pub environment: RuntimeEnvironment,
    pub anchor: Rect,
    /// Optional work-area geometry policy for hosts that can place native
    /// top-level windows. The anchor is in the owner's logical coordinates.
    pub positioner: Option<crate::WindowPositioner>,
    pub title: Option<String>,
}

/// Opaque identity returned by an auxiliary-view host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AuxiliaryViewHandle {
    pub view_id: ViewId,
    pub token: u64,
}

/// Why an auxiliary view could not be created or updated.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AuxiliaryViewError {
    /// The selected backend has no secondary-window capability.
    #[error("auxiliary views are unsupported")]
    Unsupported,
    /// The backend rejected a request or a stale handle.
    #[error("auxiliary view rejected: {0}")]
    Rejected(String),
    /// The request contains an invalid anchor or closed view.
    #[error("invalid auxiliary view: {0}")]
    Invalid(String),
}

/// Backend-neutral creation/update/disposal boundary for [`ViewAnchor`].
pub trait AuxiliaryViewHost: 'static {
    fn create(
        &self,
        request: AuxiliaryViewRequest,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError>;

    fn update(
        &self,
        handle: AuxiliaryViewHandle,
        request: AuxiliaryViewRequest,
    ) -> Result<(), AuxiliaryViewError>;

    fn dispose(&self, handle: AuxiliaryViewHandle);

    /// An optional host hook for a mounted View's actual controller.
    fn create_attached(
        &self,
        request: AuxiliaryViewRequest,
        _controller: &ViewController,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
        self.create(request)
    }

    /// Updates the side view through the same real controller, when supported.
    fn update_attached(
        &self,
        handle: AuxiliaryViewHandle,
        request: AuxiliaryViewRequest,
        _controller: &ViewController,
    ) -> Result<(), AuxiliaryViewError> {
        self.update(handle, request)
    }
}

#[derive(Clone, Default)]
pub(crate) struct HostAuxiliaryViews(pub Option<Rc<dyn AuxiliaryViewHost>>);

impl PartialEq for HostAuxiliaryViews {
    fn eq(&self, other: &Self) -> bool {
        match (self.0.as_ref(), other.0.as_ref()) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// Deterministic no-op host used when the platform has no auxiliary-view
/// capability.  It never allocates a fake handle or claims success.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAuxiliaryViewHost;

impl AuxiliaryViewHost for NoopAuxiliaryViewHost {
    fn create(
        &self,
        _request: AuxiliaryViewRequest,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
        Err(AuxiliaryViewError::Unsupported)
    }

    fn update(
        &self,
        _handle: AuxiliaryViewHandle,
        _request: AuxiliaryViewRequest,
    ) -> Result<(), AuxiliaryViewError> {
        Err(AuxiliaryViewError::Unsupported)
    }

    fn dispose(&self, _handle: AuxiliaryViewHandle) {}
}

struct ViewAnchorState {
    data: ViewAnchorData,
    active: Option<AuxiliaryViewHandle>,
    mount_owner: Weak<()>,
    last_request: Option<AuxiliaryViewRequest>,
    last_error: Option<AuxiliaryViewError>,
    revision: Rc<Cell<u64>>,
    listeners: Vec<Weak<dyn Fn(ViewAnchorData)>>,
}

/// Ambient state exposed to a view-anchor child.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewAnchorData {
    pub view_id: Option<ViewId>,
    pub anchor: Rect,
    pub attached: bool,
    pub last_error: Option<String>,
}

struct ViewAnchorInner {
    host: Rc<dyn AuxiliaryViewHost>,
    inherited_host: RefCell<HostAuxiliaryViews>,
    state: RefCell<ViewAnchorState>,
}

impl Drop for ViewAnchorInner {
    fn drop(&mut self) {
        if let Some(handle) = self.state.get_mut().active.take() {
            let host = self
                .inherited_host
                .get_mut()
                .0
                .as_ref()
                .unwrap_or(&self.host);
            host.dispose(handle);
        }
    }
}

/// Retained owner of one anchored auxiliary view.
#[derive(Clone)]
pub struct ViewAnchorController {
    inner: Rc<ViewAnchorInner>,
}

impl fmt::Debug for ViewAnchorController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ViewAnchorController")
            .field("data", &self.data())
            .field("handle", &self.active_handle())
            .finish()
    }
}

impl ViewAnchorController {
    /// Creates a controller using the deterministic unsupported host.
    #[must_use]
    pub fn new() -> Self {
        Self::with_host(Rc::new(NoopAuxiliaryViewHost))
    }

    /// Creates a controller connected to an application/platform host.
    #[must_use]
    pub fn with_host(host: Rc<dyn AuxiliaryViewHost>) -> Self {
        Self {
            inner: Rc::new(ViewAnchorInner {
                host,
                inherited_host: RefCell::new(HostAuxiliaryViews::default()),
                state: RefCell::new(ViewAnchorState {
                    data: ViewAnchorData::default(),
                    active: None,
                    mount_owner: Weak::new(),
                    last_request: None,
                    last_error: None,
                    revision: Rc::new(Cell::new(0)),
                    listeners: Vec::new(),
                }),
            }),
        }
    }

    #[must_use]
    pub fn data(&self) -> ViewAnchorData {
        self.inner.state.borrow().data.clone()
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.inner.state.borrow().revision.get()
    }

    #[must_use]
    pub fn active_handle(&self) -> Option<AuxiliaryViewHandle> {
        self.inner.state.borrow().active
    }

    #[must_use]
    pub fn last_error(&self) -> Option<AuxiliaryViewError> {
        self.inner.state.borrow().last_error.clone()
    }

    pub fn subscribe(&self, listener: impl Fn(ViewAnchorData) + 'static) -> ViewAnchorSubscription {
        let listener: ViewAnchorListener = Rc::new(listener);
        self.inner
            .state
            .borrow_mut()
            .listeners
            .push(Rc::downgrade(&listener));
        ViewAnchorSubscription {
            _listener: Some(listener),
        }
    }

    /// Creates or updates the host-owned side view, coalescing identical
    /// requests so a layout rebuild does not recreate native windows.
    pub fn sync(
        &self,
        request: AuxiliaryViewRequest,
    ) -> Result<AuxiliaryViewOutcome, AuxiliaryViewError> {
        self.sync_with_view(request, None)
    }

    fn sync_with_view(
        &self,
        request: AuxiliaryViewRequest,
        controller: Option<&ViewController>,
    ) -> Result<AuxiliaryViewOutcome, AuxiliaryViewError> {
        if request.environment.window_focused && request.metrics.scale_factor() <= 0.0 {
            return self.fail(AuxiliaryViewError::Invalid(
                "focused auxiliary views require a valid scale factor".into(),
            ));
        }
        let mut existing = {
            let state = self.inner.state.borrow();
            if state.last_request.as_ref() == Some(&request) && state.active.is_some() {
                return Ok(AuxiliaryViewOutcome::Unchanged(state.active));
            }
            state.active
        };
        if existing.is_some_and(|handle| handle.view_id != request.view_id) {
            self.detach();
            existing = None;
        }
        let host = self.host();
        let outcome = if let Some(handle) = existing {
            let result = match controller {
                Some(controller) => host.update_attached(handle, request.clone(), controller),
                None => host.update(handle, request.clone()),
            };
            match result {
                Ok(()) => AuxiliaryViewOutcome::Updated(handle),
                Err(error) => return self.fail(error),
            }
        } else {
            let result = match controller {
                Some(controller) => host.create_attached(request.clone(), controller),
                None => host.create(request.clone()),
            };
            match result {
                Ok(handle) => AuxiliaryViewOutcome::Created(handle),
                Err(error) => return self.fail(error),
            }
        };
        {
            let mut state = self.inner.state.borrow_mut();
            let handle = match outcome {
                AuxiliaryViewOutcome::Created(handle)
                | AuxiliaryViewOutcome::Updated(handle)
                | AuxiliaryViewOutcome::Unchanged(Some(handle)) => Some(handle),
                AuxiliaryViewOutcome::Unchanged(None) => None,
            };
            state.active = handle;
            state.last_request = Some(request.clone());
            state.last_error = None;
            state.data = ViewAnchorData {
                view_id: Some(request.view_id),
                anchor: request.anchor,
                attached: handle.is_some(),
                last_error: None,
            };
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
        }
        self.notify();
        Ok(outcome)
    }

    /// Creates or updates an anchor using the last request's other fields.
    pub fn update_anchor(&self, anchor: Rect) -> Result<AuxiliaryViewOutcome, AuxiliaryViewError> {
        let request = self
            .inner
            .state
            .borrow()
            .last_request
            .clone()
            .ok_or_else(|| AuxiliaryViewError::Invalid("anchor has not been attached".into()))?;
        self.sync(AuxiliaryViewRequest { anchor, ..request })
    }

    /// Disposes the host-owned side view while retaining the controller.
    pub fn detach(&self) -> bool {
        let handle = {
            let mut state = self.inner.state.borrow_mut();
            let handle = state.active.take();
            if handle.is_none() && !state.data.attached {
                return false;
            }
            state.data.attached = false;
            state.data.last_error = None;
            state.last_request = None;
            state.last_error = None;
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            handle
        };
        if let Some(handle) = handle {
            self.host().dispose(handle);
        }
        self.notify();
        true
    }

    fn host(&self) -> Rc<dyn AuxiliaryViewHost> {
        self.inner
            .inherited_host
            .borrow()
            .0
            .as_ref()
            .unwrap_or(&self.inner.host)
            .clone()
    }

    fn set_inherited_host(&self, host: HostAuxiliaryViews) {
        let unchanged = *self.inner.inherited_host.borrow() == host;
        if !unchanged {
            self.detach();
            self.inner.inherited_host.replace(host);
        }
    }

    fn claim_mount(&self, owner: &Rc<()>) -> bool {
        let mut state = self.inner.state.borrow_mut();
        if state
            .mount_owner
            .upgrade()
            .is_some_and(|active| !Rc::ptr_eq(&active, owner))
        {
            return false;
        }
        state.mount_owner = Rc::downgrade(owner);
        true
    }

    fn release_mount(&self, owner: &Rc<()>) {
        let owned = {
            let mut state = self.inner.state.borrow_mut();
            let owned = Weak::ptr_eq(&state.mount_owner, &Rc::downgrade(owner));
            if owned {
                state.mount_owner = Weak::new();
            }
            owned
        };
        if owned {
            self.detach();
        }
    }

    fn fail(&self, error: AuxiliaryViewError) -> Result<AuxiliaryViewOutcome, AuxiliaryViewError> {
        {
            let mut state = self.inner.state.borrow_mut();
            if state.last_error.as_ref() == Some(&error)
                && state.data.attached == state.active.is_some()
            {
                return Err(error);
            }
            state.last_error = Some(error.clone());
            state.data.last_error = Some(error.to_string());
            state.data.attached = state.active.is_some();
            state.revision.set(
                state
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
        }
        self.notify();
        Err(error)
    }

    fn notify(&self) {
        let (data, listeners) = {
            let mut state = self.inner.state.borrow_mut();
            state
                .listeners
                .retain(|listener| listener.strong_count() > 0);
            (
                state.data.clone(),
                state
                    .listeners
                    .iter()
                    .filter_map(Weak::upgrade)
                    .collect::<Vec<_>>(),
            )
        };
        for listener in listeners {
            listener(data.clone());
        }
    }
}

impl Default for ViewAnchorController {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of synchronizing a side view with its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuxiliaryViewOutcome {
    Created(AuxiliaryViewHandle),
    Updated(AuxiliaryViewHandle),
    Unchanged(Option<AuxiliaryViewHandle>),
}

/// Keeps an anchor observer alive.
pub struct ViewAnchorSubscription {
    _listener: Option<ViewAnchorListener>,
}

impl fmt::Debug for ViewAnchorSubscription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ViewAnchorSubscription(..)")
    }
}

type ViewAnchorListener = Rc<dyn Fn(ViewAnchorData)>;

/// A child widget paired with a host-owned auxiliary view.
#[derive(Clone)]
pub struct ViewAnchor {
    view: Option<View>,
    child: Widget,
    controller: ViewAnchorController,
    use_inherited_host: bool,
    anchor: Rect,
    positioner: Option<crate::WindowPositioner>,
    title: Option<String>,
}

impl fmt::Debug for ViewAnchor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ViewAnchor")
            .field("view", &self.view)
            .field("controller", &self.controller)
            .field("anchor", &self.anchor)
            .field("positioner", &self.positioner)
            .field("title", &self.title)
            .finish()
    }
}

impl ViewAnchor {
    /// Creates an anchor with no side view.  This is an intentional detached
    /// state, not a fake auxiliary window.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            view: None,
            child: child.into(),
            controller: ViewAnchorController::default(),
            use_inherited_host: true,
            anchor: Rect::default(),
            positioner: None,
            title: None,
        }
    }

    /// Creates an anchor for a side view.
    ///
    /// The side slot takes a [`View`], never a painted widget, keyed or not:
    ///
    /// ```compile_fail,E0308
    /// use incular_widgets::{Color, ColoredBox, SizedBox, ViewAnchor, Widget};
    /// let keyed = Widget::from(ColoredBox::empty(Color::WHITE)).with_key("moved");
    /// let _ = ViewAnchor::with_view(keyed, SizedBox::shrink());
    /// ```
    ///
    /// ```compile_fail,E0308
    /// use incular_widgets::{Color, ColoredBox, SizedBox, ViewAnchor};
    /// let _ = ViewAnchor::with_view(ColoredBox::empty(Color::WHITE), SizedBox::shrink());
    /// ```
    #[must_use]
    pub fn with_view(view: View, child: impl Into<Widget>) -> Self {
        Self {
            view: Some(view),
            child: child.into(),
            controller: ViewAnchorController::default(),
            use_inherited_host: true,
            anchor: Rect::default(),
            positioner: None,
            title: None,
        }
    }

    /// Keeps one ordinary child in the surrounding view while presenting all
    /// members of a collection as independent auxiliary views.
    ///
    /// Each side view retains its own anchor and window lifetime. The
    /// result is a widget rather than a single-window anchor controller.
    #[must_use]
    pub fn with_view_collection(collection: ViewCollection, child: impl Into<Widget>) -> Widget {
        let child = child.into();
        let error = collection
            .duplicate_id()
            .map(|id| format!("ViewCollection contains view {} more than once", id.get()))
            .or_else(|| {
                collection
                    .find_view_id(&mut |id| id == ViewId::PRIMARY)
                    .map(|_| {
                        String::from(
                            "ViewCollection cannot attach the primary view as an auxiliary view",
                        )
                    })
            });
        Widget::with_mounted_value(AnchoredCollectionSnapshot::default, move |snapshot, _| {
            snapshot.0.build_or_hold(error.as_deref(), || {
                crate::Stack::new(std::iter::once(child.clone()).chain(collection.widgets(false)))
                    .fit(incular_config::StackFit::Passthrough)
                    .clip_behavior(incular_config::Clip::None)
                    .into()
            })
        })
    }

    /// Reuses an existing retained anchor owner.
    #[must_use]
    pub fn with_controller(mut self, controller: ViewAnchorController) -> Self {
        self.controller = controller;
        self.use_inherited_host = false;
        self
    }

    /// Installs a platform/runtime auxiliary-view host.
    #[must_use]
    pub fn host(self, host: Rc<dyn AuxiliaryViewHost>) -> Self {
        self.with_controller(ViewAnchorController::with_host(host))
    }

    /// Sets the anchor rectangle in surrounding-view logical coordinates.
    #[must_use]
    pub fn anchor(mut self, anchor: Rect) -> Self {
        self.anchor = anchor;
        self
    }

    /// Opts the side view into parent-relative placement on native hosts
    /// that expose top-level positioning and monitor work areas.
    #[must_use]
    pub fn positioner(mut self, positioner: crate::WindowPositioner) -> Self {
        self.positioner = Some(positioner);
        self
    }

    /// Sets the optional native title for the auxiliary view.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    #[must_use]
    pub fn controller(&self) -> ViewAnchorController {
        self.controller.clone()
    }

    #[must_use]
    pub fn view(&self) -> Option<View> {
        self.view.clone()
    }

    /// Keeps the surrounding child in place while synchronizing the side view
    /// with the retained host owner.
    #[must_use]
    pub fn into_widget(self) -> Widget {
        let view = self.view;
        let child = self.child;
        let controller = self.controller;
        let use_inherited_host = self.use_inherited_host;
        let anchor = self.anchor;
        let positioner = self.positioner;
        let title = self.title;
        Widget::mount_scoped_builder(ViewAnchorMount::new, move |mounted, context| {
            let retained_controller;
            let controller = if use_inherited_host {
                retained_controller = mounted.default_controller(&controller);
                retained_controller.set_inherited_host(
                    context
                        .depend_on::<HostAuxiliaryViews>()
                        .unwrap_or_default(),
                );
                &retained_controller
            } else {
                &controller
            };
            if !mounted.bind(controller, view.as_ref(), use_inherited_host) {
                // A controller can own at most one side view. A second
                // mount must neither mutate nor release the first one.
                return Widget::environment_scope(
                    ViewAnchorData {
                        last_error: Some(
                            "ViewAnchorController already belongs to another mounted anchor".into(),
                        ),
                        ..ViewAnchorData::default()
                    },
                    child.clone(),
                );
            }
            if let Some((view, data)) = view
                .as_ref()
                .map(|view| (view, view.data()))
                .filter(|(_, data)| !data.is_closed())
            {
                let request = AuxiliaryViewRequest {
                    view_id: data.id,
                    child: view.child.clone(),
                    metrics: data.metrics,
                    environment: data.environment.clone(),
                    anchor,
                    positioner,
                    title: title.clone(),
                };
                let _ = controller.sync_with_view(request, Some(&view.controller));
            } else {
                controller.detach();
            }
            Widget::environment_scope(controller.data(), child.clone())
        })
    }

    /// Alias for [`Self::into_widget`].
    #[must_use]
    pub fn widget(self) -> Widget {
        self.into_widget()
    }
}

struct ViewAnchorMount {
    owner: Rc<()>,
    revision: Rc<RefCell<Rc<Cell<u64>>>>,
    anchor: RefCell<Option<(ViewAnchorController, ViewAnchorSubscription, bool)>>,
    view: RefCell<Option<(ViewController, ViewSubscription)>>,
}

impl ViewAnchorMount {
    fn new(revision: Rc<Cell<u64>>) -> Self {
        Self {
            owner: Rc::new(()),
            revision: Rc::new(RefCell::new(revision)),
            anchor: RefCell::new(None),
            view: RefCell::new(None),
        }
    }

    fn invalidate(revision: &RefCell<Rc<Cell<u64>>>) {
        let revision = revision.borrow();
        revision.set(revision.get().checked_add(1).expect("revision exhausted"));
    }

    fn default_controller(&self, initial: &ViewAnchorController) -> ViewAnchorController {
        self.anchor
            .borrow()
            .as_ref()
            .filter(|(_, _, default)| *default)
            .map_or_else(|| initial.clone(), |(controller, _, _)| controller.clone())
    }

    fn bind(&self, controller: &ViewAnchorController, view: Option<&View>, default: bool) -> bool {
        let same_controller =
            self.anchor
                .borrow()
                .as_ref()
                .is_some_and(|(current, _, current_default)| {
                    *current_default == default && Rc::ptr_eq(&current.inner, &controller.inner)
                });
        if !same_controller {
            self.release_anchor();
            if !controller.claim_mount(&self.owner) {
                return false;
            }
            let revision = self.revision.clone();
            let subscription = controller.subscribe(move |_| Self::invalidate(&revision));
            self.anchor
                .replace(Some((controller.clone(), subscription, default)));
        }

        let same_view = match (&*self.view.borrow(), view) {
            (None, None) => true,
            (Some((current, _)), Some(view)) => current.same_view(&view.controller),
            _ => false,
        };
        if !same_view {
            let binding = view.map(|view| {
                let controller = view.controller();
                let revision = self.revision.clone();
                let subscription = controller.subscribe(move |event| {
                    if matches!(
                        event,
                        ViewEvent::MetricsChanged(_)
                            | ViewEvent::EnvironmentChanged(_)
                            | ViewEvent::Disposed(_)
                    ) {
                        Self::invalidate(&revision);
                    }
                });
                (controller, subscription)
            });
            self.view.replace(binding);
        }
        true
    }

    fn release_anchor(&self) {
        let current = self.anchor.borrow_mut().take();
        if let Some((controller, subscription, _)) = current {
            drop(subscription);
            controller.release_mount(&self.owner);
        }
        self.view.replace(None);
    }
}

impl Drop for ViewAnchorMount {
    fn drop(&mut self) {
        self.release_anchor();
    }
}

impl crate::tree::RetainedState for ViewAnchorMount {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.release_anchor();
    }

    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        self.revision.replace(revision);
    }
}

impl From<ViewAnchor> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ViewAnchor) -> Self {
        value.into_widget()
    }
}
