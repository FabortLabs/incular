//! Opening and controlling native windows from anywhere in a widget tree.
//!
//! This is Flutter's `WindowRegistry` and its window controllers. Flutter
//! creates a controller, then registers it with a builder so that a
//! `WindowManager` at the root renders it. Here one call does both.

use std::{fmt, rc::Rc};

use incular_core::{Offset, Size};
use incular_platform::{
    ApplicationSwitcherDescription, DeviceOrientation, Fullscreen, LogicalSizeLimits, SystemUiMode,
    SystemUiOverlay, WindowId, WindowKind, WindowOperation, WindowOptions, WindowOptionsError,
    WindowPlacement,
};

use crate::{BuildContext, Widget, WindowScope, WindowScopeData};

/// Why a window did not open.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WindowOpenError {
    #[error("invalid window options: {0}")]
    Options(#[from] WindowOptionsError),
    #[error("the parent window {0} is not open")]
    UnknownParent(WindowId),
    /// There is no window system, or it cannot place a window beside its
    /// parent, as browsers and Wayland cannot. Show the content in an overlay instead.
    #[error("this window system cannot show a {0:?} window")]
    Unsupported(WindowKind),
    #[error("the window could not open: {0}")]
    Failed(String),
}

type CloseRequested = Box<dyn FnMut() -> bool>;
type Destroyed = Box<dyn FnOnce()>;

/// What an application does when one of its windows closes: Flutter's window
/// controller delegates.
#[derive(Default)]
pub struct WindowDelegate {
    close_requested: Option<CloseRequested>,
    closing: Option<Destroyed>,
    destroyed: Option<Destroyed>,
}

impl WindowDelegate {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs when the user asks to close the window. Return `false` to keep it
    /// open, for example to ask about unsaved work first. Closing the window
    /// from code does not ask.
    #[must_use]
    pub fn on_close_requested(mut self, callback: impl FnMut() -> bool + 'static) -> Self {
        self.close_requested = Some(Box::new(callback));
        self
    }

    /// Runs right before the window goes, however it closes, while
    /// [`WindowController`] still tells its size and place.
    #[must_use]
    pub fn on_closing(mut self, callback: impl FnOnce() + 'static) -> Self {
        self.closing = Some(Box::new(callback));
        self
    }

    /// Runs once the window is gone, however it closed.
    #[must_use]
    pub fn on_destroyed(mut self, callback: impl FnOnce() + 'static) -> Self {
        self.destroyed = Some(Box::new(callback));
        self
    }

    #[doc(hidden)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.close_requested.is_none() && self.closing.is_none() && self.destroyed.is_none()
    }

    /// Whether the window may close.
    #[doc(hidden)]
    pub fn close_requested(&mut self) -> bool {
        self.close_requested.as_mut().is_none_or(|ask| ask())
    }

    #[doc(hidden)]
    pub fn take_closing(&mut self) -> Option<Box<dyn FnOnce()>> {
        self.closing.take()
    }

    #[doc(hidden)]
    pub fn destroyed(self) {
        if let Some(callback) = self.destroyed {
            callback();
        }
    }
}

impl fmt::Debug for WindowDelegate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WindowDelegate")
            .field("close_requested", &self.close_requested.is_some())
            .field("destroyed", &self.destroyed.is_some())
            .finish()
    }
}

/// The application behind a [`WindowRegistry`]. The runtime implements it.
pub trait WindowHost: 'static {
    fn open(
        &self,
        options: WindowOptions,
        content: Widget,
        delegate: WindowDelegate,
    ) -> Result<WindowId, WindowOpenError>;

    /// Replaces a window's delegate. Returns `false` if the window is gone.
    fn set_delegate(&self, window: WindowId, delegate: WindowDelegate) -> bool;

    /// Queues an operation. Returns `false` if the application stopped.
    fn operate(&self, window: WindowId, operation: WindowOperation) -> bool;

    /// Every open window, oldest slot first.
    fn windows(&self) -> Vec<WindowId>;

    /// What is known about an open window.
    fn window(&self, window: WindowId) -> Option<WindowScopeData>;

    /// A window's top-left corner in its parent's client area.
    fn offset_from_parent(&self, window: WindowId) -> Option<Offset>;

    /// The top-left corner of a window's client area in its parent's.
    fn client_offset_from_parent(&self, window: WindowId) -> Option<Offset>;
}

/// Opens top-level windows from inside a widget tree.
///
/// ```
/// use incular_platform::WindowOptions;
/// use incular_widgets::{Builder, Text, WindowDelegate, WindowRegistry, WindowScope};
///
/// let root = Builder::new(|context| {
///     let windows = WindowRegistry::maybe_of(context);
///     let this = WindowScope::maybe_of(context);
///     let ask = move || {
///         let (Some(windows), Some(this)) = (&windows, &this) else { return };
///         // A dialog with a parent is modal.
///         let _ = windows.open(
///             WindowOptions::dialog("Delete file?").with_parent(this.id).shrink_wrap(),
///             Text::new("This cannot be undone."),
///             WindowDelegate::new(),
///         );
///     };
///     # let _ = ask;
///     Text::new("Delete").into()
/// });
/// # let _ = root;
/// ```
#[derive(Clone)]
pub struct WindowRegistry(Rc<dyn WindowHost>);

impl WindowRegistry {
    #[doc(hidden)]
    #[must_use]
    pub fn from_host(host: Rc<dyn WindowHost>) -> Self {
        Self(host)
    }

    /// The registry of the application showing this widget. `None` outside
    /// one, such as in a bare widget test.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.depend_on::<HostWindows>()?.0
    }

    /// # Panics
    /// Panics when no application shows this widget. See [`Self::maybe_of`].
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).expect("WindowRegistry has no application to open windows in")
    }

    /// Opens a window showing `content`, which is a tree of its own: it does
    /// not inherit values from the widget that opened it.
    ///
    /// # Errors
    /// Options that contradict each other, a parent that has closed, or a
    /// kind of window this window system does not have.
    pub fn open(
        &self,
        options: WindowOptions,
        content: impl Into<Widget>,
        delegate: WindowDelegate,
    ) -> Result<WindowController, WindowOpenError> {
        let id = self.0.open(options, content.into(), delegate)?;
        Ok(self.controller(id))
    }

    /// Every open window of the application.
    #[must_use]
    pub fn windows(&self) -> Vec<WindowController> {
        self.0
            .windows()
            .into_iter()
            .map(|id| self.controller(id))
            .collect()
    }

    /// Controls one window. A closed window's controller does nothing.
    #[must_use]
    pub fn controller(&self, window: WindowId) -> WindowController {
        WindowController {
            id: window,
            host: self.0.clone(),
        }
    }
}

/// The registry of a system without windows: Flutter's
/// `createDefaultWindowingOwner`. Opening any kind of window returns
/// [`WindowOpenError::Unsupported`], and there are none to list. Use it as the
/// fallback where [`WindowRegistry::maybe_of`] finds no application.
impl Default for WindowRegistry {
    fn default() -> Self {
        Self(Rc::new(NoWindows))
    }
}

struct NoWindows;

impl WindowHost for NoWindows {
    fn open(
        &self,
        options: WindowOptions,
        _content: Widget,
        _delegate: WindowDelegate,
    ) -> Result<WindowId, WindowOpenError> {
        Err(WindowOpenError::Unsupported(options.kind))
    }

    fn set_delegate(&self, _window: WindowId, _delegate: WindowDelegate) -> bool {
        false
    }

    fn operate(&self, _window: WindowId, _operation: WindowOperation) -> bool {
        false
    }

    fn windows(&self) -> Vec<WindowId> {
        Vec::new()
    }

    fn window(&self, _window: WindowId) -> Option<WindowScopeData> {
        None
    }

    fn offset_from_parent(&self, _window: WindowId) -> Option<Offset> {
        None
    }

    fn client_offset_from_parent(&self, _window: WindowId) -> Option<Offset> {
        None
    }
}

impl PartialEq for WindowRegistry {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for WindowRegistry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("WindowRegistry")
            .field(&self.0.windows())
            .finish()
    }
}

/// Reads and changes one native window. Changes are requests: the window
/// system may adjust or refuse them, and [`Self::data`] tells what it did.
#[derive(Clone)]
pub struct WindowController {
    id: WindowId,
    host: Rc<dyn WindowHost>,
}

impl WindowController {
    /// The window showing this widget. `None` outside an application, such as
    /// in a bare widget test. The widget does not rebuild when the window
    /// changes; use [`WindowScope`](crate::WindowScope) for that.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        let id = WindowScope::id_of(context)?;
        Some(context.find::<HostWindows>()?.0?.controller(id))
    }

    /// # Panics
    /// Panics when no application shows this widget. See [`Self::maybe_of`].
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).expect("WindowController has no containing native window")
    }

    #[must_use]
    pub const fn id(&self) -> WindowId {
        self.id
    }

    /// The window's current state, or `None` once it has closed.
    #[must_use]
    pub fn data(&self) -> Option<WindowScopeData> {
        self.host.window(self.id)
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        self.data().is_some()
    }

    /// The window this one belongs to.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        Some(Self {
            id: self.data()?.parent?,
            host: self.host.clone(),
        })
    }

    /// Where the window's top-left corner is in its parent's client area, in
    /// logical pixels. `None` until it is placed.
    #[must_use]
    pub fn offset_from_parent(&self) -> Option<Offset> {
        self.host.offset_from_parent(self.id)
    }

    /// The same for the window's client area, inside its decorations. Add it
    /// to a position in this window to get the position in the parent.
    #[must_use]
    pub fn client_offset_from_parent(&self) -> Option<Offset> {
        self.host.client_offset_from_parent(self.id)
    }

    /// Replaces the window's delegate.
    pub fn set_delegate(&self, delegate: WindowDelegate) {
        self.host.set_delegate(self.id, delegate);
    }

    pub fn set_title(&self, title: impl Into<String>) {
        self.operate(WindowOperation::SetTitle(title.into()));
    }

    pub fn set_size(&self, size: Size) {
        self.operate(WindowOperation::SetLogicalSize(size));
    }

    pub fn set_size_limits(&self, limits: LogicalSizeLimits) {
        self.operate(WindowOperation::SetLogicalSizeLimits(limits));
    }

    /// Brings the window to the front and gives it the keyboard, restoring it
    /// if it is minimized. For a popup this activates the window it belongs
    /// to; a tooltip never activates.
    pub fn activate(&self) {
        self.operate(WindowOperation::RequestFocus);
    }

    pub fn set_maximized(&self, maximized: bool) {
        self.operate(WindowOperation::SetMaximized(maximized));
    }

    /// Does nothing for a window that belongs to another.
    pub fn set_minimized(&self, minimized: bool) {
        self.operate(WindowOperation::SetMinimized(minimized));
    }

    pub fn set_fullscreen(&self, fullscreen: Option<Fullscreen>) {
        self.operate(WindowOperation::SetFullscreen(fullscreen));
    }

    /// Moves a satellite to another parent. It stays where it is on screen.
    /// A parent that belongs to the satellite itself is refused.
    pub fn set_parent(&self, parent: WindowId) {
        self.operate(WindowOperation::SetParent(parent));
    }

    /// Moves a tooltip or popup to a new place beside its parent.
    pub fn set_placement(&self, placement: WindowPlacement) {
        self.operate(WindowOperation::SetPlacement(placement));
    }

    /// Limits the rotations a phone shows the app in. An empty list leaves it
    /// to the system. An iPad app that can share the screen always rotates.
    pub fn set_preferred_orientations(&self, orientations: impl Into<Vec<DeviceOrientation>>) {
        self.operate(WindowOperation::SetPreferredOrientations(
            orientations.into(),
        ));
    }

    /// How a phone's status and navigation bars share the screen with the
    /// app. [`SystemUiMode::Manual`] keeps the bars last chosen with
    /// [`Self::set_system_ui_overlays`].
    pub fn set_system_ui_mode(&self, mode: SystemUiMode) {
        self.operate(WindowOperation::SetSystemUiMode(mode));
    }

    /// Shows exactly these system bars.
    pub fn set_system_ui_overlays(&self, overlays: impl Into<Vec<SystemUiOverlay>>) {
        self.operate(WindowOperation::SetSystemUiOverlays(overlays.into()));
    }

    /// Applies the chosen system bars again, for example after the keyboard
    /// brought them back.
    pub fn restore_system_ui_overlays(&self) {
        self.operate(WindowOperation::RestoreSystemUiOverlays);
    }

    /// The label and colour of the app in the recent apps list, which
    /// [`Title`](crate::Title) sets as well.
    pub fn set_switcher_description(&self, description: ApplicationSwitcherDescription) {
        self.operate(WindowOperation::SetSwitcherDescription(description));
    }

    /// Closes the window without asking its delegate.
    pub fn close(&self) {
        self.operate(WindowOperation::Close);
    }

    fn operate(&self, operation: WindowOperation) {
        self.host.operate(self.id, operation);
    }
}

impl PartialEq for WindowController {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl fmt::Debug for WindowController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("WindowController")
            .field(&self.id)
            .finish()
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct HostWindows(pub Option<WindowRegistry>);
