//! Public widget identity, input, and painting controllers.
//!
//! These value types are kept separate from the retained tree implementation.

use super::*;
use incular_animation::Curve;
use incular_core::{IdGenerator, finite_or_zero};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ElementId(pub(crate) ArenaId);

/// Shared layout constraint callback used by a retained overflow proxy.
#[doc(hidden)]
#[derive(Clone)]
pub struct ConstraintMapper(Rc<dyn Fn(Constraints) -> Result<Constraints, ConstraintMappingError>>);

#[derive(Debug)]
pub(crate) struct ConstraintMappingError {
    pub(super) cause: incular_config::ConstraintError,
    pub(super) input: Constraints,
    pub(super) declared_at: Option<&'static std::panic::Location<'static>>,
}

impl ConstraintMapper {
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn new(
        apply: impl Fn(Constraints) -> Result<Constraints, incular_config::ConstraintError> + 'static,
    ) -> Self {
        let declared_at = if cfg!(debug_assertions) {
            Some(std::panic::Location::caller())
        } else {
            None
        };
        Self(Rc::new(move |input| {
            apply(input).map_err(|cause| ConstraintMappingError {
                cause,
                input,
                declared_at,
            })
        }))
    }

    pub(super) fn apply(&self, input: Constraints) -> Result<Constraints, ConstraintMappingError> {
        (self.0)(input)
    }
}

impl std::fmt::Debug for ConstraintMapper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConstraintMapper").finish_non_exhaustive()
    }
}
impl PartialEq for ConstraintMapper {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A retained element qualified by the tree that owns its arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementAddress {
    pub(super) tree: u64,
    pub(super) element: ElementId,
}

impl ElementAddress {
    pub(crate) fn element_in(self, tree: &WidgetTree) -> Option<ElementId> {
        (self.tree == tree.tree_id()).then_some(self.element)
    }
}

/// Why a retained element does not currently expose a render object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ElementRenderLookupError {
    #[error(
        "Cannot get render object of inactive element {element:?}; it is awaiting reattachment."
    )]
    AwaitingReattachment { element: ElementId },
    #[error(
        "Cannot get render object of inactive element {element:?}; it was unmounted. Check the mounted state before using an element retained across an asynchronous callback."
    )]
    Unmounted { element: ElementId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RenderObjectId(pub(crate) ArenaId);
/// Diagnostic presentation of an IndexedStack child, not a mount state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexedStackChildDebugStyle {
    Sparse,
    Offstage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedStackChildDiagnostic {
    pub render: RenderObjectId,
    pub name: String,
    pub style: IndexedStackChildDebugStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActionId(pub u64);

/// A renderer-neutral keyboard policy from widget build to the platform.
pub type TextInputTypeHint = incular_platform::TextInputType;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextInputActionHint {
    /// Choose Done or Newline from the selected keyboard type.
    #[default]
    Automatic,
    /// Explicitly ask the platform for its unspecified action.
    Unspecified,
    None,
    Done,
    Go,
    Search,
    Send,
    Next,
    Previous,
    Newline,
    ContinueAction,
    Join,
    Route,
    EmergencyCall,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextFieldInputSnapshot {
    /// Stable for the lifetime of the mounted text field and opaque to the
    /// application. Native input bridges use it to reject stale updates.
    pub client_id: u64,
    pub text: std::sync::Arc<str>,
    pub selection: TextSelection,
    pub composing: Option<TextRange>,
    pub multiline: bool,
    pub enabled: bool,
    pub read_only: bool,
    pub obscure_text: bool,
    pub input_type: TextInputTypeHint,
    pub input_action: TextInputActionHint,
    /// Flutter's remaining `TextInputConfiguration` keyboard hints.
    pub traits: incular_platform::TextInputTraits,
    pub bounds: Rect,
    pub caret_rect: Rect,
}
/// A window-local retained pointer-capture token.
///
/// Capture keeps a mounted gesture sequence routed to its original retained
/// target even when the contact leaves its bounds. Native adapters may mirror
/// this to OS pointer capture where available; the token itself never crosses
/// window boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PointerCapture {
    pub(super) key: GestureArenaKey,
}
impl PointerCapture {
    #[must_use]
    pub const fn window(self) -> u64 {
        self.key.window
    }
    #[must_use]
    pub fn pointer(self) -> u64 {
        self.key
            .pointer_id()
            .expect("pointer capture tokens are created only for pointer arena streams")
    }
    #[must_use]
    pub fn device(self) -> u64 {
        self.key
            .pointer_device_id()
            .expect("pointer capture tokens are created only for pointer arena streams")
    }
}
/// A press reported to [`WidgetTree::button_ink`](super::WidgetTree::button_ink).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ButtonInk {
    /// A pointer pressed the button at this window position.
    Down(incular_core::Offset),
    /// Keyboard activation: a splash at the center, confirmed at once.
    Activate,
    /// The press activated the button.
    Confirm,
    /// The press was canceled or left the button.
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonState {
    #[default]
    Normal,
    Hovered,
    Focused,
    Pressed,
}
/// The resolved parent data of a laid-out Stack or IndexedStack child.
/// The offset is local to the stack, not to the window or a paint transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackParentData {
    pub positioning: incular_layout::Positioned,
    pub offset: incular_core::Offset,
}

/// A widget identity. Value, object, string and unique keys are local: they match
/// only among the children of one parent. A `Global` key is unique in the whole
/// tree, so its element (state, controllers and render object) moves with
/// it to a new parent within one build (Flutter `GlobalKey`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Value(u64),
    Unique(incular_core::UniqueKey),
    Object(incular_core::ObjectKey),
    #[doc(hidden)]
    TypedValue(TypedWidgetValueKey),
    #[doc(hidden)]
    GridCell(usize),
    #[doc(hidden)]
    TableDecoration(usize),
    #[doc(hidden)]
    SwitcherEntry(u64),
    #[doc(hidden)]
    WidgetsAppEntry(u64),
    #[doc(hidden)]
    VisibilityRetention(u8),
    #[doc(hidden)]
    SliverDelegateGlobal(GlobalKey),
    #[doc(hidden)]
    SliverDelegateGlobalObject(super::GlobalObjectKey),
    String(String),
    PageStorage(crate::PageStorageKey),
    Global(GlobalKey),
    GlobalObject(super::GlobalObjectKey),
}

/// Shared identity for a typed local value without a specialized key variant.
#[doc(hidden)]
#[derive(Clone)]
pub struct TypedWidgetValueKey(Rc<dyn incular_core::Key>);

impl std::fmt::Debug for TypedWidgetValueKey {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&*self.0, out)
    }
}

impl PartialEq for TypedWidgetValueKey {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || self.0.eq_key(&*other.0)
    }
}

impl Eq for TypedWidgetValueKey {}

impl std::hash::Hash for TypedWidgetValueKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&self.0.key_id(), state);
    }
}

/// A key unique across the whole tree (Flutter `GlobalKey`).
///
/// Every [`GlobalKey::new`] is a distinct identity. A widget keyed with it
/// that moves to a different parent in the same build keeps its element,
/// retained state and render object instead of being rebuilt; inherited
/// values are re-resolved from the new position. Using one global key on
/// two widgets in one build fails with
/// [`TreeError::DuplicateGlobalKey`](super::TreeError::DuplicateGlobalKey).
#[derive(Clone, Copy)]
pub struct GlobalKey(u64, Option<&'static str>);

impl PartialEq for GlobalKey {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for GlobalKey {}

impl std::hash::Hash for GlobalKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.0);
    }
}

static NEXT_GLOBAL_KEY: IdGenerator = IdGenerator::new();

impl GlobalKey {
    /// Creates a new, distinct global key.
    #[must_use]
    pub fn new() -> Self {
        Self(NEXT_GLOBAL_KEY.next(), None)
    }

    /// Creates a distinct global key with a label for diagnostics.
    /// Labels do not participate in equality or hashing.
    #[must_use]
    pub fn with_debug_label(label: &'static str) -> Self {
        Self(NEXT_GLOBAL_KEY.next(), Some(label))
    }

    /// The diagnostic label, if configured.
    #[must_use]
    pub const fn debug_label(self) -> Option<&'static str> {
        self.1
    }

    /// The process-local identity of this key.
    #[must_use]
    pub const fn id(self) -> u64 {
        self.0
    }
}

impl Default for GlobalKey {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for GlobalKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("GlobalKey").field(&self.0).finish()
    }
}

impl From<GlobalKey> for Key {
    fn from(value: GlobalKey) -> Self {
        Self::Global(value)
    }
}
impl From<super::GlobalObjectKey> for Key {
    fn from(value: super::GlobalObjectKey) -> Self {
        Self::GlobalObject(value)
    }
}

impl Key {
    pub(crate) fn global_identity(&self) -> Option<GlobalKey> {
        match self {
            Self::Global(key) => Some(*key),
            Self::GlobalObject(key) => Some(key.identity()),
            _ => None,
        }
    }
}

impl std::hash::Hash for Key {
    // Discriminant is folded into the hashed payload so cross-variant
    // collisions stay impossible while hashing becomes one `write_u64`
    // (or one `write_str`) instead of the derived multi-write form. This
    // was measured at ~86 ns/key via derived Hash on hot reconciliation
    // paths (Task 15).
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self {
            Key::Value(value) => state.write_u64(*value),
            Key::Unique(key) => {
                state.write_u64(key.id());
                state.write_u8(0x55);
            }
            Key::Object(key) => {
                state.write_u8(0x4f);
                key.hash(state);
            }
            Key::TypedValue(key) => {
                state.write_u8(0x59);
                key.hash(state);
            }
            Key::SwitcherEntry(index) => {
                state.write_u64(*index);
                state.write_u8(0x53);
            }
            Key::WidgetsAppEntry(index) => {
                state.write_u64(*index);
                state.write_u8(0x57);
            }
            Key::VisibilityRetention(topology) => {
                state.write_u8(0x56);
                state.write_u8(*topology);
            }
            Key::GridCell(index) => {
                state.write_usize(*index);
                state.write_u8(0x43);
            }
            Key::TableDecoration(index) => {
                state.write_usize(*index);
                state.write_u8(0x54);
            }
            Key::SliverDelegateGlobal(key) => {
                state.write_u64(key.0);
                state.write_u8(0x4c);
            }
            Key::SliverDelegateGlobalObject(key) => {
                state.write_u8(0x49);
                key.hash(state);
            }
            Key::GlobalObject(key) => {
                state.write_u8(0x48);
                key.hash(state);
            }
            Key::Global(key) => {
                state.write_u64(key.0);
                state.write_u8(0x47);
            }
            Key::PageStorage(key) => {
                state.write_u8(0x50);
                key.hash(state);
            }
            Key::String(text) => {
                // Strings cannot collide with values because their hashed
                // length participates; hash str bytes plus a tagged length.
                state.write_u64(u64::try_from(text.len()).unwrap_or(u64::MAX) | 1 << 63);
                state.write(text.as_bytes());
            }
        }
    }
}
impl From<crate::PageStorageKey> for Key {
    fn from(value: crate::PageStorageKey) -> Self {
        Self::PageStorage(value)
    }
}
impl From<u64> for Key {
    fn from(value: u64) -> Self {
        Self::Value(value)
    }
}
impl<T> From<incular_core::ValueKey<T>> for Key
where
    T: std::any::Any + Clone + Eq + std::hash::Hash + std::fmt::Debug,
{
    fn from(mut key: incular_core::ValueKey<T>) -> Self {
        // Explicit value keys with the same concrete type as an existing
        // shorthand share its identity and keep the compact hot path.
        let value = &mut key.0 as &mut dyn std::any::Any;
        if let Some(&integer) = value.downcast_ref::<u64>() {
            Self::Value(integer)
        } else if let Some(text) = value.downcast_mut::<String>() {
            Self::String(std::mem::take(text))
        } else {
            Self::TypedValue(TypedWidgetValueKey(Rc::new(key)))
        }
    }
}

impl From<incular_core::ObjectKey> for Key {
    fn from(key: incular_core::ObjectKey) -> Self {
        Self::Object(key)
    }
}
impl From<incular_core::UniqueKey> for Key {
    fn from(key: incular_core::UniqueKey) -> Self {
        Self::Unique(key)
    }
}
impl From<&str> for Key {
    fn from(value: &str) -> Self {
        Self::String(value.into())
    }
}

#[derive(Clone)]
pub struct TranslationController {
    pub(super) offset: Rc<Cell<Offset>>,
    revision: Rc<Cell<u64>>,
    animation: Rc<RefCell<AnimationController>>,
    from: Rc<Cell<Offset>>,
    to: Rc<Cell<Offset>>,
}

/// Retained scalar scale state. Updates and animations change only an inner
/// compositor affine layer; the child keeps its warm layout and picture.
#[derive(Clone)]
pub struct ScaleController {
    scale: Rc<Cell<f32>>,
    animation: Rc<RefCell<AnimationController>>,
    from: Rc<Cell<f32>>,
    to: Rc<Cell<f32>>,
}
impl std::fmt::Debug for ScaleController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScaleController")
            .field("scale", &self.scale())
            .finish()
    }
}
impl PartialEq for ScaleController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.scale, &other.scale)
    }
}
impl Default for ScaleController {
    fn default() -> Self {
        Self {
            scale: Rc::new(Cell::new(1.)),
            animation: Rc::new(RefCell::new(AnimationController::new(
                Duration::from_millis(300),
            ))),
            from: Rc::new(Cell::new(1.)),
            to: Rc::new(Cell::new(1.)),
        }
    }
}
impl ScaleController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn scale(&self) -> f32 {
        self.scale.get()
    }
    pub fn set_scale(&self, scale: f32) -> bool {
        let scale = if scale.is_finite() { scale } else { 1. };
        if self.scale.get() == scale {
            return false;
        }
        self.scale.set(scale);
        true
    }
    pub fn animate_to(&self, target: f32, duration: Duration, now: Instant) {
        self.from.set(self.scale());
        self.to.set(if target.is_finite() { target } else { 1. });
        let animation = AnimationController::new(duration);
        animation.forward(now);
        *self.animation.borrow_mut() = animation;
    }
    /// [`Self::animate_to`] timed from the next frame, as Flutter's ticker
    /// starts on the frame after the call. Use it from a build or handler
    /// that has no frame timestamp, so a slow build does not eat into the
    /// animation.
    pub fn animate_to_on_next_frame(&self, target: f32, duration: Duration) {
        self.animate_to_curved(target, duration, Curve::Linear, None);
    }
    /// [`Self::animate_to`] along `curve`, timed from `now` or, without one,
    /// from the next frame.
    pub fn animate_to_curved(
        &self,
        target: f32,
        duration: Duration,
        curve: Curve,
        now: Option<Instant>,
    ) {
        self.animate_to(target, duration, now.unwrap_or_else(Instant::now));
        restart_animation(&self.animation, curve, now);
    }
    pub(super) fn tick(&self, now: Instant) -> bool {
        let animation = self.animation.borrow();
        if !animation.tick(now) {
            return false;
        }
        self.set_scale(self.from.get() + (self.to.get() - self.from.get()) * animation.value())
    }
    pub(super) fn is_active(&self) -> bool {
        self.animation.borrow().is_active()
    }
}

/// Retained clockwise rotation state in logical radians.
#[derive(Clone)]
pub struct RotationController {
    radians: Rc<Cell<f32>>,
    animation: Rc<RefCell<AnimationController>>,
    from: Rc<Cell<f32>>,
    to: Rc<Cell<f32>>,
}
impl std::fmt::Debug for RotationController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RotationController")
            .field("radians", &self.radians())
            .finish()
    }
}
impl PartialEq for RotationController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.radians, &other.radians)
    }
}
impl Default for RotationController {
    fn default() -> Self {
        Self {
            radians: Rc::new(Cell::new(0.)),
            animation: Rc::new(RefCell::new(AnimationController::new(
                Duration::from_millis(300),
            ))),
            from: Rc::new(Cell::new(0.)),
            to: Rc::new(Cell::new(0.)),
        }
    }
}
impl RotationController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn angle_degrees(&self) -> f32 {
        self.radians().to_degrees()
    }
    pub fn radians(&self) -> f32 {
        self.radians.get()
    }
    /// Flutter-style turns (one turn is a full revolution).  Radians remain
    /// the retained primitive internally so callers that need mathematical
    /// angles can avoid a conversion round-trip.
    #[must_use]
    pub fn turns(&self) -> f32 {
        self.radians() / std::f32::consts::TAU
    }
    pub fn set_turns(&self, turns: f32) -> bool {
        self.set_radians(turns * std::f32::consts::TAU)
    }
    pub fn set_radians(&self, radians: f32) -> bool {
        let radians = finite_or_zero(radians);
        if self.radians.get() == radians {
            return false;
        }
        self.radians.set(radians);
        true
    }
    pub fn animate_to(&self, target: f32, duration: Duration, now: Instant) {
        self.from.set(self.radians());
        self.to.set(finite_or_zero(target));
        let animation = AnimationController::new(duration);
        animation.forward(now);
        *self.animation.borrow_mut() = animation;
    }
    /// [`Self::animate_to`] timed from the next frame, as Flutter's ticker
    /// starts on the frame after the call. Use it from a build or handler
    /// that has no frame timestamp, so a slow build does not eat into the
    /// animation.
    pub fn animate_to_on_next_frame(&self, target: f32, duration: Duration) {
        self.animate_to_curved(target, duration, Curve::Linear, None);
    }
    /// [`Self::animate_to`] along `curve`, timed from `now` or, without one,
    /// from the next frame.
    pub fn animate_to_curved(
        &self,
        target: f32,
        duration: Duration,
        curve: Curve,
        now: Option<Instant>,
    ) {
        self.animate_to(target, duration, now.unwrap_or_else(Instant::now));
        restart_animation(&self.animation, curve, now);
    }
    pub fn animate_to_turns(&self, target: f32, duration: Duration, now: Instant) {
        self.animate_to(target * std::f32::consts::TAU, duration, now);
    }
    pub(super) fn tick(&self, now: Instant) -> bool {
        let animation = self.animation.borrow();
        if !animation.tick(now) {
            return false;
        }
        self.set_radians(self.from.get() + (self.to.get() - self.from.get()) * animation.value())
    }
    pub(super) fn is_active(&self) -> bool {
        self.animation.borrow().is_active()
    }
}
impl std::fmt::Debug for TranslationController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TranslationController")
            .field("offset", &self.offset())
            .finish()
    }
}
impl PartialEq for TranslationController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.offset, &other.offset)
    }
}
impl Default for TranslationController {
    fn default() -> Self {
        Self {
            offset: Rc::new(Cell::new(Offset::ZERO)),
            revision: Rc::new(Cell::new(0)),
            animation: Rc::new(RefCell::new(AnimationController::new(
                Duration::from_millis(300),
            ))),
            from: Rc::new(Cell::new(Offset::ZERO)),
            to: Rc::new(Cell::new(Offset::ZERO)),
        }
    }
}
impl TranslationController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn offset(&self) -> Offset {
        self.offset.get()
    }
    pub fn set_offset(&self, offset: Offset) -> bool {
        if self.offset.get() == offset {
            return false;
        }
        self.offset.set(offset);
        self.revision.set(self.revision.get() + 1);
        true
    }
    pub fn animate_to(&self, target: Offset, duration: Duration, now: Instant) {
        self.from.set(self.offset());
        self.to.set(target);
        let animation = AnimationController::new(duration);
        animation.forward(now);
        *self.animation.borrow_mut() = animation;
    }
    /// [`Self::animate_to`] timed from the next frame, as Flutter's ticker
    /// starts on the frame after the call. Use it from a build or handler
    /// that has no frame timestamp, so a slow build does not eat into the
    /// animation.
    pub fn animate_to_on_next_frame(&self, target: Offset, duration: Duration) {
        self.animate_to_curved(target, duration, Curve::Linear, None);
    }
    /// [`Self::animate_to`] along `curve`, timed from `now` or, without one,
    /// from the next frame.
    pub fn animate_to_curved(
        &self,
        target: Offset,
        duration: Duration,
        curve: Curve,
        now: Option<Instant>,
    ) {
        self.animate_to(target, duration, now.unwrap_or_else(Instant::now));
        restart_animation(&self.animation, curve, now);
    }
    pub(super) fn tick(&self, now: Instant) -> bool {
        let animation = self.animation.borrow();
        if !animation.tick(now) {
            return false;
        }
        let t = animation.value();
        self.set_offset(Offset::new(
            self.from.get().x + (self.to.get().x - self.from.get().x) * t,
            self.from.get().y + (self.to.get().y - self.from.get().y) * t,
        ))
    }
    pub(super) fn is_active(&self) -> bool {
        self.animation.borrow().is_active()
    }
    /// The animation of the latest [`Self::animate_to`].
    #[must_use]
    pub fn animation(&self) -> AnimationController {
        self.animation.borrow().clone()
    }
}

/// Retained opacity state. Updating this controller changes only the
/// compositor layer; the child display list and layout remain untouched.
#[derive(Clone)]
pub struct OpacityController {
    opacity: Rc<Cell<f32>>,
    revision: Rc<Cell<u64>>,
    animation: Rc<RefCell<AnimationController>>,
    from: Rc<Cell<f32>>,
    to: Rc<Cell<f32>>,
    /// A fade waiting to be handed to the compositor; see
    /// [`Self::fade_on_gpu`].
    gpu_fade: Rc<Cell<Option<GpuFade>>>,
}

/// A fade [`OpacityController::fade_on_gpu`] asked for.
#[derive(Clone, Copy, Debug)]
pub(super) struct GpuFade {
    pub(super) to: f32,
    pub(super) timing: incular_rendering::SlotTiming,
}
impl std::fmt::Debug for OpacityController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpacityController")
            .field("opacity", &self.opacity())
            .finish()
    }
}
impl PartialEq for OpacityController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.opacity, &other.opacity)
    }
}
impl Default for OpacityController {
    fn default() -> Self {
        Self {
            opacity: Rc::new(Cell::new(1.)),
            revision: Rc::new(Cell::new(0)),
            animation: Rc::new(RefCell::new(AnimationController::new(
                Duration::from_millis(300),
            ))),
            from: Rc::new(Cell::new(1.)),
            to: Rc::new(Cell::new(1.)),
            gpu_fade: Rc::new(Cell::new(None)),
        }
    }
}
impl OpacityController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn opacity(&self) -> f32 {
        self.opacity.get()
    }
    pub fn set_opacity(&self, opacity: f32) -> bool {
        let opacity = normalize_opacity(opacity);
        if self.opacity.get() == opacity {
            return false;
        }
        self.opacity.set(opacity);
        self.revision.set(
            self.revision
                .get()
                .checked_add(1)
                .expect("revision exhausted"),
        );
        true
    }
    pub fn animate_to(&self, target: f32, duration: Duration, now: Instant) {
        self.from.set(self.opacity());
        self.to.set(normalize_opacity(target));
        let animation = AnimationController::new(duration);
        animation.forward(now);
        *self.animation.borrow_mut() = animation;
    }
    /// [`Self::animate_to`] timed from the next frame, as Flutter's ticker
    /// starts on the frame after the call. Use it from a build or handler
    /// that has no frame timestamp, so a slow build does not eat into the
    /// animation.
    pub fn animate_to_on_next_frame(&self, target: f32, duration: Duration) {
        self.animate_to_curved(target, duration, Curve::Linear, None);
    }
    /// [`Self::animate_to`] along `curve`, timed from `now` or, without one,
    /// from the next frame.
    pub fn animate_to_curved(
        &self,
        target: f32,
        duration: Duration,
        curve: Curve,
        now: Option<Instant>,
    ) {
        self.animate_to(target, duration, now.unwrap_or_else(Instant::now));
        restart_animation(&self.animation, curve, now);
    }
    /// Fades to `target` over `duration` along `curve` from `now`, with the
    /// renderer evaluating the fade on the GPU when it can: the runtime then
    /// neither ticks the controller nor touches the scene until the fade
    /// ends, and only presents frames.
    ///
    /// The renderer can fade between two opacities strictly between zero and
    /// one along a linear or cubic curve, when the opacity's subtree may be
    /// composited as a slot (see [`incular_rendering::LayerTree::animate_opacity`]).
    /// Other fades run as [`Self::animate_to_curved`] does. Once the next
    /// frame hands a GPU fade over, [`Self::opacity`] reports `target`.
    pub fn fade_on_gpu(&self, target: f32, duration: Duration, curve: Curve, now: Instant) {
        let target = normalize_opacity(target);
        let slot_curve = match curve {
            Curve::Linear => Some(incular_rendering::SlotCurve::Linear),
            _ => curve
                .cubic_points()
                .map(|(x1, y1, x2, y2)| incular_rendering::SlotCurve::Cubic { x1, y1, x2, y2 }),
        };
        let fractional = |alpha: f32| alpha > 0. && alpha < 1.;
        match slot_curve {
            Some(slot_curve) if fractional(self.opacity()) && fractional(target) => {
                // Stop a running fade where it is; the tree hands this one over.
                *self.animation.borrow_mut() = AnimationController::new(duration);
                self.gpu_fade.set(Some(GpuFade {
                    to: target,
                    timing: incular_rendering::SlotTiming {
                        start: now,
                        duration,
                        curve: slot_curve,
                    },
                }));
                incular_animation::scheduler::schedule_frame();
            }
            _ => self.animate_to_curved(target, duration, curve, Some(now)),
        }
    }

    /// Whether a fade is waiting for the compositor.
    pub(super) fn has_gpu_fade(&self) -> bool {
        self.gpu_fade.get().is_some()
    }

    /// Takes the fade waiting for the compositor.
    pub(super) fn take_gpu_fade(&self) -> Option<GpuFade> {
        self.gpu_fade.take()
    }

    /// Runs a fade the compositor could not take on the CPU instead.
    pub(super) fn fall_back(&self, fade: GpuFade) {
        let curve = match fade.timing.curve {
            incular_rendering::SlotCurve::Linear => Curve::Linear,
            incular_rendering::SlotCurve::Cubic { x1, y1, x2, y2 } => {
                Curve::cubic_bezier(x1, y1, x2, y2)
            }
        };
        self.animate_to_curved(
            fade.to,
            fade.timing.duration,
            curve,
            Some(fade.timing.start),
        );
    }

    pub(super) fn tick(&self, now: Instant) -> bool {
        let animation = self.animation.borrow();
        if !animation.tick(now) {
            return false;
        }
        let t = animation.value();
        self.set_opacity(self.from.get() + (self.to.get() - self.from.get()) * t)
    }
    pub(super) fn is_active(&self) -> bool {
        self.animation.borrow().is_active()
    }
    /// The animation of the latest [`Self::animate_to`].
    #[must_use]
    pub fn animation(&self) -> AnimationController {
        self.animation.borrow().clone()
    }
}

/// Retained Gaussian sigma controller. Ticking changes only compositor
/// parameters; the child render object is never marked for paint.
#[derive(Clone)]
pub struct BlurController {
    sigma: Rc<Cell<f32>>,
    animation: Rc<RefCell<AnimationController>>,
    from: Rc<Cell<f32>>,
    to: Rc<Cell<f32>>,
}
impl std::fmt::Debug for BlurController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlurController")
            .field("sigma", &self.sigma())
            .finish()
    }
}
impl PartialEq for BlurController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.sigma, &other.sigma)
    }
}
impl BlurController {
    #[must_use]
    pub fn new(sigma: f32) -> Self {
        let sigma = normalize_sigma(sigma);
        Self {
            sigma: Rc::new(Cell::new(sigma)),
            animation: Rc::new(RefCell::new(AnimationController::new(
                Duration::from_millis(300),
            ))),
            from: Rc::new(Cell::new(sigma)),
            to: Rc::new(Cell::new(sigma)),
        }
    }
    #[must_use]
    pub fn sigma(&self) -> f32 {
        self.sigma.get()
    }
    pub fn set_sigma(&self, sigma: f32) -> bool {
        let sigma = normalize_sigma(sigma);
        if self.sigma() == sigma {
            return false;
        }
        self.sigma.set(sigma);
        true
    }
    pub fn animate_to(&self, target: f32, duration: Duration, now: Instant) {
        self.from.set(self.sigma());
        self.to.set(normalize_sigma(target));
        let animation = AnimationController::new(duration);
        animation.forward(now);
        *self.animation.borrow_mut() = animation;
    }
    /// [`Self::animate_to`] timed from the next frame, as Flutter's ticker
    /// starts on the frame after the call. Use it from a build or handler
    /// that has no frame timestamp, so a slow build does not eat into the
    /// animation.
    pub fn animate_to_on_next_frame(&self, target: f32, duration: Duration) {
        self.animate_to_curved(target, duration, Curve::Linear, None);
    }
    /// [`Self::animate_to`] along `curve`, timed from `now` or, without one,
    /// from the next frame.
    pub fn animate_to_curved(
        &self,
        target: f32,
        duration: Duration,
        curve: Curve,
        now: Option<Instant>,
    ) {
        self.animate_to(target, duration, now.unwrap_or_else(Instant::now));
        restart_animation(&self.animation, curve, now);
    }
    pub(super) fn tick(&self, now: Instant) -> bool {
        let animation = self.animation.borrow();
        if !animation.tick(now) {
            return false;
        }
        let t = animation.value();
        self.set_sigma(self.from.get() + (self.to.get() - self.from.get()) * t)
    }
    pub(super) fn is_active(&self) -> bool {
        self.animation.borrow().is_active()
    }
}
impl Default for BlurController {
    fn default() -> Self {
        Self::new(0.)
    }
}

/// Retained color-matrix controller. Matrix animation is a filter/compositor
/// update; it never marks the child picture dirty.
#[derive(Clone)]
pub struct ColorFilterController {
    matrix: Rc<Cell<[f32; 20]>>,
    animation: Rc<RefCell<AnimationController>>,
    from: Rc<Cell<[f32; 20]>>,
    to: Rc<Cell<[f32; 20]>>,
}
impl std::fmt::Debug for ColorFilterController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColorFilterController")
            .field("matrix", &self.matrix())
            .finish()
    }
}
impl PartialEq for ColorFilterController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.matrix, &other.matrix)
    }
}
impl ColorFilterController {
    #[must_use]
    pub fn new(filter: ColorFilter) -> Self {
        let matrix = filter.to_matrix();
        Self {
            matrix: Rc::new(Cell::new(matrix)),
            animation: Rc::new(RefCell::new(AnimationController::new(
                Duration::from_millis(300),
            ))),
            from: Rc::new(Cell::new(matrix)),
            to: Rc::new(Cell::new(matrix)),
        }
    }
    #[must_use]
    pub fn matrix(&self) -> [f32; 20] {
        self.matrix.get()
    }
    #[must_use]
    pub fn filter(&self) -> ColorFilter {
        ColorFilter::matrix(self.matrix())
    }
    pub fn set_matrix(&self, matrix: [f32; 20]) -> bool {
        let matrix = ColorFilter::matrix(matrix).to_matrix();
        if self.matrix() == matrix {
            return false;
        }
        self.matrix.set(matrix);
        true
    }
    pub fn set_filter(&self, filter: ColorFilter) -> bool {
        self.set_matrix(filter.to_matrix())
    }
    pub fn animate_to(&self, target: ColorFilter, duration: Duration, now: Instant) {
        self.from.set(self.matrix());
        self.to.set(target.to_matrix());
        let animation = AnimationController::new(duration);
        animation.forward(now);
        *self.animation.borrow_mut() = animation;
    }
    pub(super) fn tick(&self, now: Instant) -> bool {
        let animation = self.animation.borrow();
        if !animation.tick(now) {
            return false;
        }
        let t = animation.value();
        let from = self.from.get();
        let to = self.to.get();
        let matrix = std::array::from_fn(|index| from[index] + (to[index] - from[index]) * t);
        self.set_matrix(matrix)
    }
    pub(super) fn is_active(&self) -> bool {
        self.animation.borrow().is_active()
    }
}
impl Default for ColorFilterController {
    fn default() -> Self {
        Self::new(ColorFilter::identity())
    }
}

/// Retained drop-shadow presentation controller. Offset and color are pure
/// composite properties; sigma changes invalidate only the blurred mask.
#[derive(Clone)]
pub struct DropShadowController {
    offset: Rc<Cell<Offset>>,
    sigma: Rc<Cell<f32>>,
    color: Rc<Cell<Color>>,
    animation: Rc<RefCell<AnimationController>>,
    from: Rc<Cell<Offset>>,
    to: Rc<Cell<Offset>>,
}
impl std::fmt::Debug for DropShadowController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DropShadowController")
            .field("offset", &self.offset())
            .field("sigma", &self.sigma())
            .field("color", &self.color())
            .finish()
    }
}
impl PartialEq for DropShadowController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.offset, &other.offset)
    }
}
impl DropShadowController {
    #[must_use]
    pub fn new(offset: Offset, sigma: f32, color: Color) -> Self {
        let offset = Offset::finite_or_zero(offset);
        let sigma = normalize_sigma(sigma);
        Self {
            offset: Rc::new(Cell::new(offset)),
            sigma: Rc::new(Cell::new(sigma)),
            color: Rc::new(Cell::new(color)),
            animation: Rc::new(RefCell::new(AnimationController::new(
                Duration::from_millis(300),
            ))),
            from: Rc::new(Cell::new(offset)),
            to: Rc::new(Cell::new(offset)),
        }
    }
    #[must_use]
    pub fn offset(&self) -> Offset {
        self.offset.get()
    }
    #[must_use]
    pub fn sigma(&self) -> f32 {
        self.sigma.get()
    }
    #[must_use]
    pub fn color(&self) -> Color {
        self.color.get()
    }
    pub fn set_offset(&self, offset: Offset) -> bool {
        let offset = Offset::finite_or_zero(offset);
        if self.offset() == offset {
            return false;
        }
        self.offset.set(offset);
        true
    }
    pub fn set_sigma(&self, sigma: f32) -> bool {
        let sigma = normalize_sigma(sigma);
        if self.sigma() == sigma {
            return false;
        }
        self.sigma.set(sigma);
        true
    }
    pub fn set_color(&self, color: Color) -> bool {
        if self.color() == color {
            return false;
        }
        self.color.set(color);
        true
    }
    pub fn animate_offset_to(&self, target: Offset, duration: Duration, now: Instant) {
        self.from.set(self.offset());
        self.to.set(Offset::finite_or_zero(target));
        let animation = AnimationController::new(duration);
        animation.forward(now);
        *self.animation.borrow_mut() = animation;
    }
    pub(super) fn tick(&self, now: Instant) -> bool {
        let animation = self.animation.borrow();
        if !animation.tick(now) {
            return false;
        }
        let t = animation.value();
        let from = self.from.get();
        let to = self.to.get();
        self.set_offset(Offset::new(
            from.x + (to.x - from.x) * t,
            from.y + (to.y - from.y) * t,
        ))
    }
    pub(super) fn is_active(&self) -> bool {
        self.animation.borrow().is_active()
    }
}
impl Default for DropShadowController {
    fn default() -> Self {
        Self::new(Offset::new(0., 4.), 8., Color::rgba(0, 0, 0, 96))
    }
}

/// Re-times a transition controller's fresh animation: eased by `curve`, and
/// started at `now` or on the next tick.
fn restart_animation(slot: &Rc<RefCell<AnimationController>>, curve: Curve, now: Option<Instant>) {
    let animation = slot.borrow();
    animation.set_curve(curve);
    match now {
        Some(now) => animation.forward(now),
        None => animation.forward_on_next_tick(),
    };
}

/// Independent transform components composed in a fixed order: the child is
/// scaled, skewed and rotated about `origin`, then translated by
/// `translation` plus `fraction` of its own size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AffineParts {
    pub translation: Offset,
    /// Translation as a fraction of the child's size.
    pub fraction: Offset,
    pub scale_x: f32,
    pub scale_y: f32,
    /// Clockwise radians.
    pub rotation: f32,
    pub skew_x: f32,
    pub skew_y: f32,
    /// Pivot for scale, skew and rotation, in the child's box.
    pub origin: incular_config::Alignment,
}

impl Default for AffineParts {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl AffineParts {
    pub const IDENTITY: Self = Self {
        translation: Offset::ZERO,
        fraction: Offset::ZERO,
        scale_x: 1.,
        scale_y: 1.,
        rotation: 0.,
        skew_x: 0.,
        skew_y: 0.,
        origin: incular_config::Alignment::CENTER,
    };

    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.translation == Offset::ZERO
            && self.fraction == Offset::ZERO
            && self.scale_x == 1.
            && self.scale_y == 1.
            && self.rotation == 0.
            && self.skew_x == 0.
            && self.skew_y == 0.
    }

    /// The composed transform for a child of `size`.
    #[must_use]
    pub fn resolve(&self, size: Size) -> CoreTransform {
        let finite = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        let pivot = Offset::new(
            (self.origin.x + 1.) * 0.5 * size.width,
            (self.origin.y + 1.) * 0.5 * size.height,
        );
        let mut local = CoreTransform::IDENTITY;
        let rotation = finite(self.rotation, 0.);
        if rotation != 0. {
            local = CoreTransform::rotation(rotation);
        }
        if self.skew_x != 0. || self.skew_y != 0. {
            local = local.then(CoreTransform::skew(
                finite(self.skew_x, 0.),
                finite(self.skew_y, 0.),
            ));
        }
        if self.scale_x != 1. || self.scale_y != 1. {
            local = local.then(CoreTransform::scale_non_uniform(
                finite(self.scale_x, 1.),
                finite(self.scale_y, 1.),
            ));
        }
        let translation = Offset::new(
            finite(self.translation.x, 0.) + finite(self.fraction.x, 0.) * size.width,
            finite(self.translation.y, 0.) + finite(self.fraction.y, 0.) * size.height,
        );
        CoreTransform::translation(translation)
            .then(CoreTransform::translation(pivot))
            .then(local)
            .then(CoreTransform::translation(Offset::new(-pivot.x, -pivot.y)))
    }
}

/// Retained affine transform state for motion. Setting new parts changes
/// only a compositor transform layer: the child keeps its layout and picture.
#[derive(Clone, Default)]
pub struct AffineController {
    parts: Rc<Cell<AffineParts>>,
}

impl std::fmt::Debug for AffineController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AffineController")
            .field("parts", &self.parts())
            .finish()
    }
}

impl PartialEq for AffineController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.parts, &other.parts)
    }
}

impl AffineController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn parts(&self) -> AffineParts {
        self.parts.get()
    }

    /// Replaces the parts; returns whether they changed.
    pub fn set_parts(&self, parts: AffineParts) -> bool {
        if self.parts.get() == parts {
            return false;
        }
        self.parts.set(parts);
        true
    }
}
