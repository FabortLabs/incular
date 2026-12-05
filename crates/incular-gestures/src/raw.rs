//! Type-erased recognizer factories used by `RawGestureDetector`.

use std::{any::Any, any::TypeId, rc::Rc};

use crate::{GestureAction, GestureCallbacks, GestureDecision, PointerEvent, RawPointerEvent};

/// Semantic capabilities explicitly associated with an installed recognizer.
/// A dedicated recognizer participates even when its user callbacks are empty.
pub enum GestureRecognizerSemantics<'a> {
    Tap(&'a GestureCallbacks),
    LongPress(&'a GestureCallbacks),
    Drag(crate::DragAxis, &'a GestureCallbacks),
}

/// Inverse input mapping captured when a pointer establishes its route.
#[doc(hidden)]
#[derive(Clone)]
pub enum PointerLocalTransform {
    Affine(incular_core::Transform),
    Projective(Rc<incular_core::Matrix4>),
}

impl PointerLocalTransform {
    #[must_use]
    pub fn map_point(&self, world: incular_core::Offset) -> Option<incular_core::Offset> {
        let local = match self {
            Self::Affine(transform) => transform.transform_point(world),
            Self::Projective(inverse) => {
                let point = inverse.transform_point(incular_core::Point64::new(
                    f64::from(world.x),
                    f64::from(world.y),
                ));
                incular_core::Offset::new(point.x as f32, point.y as f32)
            }
        };
        (local.x.is_finite() && local.y.is_finite()).then_some(local)
    }

    pub fn configure_recognizer(self, recognizer: &mut crate::PointerGestureRecognizer) {
        match self {
            Self::Affine(transform) => recognizer.set_local_transform(transform),
            Self::Projective(matrix) => {
                let _ = recognizer.set_local_projection(*matrix);
            }
        }
    }
}

/// A stateful recognizer owned by one mounted raw gesture detector.
///
/// The trait is object-safe so a retained element can keep recognizers in a
/// type-erased map while factories still validate their concrete type during
/// updates. Implementors may override [`Self::observe_raw`] when device or
/// button metadata affects recognition; the default forwards to the legacy
/// four-field event.
pub trait GestureRecognizer: Any {
    /// Observes an event without dispatching user callbacks.
    fn observe(&mut self, event: PointerEvent) -> GestureDecision;

    /// Observes a metadata-rich raw event. The default is appropriate for
    /// recognizers whose algorithm only needs position, phase, and time.
    fn observe_raw(&mut self, event: RawPointerEvent) -> GestureDecision {
        self.observe(event.legacy())
    }

    /// Whether to sample the retained global-to-local map on pointer down.
    #[doc(hidden)]
    fn uses_raw_hit_transform(&self) -> bool {
        false
    }

    /// Supplies the mapping for the hit entry that owns this press.
    #[doc(hidden)]
    fn set_raw_hit_transform(&mut self, _pointer: u64, _mapping: Option<PointerLocalTransform>) {}

    /// Dispatches an action after arena arbitration accepts this recognizer.
    fn dispatch(&mut self, action: GestureAction);

    /// Returns callbacks for the default RawGestureDetector semantics delegate.
    /// This does not observe a pointer or change arena state.
    fn gesture_semantics(&self) -> Option<GestureRecognizerSemantics<'_>> {
        None
    }

    /// The name shown for this live recognizer in detector diagnostics.
    fn debug_description(&self) -> &'static str {
        use crate::DragAxis;
        match self.gesture_semantics() {
            Some(GestureRecognizerSemantics::Tap(_)) => "tap",
            Some(GestureRecognizerSemantics::LongPress(_)) => "long press",
            Some(GestureRecognizerSemantics::Drag(DragAxis::Horizontal, _)) => "horizontal drag",
            Some(GestureRecognizerSemantics::Drag(DragAxis::Vertical, _)) => "vertical drag",
            Some(GestureRecognizerSemantics::Drag(DragAxis::Pan, _)) => "pan",
            None => std::any::type_name::<Self>(),
        }
    }

    /// Enables the implicit primary callback for recognizers that require
    /// one to join an embedded platform view's arena team.
    #[doc(hidden)]
    fn enable_platform_view_claims(&mut self) {}

    /// Next observable timer for one tracked raw pointer.
    #[doc(hidden)]
    fn raw_deadline(&self, _pointer: u64) -> Option<incular_core::time::Instant> {
        None
    }

    /// Delivers raw timer work without manufacturing a movement event.
    #[doc(hidden)]
    fn poll_raw(&mut self, _pointer: u64, _now: incular_core::time::Instant) -> GestureDecision {
        GestureDecision::Pending
    }

    /// Whether this recognizer should receive a Flutter-style default win
    /// when it remains the only contender after routing the current sample.
    #[doc(hidden)]
    fn can_win_uncontested(&self, _pointer: u64) -> bool {
        false
    }

    /// Notifies the recognizer that its stream was cancelled or lost the
    /// arena. The default has no additional state to clear.
    fn cancel(&mut self) {}

    /// Applies a competing member's arena win to the named contact.
    #[doc(hidden)]
    fn reject_pointer(&mut self, _pointer: u64) {
        self.cancel();
    }

    /// Interrupts the named contact, such as when its detector unmounts.
    #[doc(hidden)]
    fn cancel_pointer(&mut self, _pointer: u64) {
        self.cancel();
    }

    /// Releases recognizer-owned resources before it is removed from a
    /// retained element. This is deliberately separate from `Drop` so a
    /// factory can observe lifecycle cleanup deterministically.
    fn dispose(&mut self) {}

    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Error returned when a factory is asked to initialize the wrong concrete
/// recognizer. A malformed erased map therefore rejects safely instead of
/// panicking or invoking a closure with an invalid type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("gesture recognizer factory type mismatch (expected {expected:?}, got {actual:?})")]
pub struct GestureRecognizerFactoryError {
    pub expected: TypeId,
    pub actual: TypeId,
}

/// Erased constructor/initializer pair for one recognizer type.
pub trait GestureRecognizerFactory {
    /// The concrete recognizer type used as the stable map key.
    fn type_id(&self) -> TypeId;

    /// Creates a fresh recognizer for a mounted element.
    fn create(&self) -> Box<dyn GestureRecognizer>;

    /// Applies the current widget configuration to an existing recognizer.
    fn initialize(
        &self,
        recognizer: &mut dyn GestureRecognizer,
    ) -> Result<(), GestureRecognizerFactoryError>;
}

/// Safe, Flutter-shaped factory implementation for one concrete recognizer.
pub struct GestureRecognizerFactoryWithHandlers<T: GestureRecognizer + 'static> {
    constructor: Rc<dyn Fn() -> T>,
    initializer: Rc<dyn Fn(&mut T)>,
}

impl<T: GestureRecognizer + 'static> Clone for GestureRecognizerFactoryWithHandlers<T> {
    fn clone(&self) -> Self {
        Self {
            constructor: self.constructor.clone(),
            initializer: self.initializer.clone(),
        }
    }
}

impl<T: GestureRecognizer + 'static> GestureRecognizerFactoryWithHandlers<T> {
    #[must_use]
    pub fn new(
        constructor: impl Fn() -> T + 'static,
        initializer: impl Fn(&mut T) + 'static,
    ) -> Self {
        Self {
            constructor: Rc::new(constructor),
            initializer: Rc::new(initializer),
        }
    }

    /// Convenience constructor for a factory whose recognizer implements
    /// `Default` and needs only an initializer.
    #[must_use]
    pub fn with_initializer(initializer: impl Fn(&mut T) + 'static) -> Self
    where
        T: Default,
    {
        Self::new(T::default, initializer)
    }
}

impl<T: GestureRecognizer + 'static> GestureRecognizerFactory
    for GestureRecognizerFactoryWithHandlers<T>
{
    fn type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn create(&self) -> Box<dyn GestureRecognizer> {
        Box::new((self.constructor)())
    }

    fn initialize(
        &self,
        recognizer: &mut dyn GestureRecognizer,
    ) -> Result<(), GestureRecognizerFactoryError> {
        let expected = TypeId::of::<T>();
        if !recognizer.as_any_mut().is::<T>() {
            return Err(GestureRecognizerFactoryError {
                expected,
                // `Any::type_id` is not available through a borrowed trait
                // object without imposing a `'static` borrow on the whole
                // erased recognizer. The public error still identifies the
                // requested type, while the safe `is` check prevents an
                // invalid initializer call.
                actual: TypeId::of::<dyn GestureRecognizer>(),
            });
        }
        let recognizer = recognizer
            .as_any_mut()
            .downcast_mut::<T>()
            .expect("recognizer type checked immediately above");
        (self.initializer)(recognizer);
        Ok(())
    }
}

/// A cloneable erased factory handle suitable for widget values.
#[derive(Clone)]
pub struct ErasedGestureRecognizerFactory(Rc<dyn GestureRecognizerFactory>);

impl ErasedGestureRecognizerFactory {
    #[must_use]
    pub fn new(factory: impl GestureRecognizerFactory + 'static) -> Self {
        Self(Rc::new(factory))
    }

    #[must_use]
    pub fn type_id(&self) -> TypeId {
        // Calling `type_id` on the Rc itself instead selects
        // Any::type_id for the wrapper, making all factories the same key.
        GestureRecognizerFactory::type_id(self.0.as_ref())
    }

    pub fn create(&self) -> Box<dyn GestureRecognizer> {
        self.0.create()
    }

    pub fn initialize(
        &self,
        recognizer: &mut dyn GestureRecognizer,
    ) -> Result<(), GestureRecognizerFactoryError> {
        self.0.initialize(recognizer)
    }

    #[must_use]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: GestureRecognizer + 'static> From<GestureRecognizerFactoryWithHandlers<T>>
    for ErasedGestureRecognizerFactory
{
    fn from(factory: GestureRecognizerFactoryWithHandlers<T>) -> Self {
        Self::new(factory)
    }
}

impl From<Rc<dyn GestureRecognizerFactory>> for ErasedGestureRecognizerFactory {
    fn from(factory: Rc<dyn GestureRecognizerFactory>) -> Self {
        Self(factory)
    }
}

impl From<Box<dyn GestureRecognizerFactory>> for ErasedGestureRecognizerFactory {
    fn from(factory: Box<dyn GestureRecognizerFactory>) -> Self {
        Self(Rc::from(factory))
    }
}
