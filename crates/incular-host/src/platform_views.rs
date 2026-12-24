//! Native views shown above the Incular surface, for shells whose toolkit
//! has a view hierarchy (`AndroidView`, `UiKitView` and `AppKitView`).
//!
//! The runtime decides where a view goes and who gets a gesture; the toolkit
//! only creates, places and removes objects. [`NativeViewHost`] keeps track of
//! the views in between, so a shell implements [`NativeViews`] and nothing
//! else. Placement above the surface has the limits
//! [`PlatformViewCompositing::AboveSurface`] describes.
//!
//! [`PlatformViewCompositing::AboveSurface`]: incular_platform::PlatformViewCompositing::AboveSurface

use incular_config::TextDirection;
use incular_core::{PointerPhase, Rect};
use incular_platform::{
    PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand,
    PlatformViewCreationError, PlatformViewHostEvent, PlatformViewId,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// What a factory is asked for.
#[derive(Clone, Copy, Debug)]
pub struct NativeViewRequest<'a> {
    pub id: PlatformViewId,
    /// The name the view's factory is registered under.
    pub view_type: &'a str,
    /// The bytes the widget passed as its creation parameters.
    pub params: &'a [u8],
    pub direction: TextDirection,
}

/// Where a view shows, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeViewSlot {
    /// The part of the window the view may cover.
    pub clip: Rect,
    /// The whole view, relative to the corner of `clip`.
    pub view: Rect,
}

impl NativeViewSlot {
    /// The slot for a view at `bounds` of which `visible` shows, both in
    /// window coordinates; `None` when nothing does.
    #[must_use]
    pub fn new(bounds: Rect, visible: Rect) -> Option<Self> {
        let clip = bounds.intersection(visible)?;
        (clip.size.width > 0. && clip.size.height > 0.).then(|| Self {
            clip,
            view: Rect::from_origin_size(bounds.origin - clip.origin, bounds.size),
        })
    }
}

/// What a toolkit does with its own view objects.
///
/// The host holds no borrow during a call, so a view may call back into the
/// shell from any of them.
pub trait NativeViews {
    /// A cheap handle to a view and whatever the shell wraps it in.
    type View: Clone;

    /// Makes a view, hidden until it is placed.
    ///
    /// # Errors
    ///
    /// When no factory is registered for the type, or the factory failed.
    fn create(&self, request: NativeViewRequest<'_>) -> Result<Self::View, PlatformOperationError>;

    /// Moves a view, or hides it.
    fn place(&self, view: &Self::View, slot: Option<NativeViewSlot>);

    fn set_direction(&self, view: &Self::View, direction: TextDirection);

    /// The current gesture is the view's. The toolkit already has its touches.
    fn accept_gesture(&self, view: &Self::View);

    /// The current gesture is Incular's, not the view's.
    fn reject_gesture(&self, view: &Self::View);

    fn clear_focus(&self, view: &Self::View);

    fn remove(&self, view: Self::View);
}

/// The native views of one window.
pub struct NativeViewHost<T: NativeViews> {
    toolkit: T,
    views: RefCell<HashMap<PlatformViewId, T::View>>,
}

impl<T: NativeViews> NativeViewHost<T> {
    #[must_use]
    pub fn new(toolkit: T) -> Self {
        Self {
            toolkit,
            views: RefCell::default(),
        }
    }

    #[must_use]
    pub fn toolkit(&self) -> &T {
        &self.toolkit
    }

    #[must_use]
    pub fn view(&self, id: PlatformViewId) -> Option<T::View> {
        self.views.borrow().get(&id).cloned()
    }

    /// The first view that `matches`.
    pub fn find(&self, matches: impl Fn(&T::View) -> bool) -> Option<PlatformViewId> {
        let views: Vec<_> = self
            .views
            .borrow()
            .iter()
            .map(|(id, view)| (*id, view.clone()))
            .collect();
        views
            .into_iter()
            .find_map(|(id, view)| matches(&view).then_some(id))
    }

    /// Carries out one command. The returned event goes back to the window's
    /// runtime.
    pub fn apply(&self, command: &PlatformViewCommand) -> Option<PlatformViewHostEvent> {
        let id = command.id();
        if let PlatformViewCommand::Create {
            view_type,
            creation_params,
            layout_direction,
            ..
        } = command
        {
            return Some(self.create(NativeViewRequest {
                id,
                view_type,
                params: creation_params,
                direction: *layout_direction,
            }));
        }
        let view = self.view(id)?;
        match command {
            PlatformViewCommand::Place {
                bounds,
                visible_bounds,
                visible,
                ..
            } => {
                let slot = visible
                    .then(|| NativeViewSlot::new(*bounds, *visible_bounds))
                    .flatten();
                self.toolkit.place(&view, slot);
            }
            // The arena sends a contact only once the view won it.
            PlatformViewCommand::Pointer { event, .. } => {
                if event.phase == PointerPhase::Down {
                    self.toolkit.accept_gesture(&view);
                }
            }
            PlatformViewCommand::RejectGesture { .. }
            | PlatformViewCommand::RejectCurrentDarwinGesture { .. } => {
                self.toolkit.reject_gesture(&view);
            }
            PlatformViewCommand::SetDirection { direction, .. } => {
                self.toolkit.set_direction(&view, *direction);
            }
            PlatformViewCommand::ClearFocus { .. } => self.toolkit.clear_focus(&view),
            PlatformViewCommand::Dispose { .. } => {
                let removed = self.views.borrow_mut().remove(&id);
                if let Some(view) = removed {
                    self.toolkit.remove(view);
                }
            }
            // The view is already the toolkit's own text input client.
            PlatformViewCommand::SetTextInputClient { .. } | PlatformViewCommand::Create { .. } => {
            }
        }
        None
    }

    fn create(&self, request: NativeViewRequest<'_>) -> PlatformViewHostEvent {
        let id = request.id;
        if self.views.borrow().contains_key(&id) {
            return PlatformViewHostEvent::Created(id);
        }
        match self.toolkit.create(request) {
            Ok(view) => {
                self.views.borrow_mut().insert(id, view);
                PlatformViewHostEvent::Created(id)
            }
            Err(error) => {
                PlatformViewHostEvent::CreationFailed(PlatformViewCreationError { id, error })
            }
        }
    }

    /// Removes every view, when the window goes away.
    pub fn clear(&self) {
        let views = std::mem::take(&mut *self.views.borrow_mut());
        for view in views.into_values() {
            self.toolkit.remove(view);
        }
    }
}

type Factory<V> = dyn Fn(NativeViewRequest<'_>) -> V;

/// The factories an app registered, by view type.
pub struct NativeViewFactories<V>(RefCell<HashMap<String, Rc<Factory<V>>>>);

impl<V> Default for NativeViewFactories<V> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<V> NativeViewFactories<V> {
    /// Uses `factory` for views of `view_type` from now on.
    pub fn register(
        &self,
        view_type: impl Into<String>,
        factory: impl Fn(NativeViewRequest<'_>) -> V + 'static,
    ) {
        self.0
            .borrow_mut()
            .insert(view_type.into(), Rc::new(factory));
    }

    /// Makes a view with the factory for its type.
    ///
    /// # Errors
    ///
    /// When no factory is registered for the type.
    pub fn create(&self, request: NativeViewRequest<'_>) -> Result<V, PlatformOperationError> {
        let factory = self.0.borrow().get(request.view_type).cloned();
        factory.map(|factory| factory(request)).ok_or_else(|| {
            PlatformOperationError::with_context(
                PlatformOperationErrorKind::Unsupported,
                format!(
                    "no factory is registered for the native view type \"{}\"",
                    request.view_type
                ),
            )
        })
    }
}
