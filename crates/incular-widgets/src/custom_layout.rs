//! Delegate-driven layouts: Flutter's `CustomSingleChildLayout`,
//! `CustomMultiChildLayout` with `LayoutId` (`widgets/basic.dart`,
//! `rendering/shifted_box.dart`, `rendering/custom_layout.dart`) and `Flow`
//! (`rendering/flow.dart`), plus `PositionedDirectional` and
//! `IgnoreBaseline`.

use incular_core::compact_sort::CompactSort as _;
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    fmt,
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::reactivity::ReactiveCell;
use incular_core::{Offset, Size, Transform as CoreTransform};

use crate::tree::{ChildLayoutMode, OpacityController, RetainedState, WidgetKind};
use crate::{Builder, Opacity, Positioned, Widget};

/// A retained notification source for changes in a custom layout delegate's inputs.
#[derive(Clone)]
pub struct LayoutRelayout(Rc<ReactiveCell<u64>>);

impl Default for LayoutRelayout {
    fn default() -> Self {
        Self(Rc::new(ReactiveCell::new(0)))
    }
}

impl LayoutRelayout {
    /// Invalidates subscribed layout without rebuilding or replacing the delegate.
    pub fn notify(&self) {
        {
            let mut revision = self.0.borrow_mut();
            *revision = revision.wrapping_add(1);
        }
        self.0.source().notify();
    }

    fn track(&self) -> u64 {
        self.0.source().track();
        *self.0.borrow()
    }
}

/// Flutter's `SingleChildLayoutDelegate`: sizes the box, constrains the
/// child and places it.
pub trait SingleChildLayoutDelegate: 'static {
    /// An optional signal for relayout without replacing this delegate.
    fn relayout(&self) -> Option<LayoutRelayout> {
        None
    }

    /// The box's size, then constrained to `constraints`. Defaults to the
    /// biggest size the constraints allow.
    ///
    /// A custom implementation must return a size; it cannot leave a
    /// mutable render object's size unset.
    ///
    /// ```compile_fail,E0308
    /// use incular_config::Constraints;
    /// use incular_core::Size;
    /// use incular_widgets::SingleChildLayoutDelegate;
    ///
    /// struct MissingSize;
    /// impl SingleChildLayoutDelegate for MissingSize {
    ///     fn get_size(&self, _: Constraints) -> Size {}
    ///     fn should_relayout(&self, _: &Self) -> bool { false }
    /// }
    /// ```
    fn get_size(&self, constraints: Constraints) -> Size {
        constraints.biggest()
    }

    /// Optional measurement without running `get_size` or laying out the
    /// child. The result is constrained by the caller. Leave it unavailable
    /// when measuring requires live layout state or a side effect.
    fn get_dry_size(&self, _constraints: Constraints) -> Option<Size> {
        None
    }

    /// A baseline in this box's local coordinates, for the measured size.
    /// This must be a pure query and may be called during either dry
    /// measurement or real layout. `None` means this policy has no baseline.
    fn baseline_for_size(&self, _size: Size, _policy: incular_text::TextBaseline) -> Option<f32> {
        None
    }

    /// The constraints the child lays out under. Defaults to the box's.
    fn get_constraints_for_child(&self, constraints: Constraints) -> Constraints {
        constraints
    }

    /// The child's offset within the box. Defaults to the origin.
    fn get_position_for_child(&self, _size: Size, _child_size: Size) -> Offset {
        Offset::ZERO
    }

    /// Whether replacing `old` with this delegate needs a new layout. A
    /// delegate of another type always relayouts.
    fn should_relayout(&self, old: &Self) -> bool
    where
        Self: Sized;
}

/// Flutter's `MultiChildLayoutDelegate`: lays out and places the
/// [`LayoutId`] children of a [`CustomMultiChildLayout`].
pub trait MultiChildLayoutDelegate: 'static {
    /// An optional signal for relayout without replacing this delegate.
    fn relayout(&self) -> Option<LayoutRelayout> {
        None
    }

    /// The box's size, then constrained to `constraints`. Defaults to the
    /// biggest size the constraints allow.
    fn get_size(&self, constraints: Constraints) -> Size {
        constraints.biggest()
    }

    /// Optionally measures the box without running live size or placement
    /// callbacks. The result is constrained by the caller. Return `None`
    /// when the size cannot be computed without live context.
    fn get_dry_size(&self, _constraints: Constraints) -> Option<Size> {
        None
    }

    /// Lays out every child through `children` and positions them.
    fn perform_layout(&self, size: Size, children: &mut MultiChildLayoutContext<'_>);

    /// Whether replacing `old` with this delegate needs a new layout. A
    /// delegate of another type always relayouts.
    fn should_relayout(&self, old: &Self) -> bool
    where
        Self: Sized;
}

/// Flutter's `FlowDelegate`: sizes the flow, constrains each child and
/// paints the children with transforms.
pub trait FlowDelegate: 'static {
    /// The flow's size, then constrained to `constraints`. Defaults to the
    /// biggest size the constraints allow.
    fn get_size(&self, constraints: Constraints) -> Size {
        constraints.biggest()
    }

    /// Optionally measures the flow without real layout or painting.
    /// The ancestor bounds constrain the returned size. Return `None`
    /// when the policy needs live state.
    fn get_dry_size(&self, _constraints: Constraints) -> Option<Size> {
        None
    }

    /// The constraints the child at `index` lays out under. Defaults to the
    /// flow's.
    fn get_constraints_for_child(&self, _index: usize, constraints: Constraints) -> Constraints {
        constraints
    }

    /// Paints children through [`FlowPaintingContext::paint_child`].
    /// Children it does not paint are neither drawn nor hit-tested.
    fn paint_children(&self, context: &mut FlowPaintingContext<'_>);

    /// Whether replacing `old` with this delegate needs a new layout.
    /// Defaults to false.
    fn should_relayout(&self, _old: &Self) -> bool
    where
        Self: Sized,
    {
        false
    }

    /// Whether replacing `old` with this delegate needs the children
    /// painted again.
    fn should_repaint(&self, old: &Self) -> bool
    where
        Self: Sized;
}

/// A retained delegate. Identity compares without user code; the replacement
/// makes the type-aware relayout decision at the render update boundary.
#[doc(hidden)]
pub struct DelegateCell<D: ?Sized> {
    delegate: Rc<D>,
    concrete: Rc<dyn Any>,
    changed: fn(&dyn Any, &dyn Any) -> bool,
    relayout: Option<LayoutRelayout>,
    relayout_revision: u64,
    relayout_on_system_font_change: bool,
}

impl<D: ?Sized> Clone for DelegateCell<D> {
    fn clone(&self) -> Self {
        Self {
            delegate: self.delegate.clone(),
            concrete: self.concrete.clone(),
            changed: self.changed,
            relayout: self.relayout.clone(),
            relayout_revision: self.relayout_revision,
            relayout_on_system_font_change: self.relayout_on_system_font_change,
        }
    }
}

impl<D: ?Sized> DelegateCell<D> {
    pub(crate) fn get(&self) -> &D {
        &self.delegate
    }

    fn tracked(&self) -> Self {
        let mut next = self.clone();
        if let Some(relayout) = &self.relayout {
            next.relayout_revision = relayout.track();
        }
        next
    }

    fn changes_from(&self, old: &Self) -> bool {
        let replaced = !Rc::ptr_eq(&self.concrete, &old.concrete);
        let needs_layout = replaced && (self.changed)(&*self.concrete, &*old.concrete);
        let notified = self
            .relayout
            .as_ref()
            .zip(old.relayout.as_ref())
            .is_some_and(|(new, old)| Rc::ptr_eq(&new.0, &old.0))
            && self.relayout_revision != old.relayout_revision;
        needs_layout || notified
    }
}
impl<D: ?Sized> PartialEq for DelegateCell<D> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.concrete, &other.concrete)
            && self.relayout_revision == other.relayout_revision
            && self.relayout_on_system_font_change == other.relayout_on_system_font_change
    }
}

fn single_changed<T: SingleChildLayoutDelegate>(new: &dyn Any, old: &dyn Any) -> bool {
    match (new.downcast_ref::<T>(), old.downcast_ref::<T>()) {
        (Some(new), Some(old)) => new.should_relayout(old),
        _ => true,
    }
}

fn multi_changed<T: MultiChildLayoutDelegate>(new: &dyn Any, old: &dyn Any) -> bool {
    match (new.downcast_ref::<T>(), old.downcast_ref::<T>()) {
        (Some(new), Some(old)) => new.should_relayout(old),
        _ => true,
    }
}

fn flow_layout_changed<T: FlowDelegate>(new: &dyn Any, old: &dyn Any) -> bool {
    match (new.downcast_ref::<T>(), old.downcast_ref::<T>()) {
        (Some(new), Some(old)) => new.should_relayout(old),
        _ => true,
    }
}

fn flow_paint_changed<T: FlowDelegate>(new: &dyn Any, old: &dyn Any) -> bool {
    match (new.downcast_ref::<T>(), old.downcast_ref::<T>()) {
        (Some(new), Some(old)) => new.should_repaint(old),
        _ => true,
    }
}

/// The Flow render configuration and its optional paint dependency.
#[derive(Clone)]
#[doc(hidden)]
pub struct FlowRenderDelegate {
    base: DelegateCell<dyn FlowDelegate>,
    type_name: &'static str,
    relayout: fn(&dyn Any, &dyn Any) -> bool,
    repaint: Option<Rc<FlowRepaintSource>>,
    clip_behavior: incular_config::Clip,
    observation: u64,
}

struct FlowRepaintSource {
    source: Rc<dyn crate::Listenable>,
    // Cache the controller set at registration rather than asking the
    // Listenable or allocating a ticker subtree every frame.
    controllers: Vec<incular_animation::AnimationController>,
    revision: Cell<u64>,
}

impl PartialEq for FlowRenderDelegate {
    fn eq(&self, other: &Self) -> bool {
        self.base == other.base
            && self.observation == other.observation
            && self.clip_behavior == other.clip_behavior
            && match (&self.repaint, &other.repaint) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl FlowRenderDelegate {
    pub(crate) fn get(&self) -> &dyn FlowDelegate {
        self.base.get()
    }

    pub(crate) fn type_name(&self) -> &'static str {
        self.type_name
    }

    fn tracked(&self) -> Self {
        let mut next = self.clone();
        if let Some(repaint) = &self.repaint {
            repaint.source.track();
            // Render dependency invalidation lowers this retained widget
            // again. The changed stamp requests paint, never build/layout.
            let revision = repaint.revision.get().wrapping_add(1);
            repaint.revision.set(revision);
            next.observation = revision;
        }
        next
    }

    pub(crate) fn controllers(&self) -> &[incular_animation::AnimationController] {
        self.repaint
            .as_ref()
            .map_or(&[], |repaint| repaint.controllers.as_slice())
    }

    pub(crate) fn needs_layout_from(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.base.concrete, &old.base.concrete)
            && (self.relayout)(&*self.base.concrete, &*old.base.concrete)
    }

    pub(crate) fn needs_paint_from(&self, old: &Self) -> bool {
        self.observation != old.observation
            || self.clip_behavior != old.clip_behavior
            || self.base.changes_from(&old.base)
    }
}

/// The delegate of a [`WidgetKind::CustomLayout`].
#[derive(Clone, PartialEq)]
#[doc(hidden)]
pub enum CustomLayoutDelegate {
    Single(DelegateCell<dyn SingleChildLayoutDelegate>),
    Multi(DelegateCell<dyn MultiChildLayoutDelegate>),
    /// Boxed: twice the size of the others, and rare.
    Flow(Box<FlowRenderDelegate>),
    Slotted(crate::slotted_layout::SlottedLayout),
    /// A single child laid out first under the box's constraints; the box
    /// then takes its size and the child's offset from the child's size.
    ChildSized(ChildSizedLayout),
    /// An application [`crate::RenderBox`] created by a render-object widget.
    RenderBox(crate::render_box::RenderBoxCell),
}

/// A layout that sizes its box after laying its only child out under the
/// box's constraints: the order of a `performLayout` that reads
/// `child.size`, such as `RenderAnimatedSize`'s.
#[derive(Clone)]
#[doc(hidden)]
pub struct ChildSizedLayout {
    layout: Rc<dyn Fn(Constraints, Size) -> (Size, Offset)>,
    reflow: bool,
    overflow_clip: Option<incular_config::Clip>,
}

impl ChildSizedLayout {
    /// `layout(constraints, child_size)` returns the box size, constrained
    /// afterwards, and the child's offset. Without a child the size is
    /// `Size::ZERO`.
    pub(crate) fn new(layout: impl Fn(Constraints, Size) -> (Size, Offset) + 'static) -> Self {
        Self {
            layout: Rc::new(layout),
            reflow: false,
            overflow_clip: None,
        }
    }

    /// Like [`Self::new`], but a box size that differs from the child's lays
    /// the child out again, tightly, at that size (text reflows).
    pub(crate) fn reflowing(layout: impl Fn(Constraints, Size) -> Size + 'static) -> Self {
        Self {
            layout: Rc::new(move |constraints, child| (layout(constraints, child), Offset::ZERO)),
            reflow: true,
            overflow_clip: None,
        }
    }

    pub(crate) fn layout(&self, constraints: Constraints, child: Size) -> (Size, Offset) {
        (self.layout)(constraints, child)
    }

    pub(crate) fn reflows(&self) -> bool {
        self.reflow
    }

    pub(crate) fn clip_overflow(mut self, behavior: incular_config::Clip) -> Self {
        self.overflow_clip = Some(behavior);
        self
    }

    pub(crate) fn overflow_clip(&self) -> Option<incular_config::Clip> {
        self.overflow_clip
    }
}

/// A new layout closure always lays out again.
impl PartialEq for ChildSizedLayout {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.layout, &other.layout)
            && self.reflow == other.reflow
            && self.overflow_clip == other.overflow_clip
    }
}

impl fmt::Debug for CustomLayoutDelegate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.type_name())
    }
}

impl CustomLayoutDelegate {
    #[doc(hidden)]
    pub fn overflow_clip(&self) -> Option<incular_config::Clip> {
        match self {
            Self::ChildSized(layout) => layout.overflow_clip(),
            Self::Flow(delegate) => Some(delegate.clip_behavior),
            _ => None,
        }
    }

    pub(crate) fn uses_system_fonts_for_layout(&self) -> bool {
        match self {
            Self::Single(delegate) => delegate.relayout_on_system_font_change,
            Self::Multi(delegate) => delegate.relayout_on_system_font_change,
            _ => false,
        }
    }

    pub(crate) fn tracked(&self) -> Self {
        match self {
            Self::Single(delegate) => Self::Single(delegate.tracked()),
            Self::Multi(delegate) => Self::Multi(delegate.tracked()),
            Self::Flow(delegate) => Self::Flow(Box::new(delegate.tracked())),
            _ => self.clone(),
        }
    }

    /// Called on the new delegate, not as an equality side effect. A false
    /// result keeps this layout but still installs the new delegate.
    pub(crate) fn changes_from(&self, old: &Self) -> bool {
        match (self, old) {
            (Self::Single(new), Self::Single(old)) => new.changes_from(old),
            (Self::Multi(new), Self::Multi(old)) => new.changes_from(old),
            (Self::Flow(new), Self::Flow(old)) => {
                new.needs_layout_from(old) || new.needs_paint_from(old)
            }
            _ => self != old,
        }
    }

    /// The Flutter widget this layout implements.
    pub(crate) const fn type_name(&self) -> &'static str {
        match self {
            Self::Single(_) => "CustomSingleChildLayout",
            Self::Multi(_) => "CustomMultiChildLayout",
            Self::Flow(_) => "Flow",
            Self::Slotted(_) => "SlottedRenderObjectWidget",
            Self::ChildSized(_) => "ChildSizedLayout",
            Self::RenderBox(_) => "RenderObjectWidget",
        }
    }
}

/// The id a [`LayoutId`] gives its child.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LayoutChildId(Rc<str>);

impl From<&str> for LayoutChildId {
    fn from(value: &str) -> Self {
        Self(value.into())
    }
}

impl From<String> for LayoutChildId {
    fn from(value: String) -> Self {
        Self(value.into())
    }
}

impl From<usize> for LayoutChildId {
    fn from(value: usize) -> Self {
        Self(value.to_string().into())
    }
}

/// What [`MultiChildLayoutDelegate::perform_layout`] lays its children out
/// through: Flutter's `hasChild`, `layoutChild` and `positionChild`.
pub struct MultiChildLayoutContext<'a> {
    ids: &'a HashMap<LayoutChildId, usize>,
    layout: &'a mut dyn FnMut(usize, Constraints) -> Size,
    offsets: &'a mut [Offset],
    laid_out: &'a mut [bool],
}

impl MultiChildLayoutContext<'_> {
    #[must_use]
    pub fn has_child(&self, id: impl Into<LayoutChildId>) -> bool {
        self.ids.contains_key(&id.into())
    }

    /// Lays the child out and returns its size.
    ///
    /// # Panics
    /// Panics when no child has `id`, where Flutter throws.
    pub fn layout_child(&mut self, id: impl Into<LayoutChildId>, constraints: Constraints) -> Size {
        self.try_layout_child(id, constraints)
            .expect("CustomMultiChildLayout has no child with this id; use try_layout_child")
    }

    /// Lays the child out and returns its size, or reports a missing child.
    ///
    /// # Errors
    ///
    /// Returns [`MissingLayoutChild`] when no child has `id`.
    pub fn try_layout_child(
        &mut self,
        id: impl Into<LayoutChildId>,
        constraints: Constraints,
    ) -> Result<Size, LayoutChildError> {
        let id = id.into();
        let Some(&index) = self.ids.get(&id) else {
            return Err(LayoutChildError::Missing(MissingLayoutChild(id)));
        };
        if std::mem::replace(&mut self.laid_out[index], true) {
            return Err(LayoutChildError::AlreadyLaidOut(id));
        }
        Ok((self.layout)(index, constraints))
    }

    /// Places the child. Children start at the origin.
    ///
    /// # Panics
    /// Panics when no child has `id`, where Flutter throws.
    pub fn position_child(&mut self, id: impl Into<LayoutChildId>, offset: Offset) {
        self.try_position_child(id, offset)
            .expect("CustomMultiChildLayout has no child with this id; use try_position_child");
    }

    /// Places the child, or reports a missing child.
    ///
    /// # Errors
    ///
    /// Returns [`MissingLayoutChild`] when no child has `id`.
    pub fn try_position_child(
        &mut self,
        id: impl Into<LayoutChildId>,
        offset: Offset,
    ) -> Result<(), MissingLayoutChild> {
        let index = self.index(id.into())?;
        self.offsets[index] = offset;
        Ok(())
    }

    fn index(&self, id: LayoutChildId) -> Result<usize, MissingLayoutChild> {
        self.ids.get(&id).copied().ok_or(MissingLayoutChild(id))
    }
}

/// A multi-child layout delegate named a child id that does not exist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingLayoutChild(pub LayoutChildId);

impl fmt::Display for MissingLayoutChild {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "CustomMultiChildLayout has no child with id {:?}",
            self.0
        )
    }
}

impl std::error::Error for MissingLayoutChild {}

/// Failure to lay out a named child.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LayoutChildError {
    #[error(transparent)]
    Missing(#[from] MissingLayoutChild),
    #[error("CustomMultiChildLayout child {0:?} was laid out more than once")]
    AlreadyLaidOut(LayoutChildId),
}

/// Runs a multi-child delegate. Every child must be laid out exactly once.
pub(crate) fn perform_multi_child_layout(
    delegate: &dyn MultiChildLayoutDelegate,
    size: Size,
    ids: &HashMap<LayoutChildId, usize>,
    child_count: usize,
    layout: &mut dyn FnMut(usize, Constraints) -> Size,
) -> Result<Vec<Offset>, Vec<LayoutChildId>> {
    let mut offsets = vec![Offset::ZERO; child_count];
    let mut laid_out = vec![false; child_count];
    delegate.perform_layout(
        size,
        &mut MultiChildLayoutContext {
            ids,
            layout,
            offsets: &mut offsets,
            laid_out: &mut laid_out,
        },
    );
    if laid_out.iter().all(|laid_out| *laid_out) {
        return Ok(offsets);
    }
    let mut missing: Vec<_> = ids.iter().filter(|(_, index)| !laid_out[**index]).collect();
    missing.compact_sort_by_key(|(_, index)| **index);
    Err(missing.into_iter().map(|(id, _)| id.clone()).collect())
}

/// What [`FlowDelegate::paint_children`] paints through: Flutter's
/// `FlowPaintingContext`.
pub struct FlowPaintingContext<'a> {
    size: Size,
    child_sizes: &'a [Size],
    painted: Vec<Option<(CoreTransform, f32)>>,
    order: Vec<usize>,
    failed: Option<FlowPaintError>,
}

type FlowPaintOperations = (Vec<Option<(CoreTransform, f32)>>, Vec<usize>);

impl<'a> FlowPaintingContext<'a> {
    pub(crate) fn new(size: Size, child_sizes: &'a [Size]) -> Self {
        Self {
            size,
            child_sizes,
            painted: vec![None; child_sizes.len()],
            order: Vec::with_capacity(child_sizes.len()),
            failed: None,
        }
    }

    /// The flow's size.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    #[must_use]
    pub const fn child_count(&self) -> usize {
        self.child_sizes.len()
    }

    #[must_use]
    pub fn get_child_size(&self, index: usize) -> Option<Size> {
        self.child_sizes.get(index).copied()
    }

    /// Paints the child at `index` with `transform` and `opacity`. Paint
    /// and hit testing follow the order of these calls.
    ///
    /// An out-of-range or repeated child invalidates this paint pass.
    /// The render object reports the failure without committing any
    /// partial work. Use the fallible form to handle invalid requests
    /// inside the delegate instead.
    pub fn paint_child(&mut self, index: usize, transform: CoreTransform, opacity: f32) {
        if let Err(error) = self.try_paint_child(index, transform, opacity) {
            self.failed = Some(error);
        }
    }

    /// Paints the child at `index` like [`Self::paint_child`], or reports why
    /// it cannot be painted.
    ///
    /// # Errors
    ///
    /// Returns [`FlowPaintError`] when `index` is out of range or the child
    /// was already painted.
    pub fn try_paint_child(
        &mut self,
        index: usize,
        transform: CoreTransform,
        opacity: f32,
    ) -> Result<(), FlowPaintError> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        let slot = self
            .painted
            .get_mut(index)
            .ok_or(FlowPaintError::IndexOutOfRange(index))?;
        if slot.is_some() {
            return Err(FlowPaintError::AlreadyPainted(index));
        }
        *slot = Some((transform, opacity.clamp(0., 1.)));
        self.order.push(index);
        Ok(())
    }

    pub(crate) fn into_painted(self) -> Result<FlowPaintOperations, FlowPaintError> {
        match self.failed {
            Some(error) => Err(error),
            None => Ok((self.painted, self.order)),
        }
    }
}

/// Why a [`FlowPaintingContext`] refused to paint a child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlowPaintError {
    /// The child index is not below the flow's child count.
    IndexOutOfRange(usize),
    /// The child at this index was already painted.
    AlreadyPainted(usize),
}

impl fmt::Display for FlowPaintError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IndexOutOfRange(index) => write!(formatter, "flow has no child at index {index}"),
            Self::AlreadyPainted(index) => {
                write!(formatter, "flow child {index} can be painted once")
            }
        }
    }
}

impl std::error::Error for FlowPaintError {}

struct FlowSlotState {
    transform: Cell<CoreTransform>,
    painted: Cell<bool>,
    opacity: OpacityController,
}

/// One child's paint state in a [`Flow`], written by the flow's layout.
/// The slot wraps the child as a transform (and an opacity) whose value it
/// reads from here.
#[derive(Clone)]
#[doc(hidden)]
pub struct FlowSlot(Rc<FlowSlotState>);

impl PartialEq for FlowSlot {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for FlowSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FlowSlot")
            .field("transform", &self.0.transform.get())
            .field("painted", &self.0.painted.get())
            .finish()
    }
}

impl FlowSlot {
    fn new() -> Self {
        Self(Rc::new(FlowSlotState {
            transform: Cell::new(CoreTransform::IDENTITY),
            painted: Cell::new(false),
            opacity: OpacityController::new(),
        }))
    }

    pub(crate) fn transform(&self) -> CoreTransform {
        self.0.transform.get()
    }

    pub(crate) fn painted(&self) -> bool {
        self.0.painted.get()
    }

    pub(crate) fn opacity(&self) -> &OpacityController {
        &self.0.opacity
    }

    /// Records the delegate's paint call for this child, if any.
    pub(crate) fn set(&self, painted: Option<(CoreTransform, f32)>) {
        let (transform, opacity) = painted.unwrap_or((CoreTransform::IDENTITY, 1.));
        self.0.painted.set(painted.is_some());
        self.0.transform.set(transform);
        let _ = self.0.opacity.set_opacity(opacity);
    }

    fn wrap(&self, child: Widget) -> Widget {
        Widget::from_kind(WidgetKind::Transform {
            transform: CoreTransform::IDENTITY.into(),
            source_matrix: None,
            origin: Some(Offset::ZERO),
            alignment: None,
            fraction: None,
            transform_hit_tests: true,
            slot: Some(self.clone()),
            filter_quality: None,
            child: Some(Opacity::controlled(self.0.opacity.clone(), child).into()),
        })
    }
}

/// Flutter's `CustomSingleChildLayout`.
pub struct CustomSingleChildLayout {
    delegate: DelegateCell<dyn SingleChildLayoutDelegate>,
    child: Option<Widget>,
}

impl CustomSingleChildLayout {
    #[must_use]
    pub fn new<D: SingleChildLayoutDelegate>(delegate: D, child: impl Into<Widget>) -> Self {
        Self::with_optional_child(delegate, Some(child.into()))
    }

    /// Creates a layout whose delegate still sizes the box, but has no child
    /// to constrain or position.
    #[must_use]
    pub fn without_child<D: SingleChildLayoutDelegate>(delegate: D) -> Self {
        Self::with_optional_child(delegate, None)
    }

    fn with_optional_child<D: SingleChildLayoutDelegate>(
        delegate: D,
        child: Option<Widget>,
    ) -> Self {
        let delegate = Rc::new(delegate);
        Self {
            delegate: DelegateCell {
                delegate: delegate.clone(),
                relayout: delegate.relayout(),
                concrete: delegate,
                changed: single_changed::<D>,
                relayout_revision: 0,
                relayout_on_system_font_change: false,
            },
            child,
        }
    }
    /// Opts in when the delegate sizes content using system fonts. A
    /// font notification preserves the current layout until the next
    /// frame's transient phase, then reruns this delegate without rebuilding.
    #[must_use]
    pub fn relayout_on_system_font_change(mut self, enabled: bool) -> Self {
        self.delegate.relayout_on_system_font_change = enabled;
        self
    }
}

impl From<CustomSingleChildLayout> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: CustomSingleChildLayout) -> Self {
        Widget::from_kind(WidgetKind::CustomLayout {
            delegate: CustomLayoutDelegate::Single(value.delegate),
            children: value.child.into_iter().collect(),
        })
    }
}

/// Flutter's `CustomMultiChildLayout`: every child is a [`LayoutId`].
pub struct CustomMultiChildLayout {
    delegate: DelegateCell<dyn MultiChildLayoutDelegate>,
    children: Vec<Widget>,
}

impl CustomMultiChildLayout {
    #[must_use]
    pub fn new<D: MultiChildLayoutDelegate>(
        delegate: D,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self::with_shared_delegate(Rc::new(delegate), children)
    }

    /// Uses the same delegate instance in multiple layouts, including nested
    /// layouts. Each call receives its own temporary child-slot context; the
    /// delegate does not own a mutable active child map.
    #[must_use]
    pub fn with_shared_delegate<D: MultiChildLayoutDelegate>(
        delegate: Rc<D>,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self {
            delegate: DelegateCell {
                delegate: delegate.clone(),
                relayout: delegate.relayout(),
                concrete: delegate,
                changed: multi_changed::<D>,
                relayout_revision: 0,
                relayout_on_system_font_change: false,
            },
            children: children.into_iter().map(Into::into).collect(),
        }
    }
    /// Opts in when the delegate sizes content using system fonts. A
    /// font notification preserves the current layout until the next
    /// frame's transient phase, then reruns this delegate without rebuilding.
    #[must_use]
    pub fn relayout_on_system_font_change(mut self, enabled: bool) -> Self {
        self.delegate.relayout_on_system_font_change = enabled;
        self
    }
}

impl From<CustomMultiChildLayout> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: CustomMultiChildLayout) -> Self {
        Widget::from_kind(WidgetKind::CustomLayout {
            delegate: CustomLayoutDelegate::Multi(value.delegate),
            children: value.children,
        })
    }
}

/// Flutter's `LayoutId`: names a [`CustomMultiChildLayout`] child.
pub struct LayoutId {
    id: LayoutChildId,
    child: Widget,
}

impl LayoutId {
    #[must_use]
    pub fn new(id: impl Into<LayoutChildId>, child: impl Into<Widget>) -> Self {
        Self {
            id: id.into(),
            child: child.into(),
        }
    }
}

impl From<LayoutId> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: LayoutId) -> Self {
        Widget::from_kind(WidgetKind::LayoutId {
            id: value.id,
            child: value.child,
        })
    }
}

/// Flutter's `Flow`: lays each child out under the delegate's constraints
/// at the origin, then paints it with the transform and opacity the
/// delegate gives. Paint transforms are compositor-only, as in Flutter.
///
/// A repaint Listenable can update geometry used for painting and input
/// without rebuilding or measuring the flow's children.
pub struct Flow {
    delegate: FlowRenderDelegate,
    children: Vec<Widget>,
    wrap_children: bool,
}

impl Flow {
    #[must_use]
    pub fn new<D: FlowDelegate>(
        delegate: D,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        let delegate = Rc::new(delegate);
        Self {
            delegate: FlowRenderDelegate {
                type_name: std::any::type_name::<D>(),
                base: DelegateCell {
                    delegate: delegate.clone(),
                    relayout: None,
                    concrete: delegate,
                    changed: flow_paint_changed::<D>,
                    relayout_revision: 0,
                    relayout_on_system_font_change: false,
                },
                relayout: flow_layout_changed::<D>,
                repaint: None,
                clip_behavior: incular_config::Clip::HardEdge,
                observation: 0,
            },
            children: children.into_iter().map(Into::into).collect(),
            wrap_children: true,
        }
    }
    /// A Flow whose children are not automatically wrapped in individual
    /// repaint boundaries.
    #[must_use]
    pub fn unwrapped<D: FlowDelegate>(
        delegate: D,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        let mut flow = Self::new(delegate, children);
        flow.wrap_children = false;
        flow
    }

    /// Sets the viewport clip. Both constructors default to HardEdge.
    #[must_use]
    pub fn clip_behavior(mut self, clip_behavior: incular_config::Clip) -> Self {
        self.delegate.clip_behavior = clip_behavior;
        self
    }

    /// Requests repaint when this Listenable changes, like Flutter's
    /// `FlowDelegate(repaint: ...)`.
    #[must_use]
    pub fn repaint(mut self, listenable: impl crate::Listenable + 'static) -> Self {
        let controllers = listenable.controllers();
        self.delegate.repaint = Some(Rc::new(FlowRepaintSource {
            source: Rc::new(listenable),
            controllers,
            revision: Cell::new(0),
        }));
        self
    }
}

/// The flow's slots, kept across rebuilds so each child's paint state and
/// opacity controller stay attached to it.
struct FlowSlots(RefCell<Vec<FlowSlot>>);

impl RetainedState for FlowSlots {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl From<Flow> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Flow) -> Self {
        let sizing = value.delegate.clone();
        let value = Rc::new(value);
        Widget::retained_builder(
            |_| FlowSlots(RefCell::new(Vec::new())),
            move |slots, _, _| {
                let mut slots = slots.0.borrow_mut();
                while slots.len() < value.children.len() {
                    slots.push(FlowSlot::new());
                }
                Widget::from_kind(WidgetKind::CustomLayout {
                    delegate: CustomLayoutDelegate::Flow(Box::new(value.delegate.clone())),
                    children: value
                        .children
                        .iter()
                        .zip(slots.iter())
                        .map(|(child, slot)| {
                            let child = if value.wrap_children {
                                crate::RepaintBoundary::new(child.clone()).into()
                            } else {
                                child.clone()
                            };
                            slot.wrap(child)
                        })
                        .collect(),
                })
            },
            false,
        )
        .with_retained_dry_size(move |bounds| sizing.get().get_dry_size(bounds))
    }
}

/// Flutter's `PositionedDirectional`: a [`Positioned`] whose start and end
/// follow the ambient [`Directionality`](crate::Directionality).
#[derive(Clone)]
pub struct PositionedDirectional {
    start: Option<f32>,
    top: Option<f32>,
    end: Option<f32>,
    bottom: Option<f32>,
    width: Option<f32>,
    height: Option<f32>,
    child: Widget,
}

impl PositionedDirectional {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            start: None,
            top: None,
            end: None,
            bottom: None,
            width: None,
            height: None,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn start(mut self, start: f32) -> Self {
        self.start = Some(start);
        self
    }

    #[must_use]
    pub fn top(mut self, top: f32) -> Self {
        self.top = Some(top);
        self
    }

    #[must_use]
    pub fn end(mut self, end: f32) -> Self {
        self.end = Some(end);
        self
    }

    #[must_use]
    pub fn bottom(mut self, bottom: f32) -> Self {
        self.bottom = Some(bottom);
        self
    }

    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }
    /// Resolves this value to physical insets in the specified direction.
    #[must_use]
    pub fn resolve(self, direction: TextDirection) -> Positioned {
        let (left, right) = match direction {
            TextDirection::Ltr => (self.start, self.end),
            TextDirection::Rtl => (self.end, self.start),
        };
        Positioned {
            left,
            top: self.top,
            right,
            bottom: self.bottom,
            width: self.width,
            height: self.height,
            child: self.child,
        }
    }
}

impl From<PositionedDirectional> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PositionedDirectional) -> Self {
        Builder::new(move |context| {
            value
                .clone()
                .resolve(context.text_direction().unwrap_or(TextDirection::Ltr))
                .into()
        })
        .into()
    }
}

/// Flutter's `IgnoreBaseline`: the child lays out unchanged but reports no
/// baseline, so baseline alignment treats it as having none.
pub struct IgnoreBaseline {
    child: Widget,
}

impl IgnoreBaseline {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}

impl From<IgnoreBaseline> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: IgnoreBaseline) -> Self {
        Widget::from_kind(WidgetKind::ProxyLayout {
            mode: ChildLayoutMode::IgnoreBaseline,
            child: Some(value.child),
        })
    }
}
