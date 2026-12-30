//! Application-defined render boxes: Flutter's `RenderBox` subclassing
//! (`rendering/box.dart`) and its `LeafRenderObjectWidget`,
//! `SingleChildRenderObjectWidget` and `MultiChildRenderObjectWidget`
//! (`widgets/framework.dart`).
//!
//! A [`RenderObjectWidget`] creates one retained [`RenderBox`] when it is
//! mounted and updates that same object whenever a rebuilt widget of the
//! same type replaces it. The box lays out its children through a
//! [`RenderBoxChildren`], answers dry layout, intrinsic and baseline queries
//! through a [`RenderBoxDryChildren`], paints a display list behind its
//! children and hit-tests itself after them.

use std::{
    any::{Any, TypeId, type_name},
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Invalidation, Offset, Size};
use incular_rendering::DisplayList;
use incular_text::TextBaseline;

use crate::Widget;
use crate::custom_layout::CustomLayoutDelegate;
use crate::tree::WidgetKind;

/// Flutter's `debugCannotComputeDryLayout`: the box cannot answer a dry
/// layout or dry baseline query without a real layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DryLayoutUnavailable {
    reason: Option<String>,
}

impl DryLayoutUnavailable {
    /// Unavailable for the given reason, reported with Flutter's summary.
    #[must_use]
    pub fn because(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into()),
        }
    }

    /// The reason given by the box, if any.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// A retained render box with children, laid out by the framework.
///
/// Every method is called by the framework; none is called by a widget.
/// Dry queries (`compute_dry_layout`, the intrinsics and
/// `compute_dry_baseline`) take `&self` and receive no size: Flutter's rule
/// that they must not read the result of a real layout is part of the
/// signature. Use interior mutability for caches or counters.
pub trait RenderBox: Any {
    /// Flutter's `performLayout`: lays out every child once through
    /// `children`, positions them and returns this box's size, which must
    /// satisfy `constraints`.
    fn perform_layout(
        &mut self,
        constraints: Constraints,
        children: &mut RenderBoxChildren<'_>,
    ) -> Size;

    /// Flutter's `computeDryLayout`: the size `perform_layout` would return
    /// for `constraints`, without laying anything out. Defaults to
    /// unavailable.
    ///
    /// # Errors
    ///
    /// Returns [`DryLayoutUnavailable`] when the size needs a real layout.
    fn compute_dry_layout(
        &self,
        _constraints: Constraints,
        _children: &RenderBoxDryChildren<'_>,
    ) -> Result<Size, DryLayoutUnavailable> {
        Err(DryLayoutUnavailable::default())
    }

    /// Flutter's `computeMinIntrinsicWidth`. Defaults to zero.
    fn compute_min_intrinsic_width(
        &self,
        _height: f32,
        _children: &RenderBoxDryChildren<'_>,
    ) -> f32 {
        0.
    }

    /// Flutter's `computeMaxIntrinsicWidth`. Defaults to zero.
    fn compute_max_intrinsic_width(
        &self,
        _height: f32,
        _children: &RenderBoxDryChildren<'_>,
    ) -> f32 {
        0.
    }

    /// Flutter's `computeMinIntrinsicHeight`. Defaults to zero.
    fn compute_min_intrinsic_height(
        &self,
        _width: f32,
        _children: &RenderBoxDryChildren<'_>,
    ) -> f32 {
        0.
    }

    /// Flutter's `computeMaxIntrinsicHeight`. Defaults to zero.
    fn compute_max_intrinsic_height(
        &self,
        _width: f32,
        _children: &RenderBoxDryChildren<'_>,
    ) -> f32 {
        0.
    }

    /// Flutter's `computeDistanceToActualBaseline`: the baseline after the
    /// latest layout, from the top of this box. `None`, the default, means
    /// the box has no such baseline.
    fn compute_distance_to_actual_baseline(
        &self,
        _baseline: TextBaseline,
        _layout: &RenderBoxLayout<'_>,
    ) -> Option<f32> {
        None
    }

    /// Flutter's `computeDryBaseline`: the baseline a layout under
    /// `constraints` would report. Defaults to unavailable.
    ///
    /// Flutter rejects reading `RenderBox.size` here at run time; this
    /// query has no access to the latest layout at all:
    ///
    /// ```compile_fail,E0599
    /// use incular_widgets::RenderBoxDryChildren;
    ///
    /// fn dry_baseline(children: &RenderBoxDryChildren<'_>) -> f32 {
    ///     children.size().height / 2.
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`DryLayoutUnavailable`] when the baseline needs a real
    /// layout.
    fn compute_dry_baseline(
        &self,
        _constraints: Constraints,
        _baseline: TextBaseline,
        _children: &RenderBoxDryChildren<'_>,
    ) -> Result<Option<f32>, DryLayoutUnavailable> {
        Err(DryLayoutUnavailable::default())
    }

    /// Flutter's `paint` for this box's own content, in local coordinates.
    /// The children are painted on top, in order, at their positions.
    fn paint(&self, _size: Size) -> DisplayList {
        DisplayList::default()
    }

    /// Flutter's `hitTestSelf`: whether `position`, inside this box and
    /// missed by every child, hits the box itself. Defaults to false.
    fn hit_test_self(&self, _position: Offset, _size: Size) -> bool {
        false
    }
}

/// How an updated render object must be refreshed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderObjectUpdate {
    /// Nothing observable changed.
    None,
    /// Flutter's `markNeedsPaint`.
    Paint,
    /// Flutter's `markNeedsLayout`, which also repaints.
    #[default]
    Layout,
}

/// Flutter's `RenderObjectWidget`: configuration that creates and updates
/// one retained [`RenderBox`].
pub trait RenderObjectWidget: 'static {
    /// The render object this widget configures.
    type RenderObject: RenderBox;

    /// Flutter's `createRenderObject`, called once when the widget mounts.
    fn create_render_object(&self) -> Self::RenderObject;

    /// Flutter's `updateRenderObject`: applies this configuration to the
    /// object created by an earlier widget of the same type. Defaults to a
    /// relayout without changing the object.
    fn update_render_object(&self, _render: &mut Self::RenderObject) -> RenderObjectUpdate {
        RenderObjectUpdate::Layout
    }
}

/// Flutter's `LeafRenderObjectWidget`: a render object without children.
pub struct LeafRenderObjectWidget(RenderBoxCell);

impl LeafRenderObjectWidget {
    #[must_use]
    pub fn new(widget: impl RenderObjectWidget) -> Self {
        Self(RenderBoxCell::new(widget))
    }
}

impl From<LeafRenderObjectWidget> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: LeafRenderObjectWidget) -> Self {
        value.0.into_widget(Vec::new())
    }
}

/// Flutter's `SingleChildRenderObjectWidget`: a render object with an
/// optional child at index 0.
pub struct SingleChildRenderObjectWidget {
    cell: RenderBoxCell,
    child: Option<Widget>,
}

impl SingleChildRenderObjectWidget {
    #[must_use]
    pub fn new(widget: impl RenderObjectWidget, child: Option<Widget>) -> Self {
        Self {
            cell: RenderBoxCell::new(widget),
            child,
        }
    }
}

impl From<SingleChildRenderObjectWidget> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SingleChildRenderObjectWidget) -> Self {
        value.cell.into_widget(value.child.into_iter().collect())
    }
}

/// Flutter's `MultiChildRenderObjectWidget`: a render object with an
/// ordered child list.
pub struct MultiChildRenderObjectWidget {
    cell: RenderBoxCell,
    children: Vec<Widget>,
}

impl MultiChildRenderObjectWidget {
    #[must_use]
    pub fn new(
        widget: impl RenderObjectWidget,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self {
            cell: RenderBoxCell::new(widget),
            children: children.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<MultiChildRenderObjectWidget> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: MultiChildRenderObjectWidget) -> Self {
        value.cell.into_widget(value.children)
    }
}

/// A render box asked a child that does not exist or laid one out twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RenderBoxChildError {
    #[error("the render box has no child at index {0}")]
    OutOfRange(usize),
    #[error("the render box laid out child {0} more than once")]
    AlreadyLaidOut(usize),
}

/// The tree side of a dry query: measurements that never lay out.
pub(crate) trait DryChildHost {
    fn child_count(&self) -> usize;
    fn dry_layout(&self, index: usize, constraints: Constraints) -> Option<Size>;
    fn dry_baseline(
        &self,
        index: usize,
        constraints: Constraints,
        baseline: TextBaseline,
    ) -> Option<Option<f32>>;
    fn intrinsic(&self, index: usize, dimension: IntrinsicDimension, extent: f32) -> Option<f32>;
}

/// The tree side of a real layout.
pub(crate) trait LayoutChildHost: DryChildHost {
    fn layout(&mut self, index: usize, constraints: Constraints) -> Size;
    fn baseline(&self, index: usize, baseline: TextBaseline) -> Option<f32>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IntrinsicDimension {
    MinWidth,
    MaxWidth,
    MinHeight,
    MaxHeight,
}

/// The children of a render box during a dry query: Flutter's
/// `getDryLayout`, `getDryBaseline` and intrinsic getters on each child.
///
/// A child that cannot answer makes the whole query unavailable; the
/// getter then returns a zero placeholder that the framework discards.
pub struct RenderBoxDryChildren<'a> {
    host: &'a dyn DryChildHost,
    unavailable: &'a Cell<bool>,
}

impl RenderBoxDryChildren<'_> {
    pub(crate) fn run<T>(
        host: &dyn DryChildHost,
        query: impl FnOnce(&RenderBoxDryChildren<'_>) -> T,
    ) -> Option<T> {
        let unavailable = Cell::new(false);
        let value = query(&RenderBoxDryChildren {
            host,
            unavailable: &unavailable,
        });
        (!unavailable.get()).then_some(value)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.host.child_count()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn checked<T>(&self, index: usize, value: Option<T>, fallback: T) -> T {
        if index >= self.len() {
            self.unavailable.set(true);
            return fallback;
        }
        value.unwrap_or_else(|| {
            self.unavailable.set(true);
            fallback
        })
    }

    /// Flutter's `child.getDryLayout(constraints)`.
    #[must_use]
    pub fn dry_layout(&self, index: usize, constraints: Constraints) -> Size {
        let size = (index < self.len())
            .then(|| self.host.dry_layout(index, constraints))
            .flatten();
        self.checked(index, size, Size::ZERO)
    }

    /// Flutter's `child.getDryBaseline(constraints, baseline)`.
    #[must_use]
    pub fn dry_baseline(
        &self,
        index: usize,
        constraints: Constraints,
        baseline: TextBaseline,
    ) -> Option<f32> {
        let value = (index < self.len())
            .then(|| self.host.dry_baseline(index, constraints, baseline))
            .flatten();
        self.checked(index, value, None)
    }

    fn intrinsic(&self, index: usize, dimension: IntrinsicDimension, extent: f32) -> f32 {
        let value = (index < self.len())
            .then(|| self.host.intrinsic(index, dimension, extent))
            .flatten();
        self.checked(index, value, 0.)
    }

    /// Flutter's `child.getMinIntrinsicWidth(height)`.
    #[must_use]
    pub fn min_intrinsic_width(&self, index: usize, height: f32) -> f32 {
        self.intrinsic(index, IntrinsicDimension::MinWidth, height)
    }

    /// Flutter's `child.getMaxIntrinsicWidth(height)`.
    #[must_use]
    pub fn max_intrinsic_width(&self, index: usize, height: f32) -> f32 {
        self.intrinsic(index, IntrinsicDimension::MaxWidth, height)
    }

    /// Flutter's `child.getMinIntrinsicHeight(width)`.
    #[must_use]
    pub fn min_intrinsic_height(&self, index: usize, width: f32) -> f32 {
        self.intrinsic(index, IntrinsicDimension::MinHeight, width)
    }

    /// Flutter's `child.getMaxIntrinsicHeight(width)`.
    #[must_use]
    pub fn max_intrinsic_height(&self, index: usize, width: f32) -> f32 {
        self.intrinsic(index, IntrinsicDimension::MaxHeight, width)
    }
}

/// Actual inputs consumed by a layout, stored on the incoming child edge.
/// Returning a raw Size necessarily records *both* axes, even if discarded.
#[derive(Default, Clone, Copy)]
pub(crate) struct ChildReads(u8);
impl ChildReads {
    pub(crate) const WIDTH: Self = Self(1);
    pub(crate) const HEIGHT: Self = Self(2);
    pub(crate) const SIZE: Self = Self(3);
    pub(crate) const BASELINES: Self = Self(12);
    pub(crate) const ALL: Self = Self(15);

    pub(crate) fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    fn record(self, reads: &Cell<Self>) {
        reads.set(reads.get().with(self));
    }

    fn baseline(baseline: TextBaseline) -> Self {
        match baseline {
            TextBaseline::Alphabetic => Self(4),
            TextBaseline::Ideographic => Self(8),
        }
    }

    pub(crate) fn changed(
        self,
        before: (Size, (Option<f32>, Option<f32>)),
        after: (Size, (Option<f32>, Option<f32>)),
    ) -> bool {
        let (a, (alpha, ideo)) = before;
        let (b, (new_alpha, new_ideo)) = after;
        (self.0 & 1 != 0 && a.width.to_bits() != b.width.to_bits())
            || (self.0 & 2 != 0 && a.height.to_bits() != b.height.to_bits())
            || (self.0 & 4 != 0 && alpha.map(f32::to_bits) != new_alpha.map(f32::to_bits))
            || (self.0 & 8 != 0 && ideo.map(f32::to_bits) != new_ideo.map(f32::to_bits))
    }
}

/// The children of a render box during `perform_layout`: Flutter's
/// `child.layout`, `child.size` and `BoxParentData.offset`.
pub struct RenderBoxChildren<'a> {
    host: &'a mut dyn LayoutChildHost,
    sizes: &'a mut [Option<Size>],
    reads: &'a [Cell<ChildReads>],
    offsets: &'a mut [Offset],
}

impl<'a> RenderBoxChildren<'a> {
    pub(crate) fn new(
        host: &'a mut dyn LayoutChildHost,
        sizes: &'a mut [Option<Size>],
        reads: &'a [Cell<ChildReads>],
        offsets: &'a mut [Offset],
    ) -> Self {
        Self {
            host,
            reads,
            sizes,
            offsets,
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.sizes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sizes.is_empty()
    }

    /// Lays out the child at `index` and returns its size. Returning a
    /// `Size` records both axes; use [`Self::layout_child_only`] to read
    /// just one axis or neither.
    ///
    /// # Panics
    ///
    /// Panics when there is no such child or it was already laid out in
    /// this pass, where Flutter asserts. Use [`Self::try_layout_child`] to
    /// handle either case.
    pub fn layout_child(&mut self, index: usize, constraints: Constraints) -> Size {
        self.try_layout_child(index, constraints)
            .expect("render box child layout; use try_layout_child to handle errors")
    }

    /// Lays out the child at `index` and returns its size. Returning a
    /// `Size` records both axes; use [`Self::layout_child_only`] to read
    /// just one axis or neither.
    ///
    /// # Errors
    ///
    /// Returns [`RenderBoxChildError`] when there is no such child or it was
    /// already laid out in this pass.
    pub fn try_layout_child(
        &mut self,
        index: usize,
        constraints: Constraints,
    ) -> Result<Size, RenderBoxChildError> {
        self.layout_child_only(index, constraints)?;
        Ok(self.child_size(index).expect("child just laid out"))
    }

    /// Lays out a child without depending on its size. Use this for a
    /// fixed placement, or read only what placement/sizing actually needs
    /// via [`Self::child_width`], [`Self::child_height`] or
    /// [`Self::child_baseline`]. A new constraint or direct invalidation
    /// still runs the parent. Reads are collected afresh on each layout.
    /// If layout also depends on external state, invalidate the parent
    /// explicitly when that state changes.
    ///
    /// # Errors
    /// Returns an error for a missing or already laid-out child.
    pub fn layout_child_only(
        &mut self,
        index: usize,
        constraints: Constraints,
    ) -> Result<(), RenderBoxChildError> {
        let slot = self
            .sizes
            .get(index)
            .ok_or(RenderBoxChildError::OutOfRange(index))?;
        if slot.is_some() {
            return Err(RenderBoxChildError::AlreadyLaidOut(index));
        }
        let size = self.host.layout(index, constraints);
        self.sizes[index] = Some(size);
        Ok(())
    }

    /// The size from this pass's layout of the child, if it was laid out.
    #[must_use]
    pub fn child_size(&self, index: usize) -> Option<Size> {
        let size = self.sizes.get(index).copied().flatten()?;
        ChildReads::SIZE.record(&self.reads[index]);
        Some(size)
    }

    /// Reads just this child's width, if laid out.
    #[must_use]
    pub fn child_width(&self, index: usize) -> Option<f32> {
        let size = self.sizes.get(index).copied().flatten()?;
        ChildReads::WIDTH.record(&self.reads[index]);
        Some(size.width)
    }

    /// Reads just this child's height, if laid out.
    #[must_use]
    pub fn child_height(&self, index: usize) -> Option<f32> {
        let size = self.sizes.get(index).copied().flatten()?;
        ChildReads::HEIGHT.record(&self.reads[index]);
        Some(size.height)
    }

    /// Places the child at `index`; children start at the origin. Returns
    /// false when there is no such child.
    pub fn position_child(&mut self, index: usize, offset: Offset) -> bool {
        let Some(slot) = self.offsets.get_mut(index) else {
            return false;
        };
        *slot = offset;
        true
    }

    /// Flutter's `child.getDistanceToActualBaseline` for a child laid out
    /// in this pass, in the child's coordinates.
    #[must_use]
    pub fn child_baseline(&self, index: usize, baseline: TextBaseline) -> Option<f32> {
        self.sizes.get(index).copied().flatten()?;
        ChildReads::baseline(baseline).record(&self.reads[index]);
        self.host.baseline(index, baseline)
    }

    /// Dry queries on the children, available during layout too.
    pub fn dry<T>(&self, query: impl FnOnce(&RenderBoxDryChildren<'_>) -> T) -> Option<T> {
        RenderBoxDryChildren::run(&*self.host, query)
    }
}

/// The laid-out children of a render box, for its actual baseline.
pub struct RenderBoxLayout<'a> {
    size: Size,
    sizes: &'a [Size],
    reads: &'a [Cell<ChildReads>],
    offsets: &'a [Offset],
    baseline: &'a dyn Fn(usize, TextBaseline) -> Option<f32>,
}

impl<'a> RenderBoxLayout<'a> {
    pub(crate) fn new(
        size: Size,
        sizes: &'a [Size],
        reads: &'a [Cell<ChildReads>],
        offsets: &'a [Offset],
        baseline: &'a dyn Fn(usize, TextBaseline) -> Option<f32>,
    ) -> Self {
        Self {
            size,
            reads,
            sizes,
            offsets,
            baseline,
        }
    }

    /// This box's size from the latest layout.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.sizes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sizes.is_empty()
    }

    #[must_use]
    pub fn child_size(&self, index: usize) -> Option<Size> {
        let size = self.sizes.get(index).copied()?;
        ChildReads::SIZE.record(&self.reads[index]);
        Some(size)
    }

    /// Reads just this child's width, if laid out.
    #[must_use]
    pub fn child_width(&self, index: usize) -> Option<f32> {
        let size = self.sizes.get(index).copied()?;
        ChildReads::WIDTH.record(&self.reads[index]);
        Some(size.width)
    }

    /// Reads just this child's height, if laid out.
    #[must_use]
    pub fn child_height(&self, index: usize) -> Option<f32> {
        let size = self.sizes.get(index).copied()?;
        ChildReads::HEIGHT.record(&self.reads[index]);
        Some(size.height)
    }

    #[must_use]
    pub fn child_offset(&self, index: usize) -> Option<Offset> {
        self.offsets.get(index).copied()
    }

    /// The child's actual baseline in the child's coordinates.
    #[must_use]
    pub fn child_baseline(&self, index: usize, baseline: TextBaseline) -> Option<f32> {
        if index >= self.sizes.len() {
            return None;
        }
        ChildReads::baseline(baseline).record(&self.reads[index]);
        (self.baseline)(index, baseline)
    }

    /// Flutter's `defaultComputeDistanceToFirstActualBaseline`: the first
    /// child's baseline that exists, shifted into this box.
    #[must_use]
    pub fn first_child_baseline(&self, baseline: TextBaseline) -> Option<f32> {
        (0..self.len()).find_map(|index| {
            self.child_baseline(index, baseline)
                .map(|value| value + self.offsets[index].y)
        })
    }

    /// Flutter's `defaultComputeDistanceToHighestActualBaseline`.
    #[must_use]
    pub fn highest_child_baseline(&self, baseline: TextBaseline) -> Option<f32> {
        (0..self.len())
            .filter_map(|index| {
                self.child_baseline(index, baseline)
                    .map(|value| value + self.offsets[index].y)
            })
            .reduce(f32::min)
    }
}

trait ErasedRenderObjectWidget {
    fn create(&self) -> Box<dyn RenderBox>;
    fn update(&self, render: &mut dyn RenderBox) -> Option<RenderObjectUpdate>;
    fn render_type(&self) -> TypeId;
    fn render_name(&self) -> &'static str;
}

struct Configuration<W>(W);

impl<W: RenderObjectWidget> ErasedRenderObjectWidget for Configuration<W> {
    fn create(&self) -> Box<dyn RenderBox> {
        Box::new(self.0.create_render_object())
    }

    fn update(&self, render: &mut dyn RenderBox) -> Option<RenderObjectUpdate> {
        let render: &mut dyn Any = render;
        render
            .downcast_mut::<W::RenderObject>()
            .map(|render| self.0.update_render_object(render))
    }

    fn render_type(&self) -> TypeId {
        TypeId::of::<W::RenderObject>()
    }

    fn render_name(&self) -> &'static str {
        let name = type_name::<W::RenderObject>();
        let name = name.split('<').next().unwrap_or(name);
        name.rsplit("::").next().unwrap_or(name)
    }
}

/// A render-object widget's configuration and the retained render box it
/// shares with every later configuration of the same element.
#[derive(Clone)]
#[doc(hidden)]
pub struct RenderBoxCell {
    config: Rc<dyn ErasedRenderObjectWidget>,
    render: Rc<RefCell<Option<Box<dyn RenderBox>>>>,
}

impl RenderBoxCell {
    fn new(widget: impl RenderObjectWidget) -> Self {
        Self {
            config: Rc::new(Configuration(widget)),
            render: Rc::default(),
        }
    }

    fn into_widget(self, children: Vec<Widget>) -> Widget {
        Widget::from_kind(WidgetKind::CustomLayout {
            delegate: CustomLayoutDelegate::RenderBox(self),
            children,
        })
    }

    /// The render object's type name, for diagnostics.
    pub(crate) fn type_name(&self) -> &'static str {
        self.config.render_name()
    }

    /// Moves the retained render box of `old` into this configuration and
    /// applies it, Flutter's `updateRenderObject`.
    pub(crate) fn adopt(&self, old: &Self) -> Invalidation {
        let relayout = Invalidation::LAYOUT
            | Invalidation::PAINT
            | Invalidation::SEMANTICS
            | Invalidation::HIT_TEST;
        if Rc::ptr_eq(&self.render, &old.render) {
            return Invalidation::NONE;
        }
        let Some(mut render) = old.render.borrow_mut().take() else {
            return relayout;
        };
        if self.config.render_type() != old.config.render_type() {
            return relayout;
        }
        let update = self.config.update(&mut *render);
        *self.render.borrow_mut() = Some(render);
        match update {
            Some(RenderObjectUpdate::None) => Invalidation::NONE,
            Some(RenderObjectUpdate::Paint) => Invalidation::PAINT,
            Some(RenderObjectUpdate::Layout) | None => relayout,
        }
    }

    fn ensure(&self) -> bool {
        let Ok(mut render) = self.render.try_borrow_mut() else {
            return false;
        };
        if render.is_none() {
            *render = Some(self.config.create());
        }
        true
    }

    /// Reads the render box, creating it on first use. `None` while the
    /// box is already being mutated by its own layout.
    pub(crate) fn read<T>(&self, query: impl FnOnce(&dyn RenderBox) -> T) -> Option<T> {
        if !self.ensure() {
            return None;
        }
        let render = self.render.try_borrow().ok()?;
        render.as_deref().map(query)
    }

    /// Mutates the render box, creating it on first use.
    pub(crate) fn write<T>(&self, update: impl FnOnce(&mut dyn RenderBox) -> T) -> Option<T> {
        if !self.ensure() {
            return None;
        }
        let mut render = self.render.try_borrow_mut().ok()?;
        render.as_deref_mut().map(update)
    }
}

impl PartialEq for RenderBoxCell {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.config, &other.config) && Rc::ptr_eq(&self.render, &other.render)
    }
}

impl fmt::Debug for RenderBoxCell {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.type_name())
    }
}
