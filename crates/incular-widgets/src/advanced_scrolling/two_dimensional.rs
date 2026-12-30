//! Independent two-axis scrolling and viewport layout.
//!
//! Flutter's two-dimensional viewport has two positions, two viewport
//! dimensions, and a child vicinity `(xIndex, yIndex)`. This implementation
//! preserves those independent axes instead of lowering a grid to a single
//! sliver: row and column extent indexes virtualize separately, cache windows
//! are rectangular, each child receives a two-axis constraint, and hit tests
//! use the same physical offsets as painting.

use incular_core::compact_sort::CompactSort as _;
use std::{
    any::Any,
    collections::{BTreeMap, btree_map::Entry},
    ops::Range,
    rc::Rc,
};

use crate::scrolling::PrimaryScrollSelection;
use incular_config::{Axis, AxisDirection, Clip, Constraints};
use incular_core::{DragStartBehavior, Offset, Rect, RestorationKey, RestorationScope, Size};
use incular_scroll::{
    MeasuredExtentIndex, MetricAttachment, MetricWriteError, ScrollController, ScrollDelta,
    ScrollPhysics, SliverConstraints, ViewportMetricsUpdate,
};

/// Why a two-dimensional scroll configuration value was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TwoDimensionalConfigError {
    /// The horizontal direction was not `Left` or `Right`.
    HorizontalNotHorizontal,
    /// The vertical direction was not `Up` or `Down`.
    VerticalNotVertical,
    /// A row or column estimate was not finite and positive.
    InvalidEstimate,
    /// A cache extent was not finite and non-negative.
    InvalidCacheExtent,
    /// The inclusive horizontal maximum was below -1.
    InvalidMaxXIndex,
    /// The inclusive vertical maximum was below -1.
    InvalidMaxYIndex,
    /// An explicit row or column extent was not finite and positive.
    InvalidExtent,
}

impl std::fmt::Display for TwoDimensionalConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::HorizontalNotHorizontal => "horizontal axis direction must be left or right",
            Self::VerticalNotVertical => "vertical axis direction must be up or down",
            Self::InvalidEstimate => "row and column estimates must be finite and positive",
            Self::InvalidCacheExtent => "cache extent must be finite and non-negative",
            Self::InvalidMaxXIndex => "max x index must be at least -1",
            Self::InvalidMaxYIndex => "max y index must be at least -1",
            Self::InvalidExtent => "row and column extents must be finite and positive",
        })
    }
}

fn count_from_max_index(
    index: isize,
    error: TwoDimensionalConfigError,
) -> Result<usize, TwoDimensionalConfigError> {
    match index {
        -1 => Ok(0),
        0.. => Ok(index as usize + 1),
        _ => Err(error),
    }
}

impl std::error::Error for TwoDimensionalConfigError {}

fn check_axis_directions(
    horizontal: AxisDirection,
    vertical: AxisDirection,
) -> Result<(), TwoDimensionalConfigError> {
    if horizontal.axis() != Axis::Horizontal {
        return Err(TwoDimensionalConfigError::HorizontalNotHorizontal);
    }
    if vertical.axis() != Axis::Vertical {
        return Err(TwoDimensionalConfigError::VerticalNotVertical);
    }
    Ok(())
}

/// The child identity used by a two-dimensional viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChildVicinity {
    /// Column index.
    pub x_index: usize,
    /// Row index.
    pub y_index: usize,
}

/// A signed coordinate pair cannot identify a two-dimensional child.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("child vicinity indices must be nonnegative: ({x_index}, {y_index})")]
pub struct InvalidChildVicinity {
    pub x_index: isize,
    pub y_index: isize,
}

impl TryFrom<(isize, isize)> for ChildVicinity {
    type Error = InvalidChildVicinity;

    fn try_from((x_index, y_index): (isize, isize)) -> Result<Self, Self::Error> {
        if x_index < 0 || y_index < 0 {
            return Err(InvalidChildVicinity { x_index, y_index });
        }
        Ok(Self::new(x_index as usize, y_index as usize))
    }
}

impl ChildVicinity {
    /// Creates a child vicinity.
    #[must_use]
    pub const fn new(x_index: usize, y_index: usize) -> Self {
        Self { x_index, y_index }
    }

    /// Returns the signed difference on the first unequal axis, comparing
    /// columns before rows. Equal vicinities return zero.
    #[must_use]
    pub const fn compare_to(self, other: Self) -> i128 {
        if self.x_index == other.x_index {
            self.y_index as i128 - other.y_index as i128
        } else {
            self.x_index as i128 - other.x_index as i128
        }
    }
}

impl std::fmt::Display for ChildVicinity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "(xIndex: {}, yIndex: {})", self.x_index, self.y_index)
    }
}

/// A lazy two-dimensional child source.
pub struct TwoDimensionalChildDelegate<T> {
    row_count: usize,
    column_count: usize,
    builder: Rc<dyn Fn(ChildVicinity) -> Option<T>>,
    eager_rows: Option<Rc<Vec<Vec<T>>>>,
    add_repaint_boundaries: bool,
    add_automatic_keep_alives: bool,
}

impl<T> Clone for TwoDimensionalChildDelegate<T> {
    fn clone(&self) -> Self {
        Self {
            row_count: self.row_count,
            column_count: self.column_count,
            builder: self.builder.clone(),
            eager_rows: self.eager_rows.clone(),
            add_repaint_boundaries: self.add_repaint_boundaries,
            add_automatic_keep_alives: self.add_automatic_keep_alives,
        }
    }
}

impl<T> TwoDimensionalChildDelegate<T> {
    /// Creates a finite delegate.
    #[must_use]
    pub fn new(
        row_count: usize,
        column_count: usize,
        builder: impl Fn(ChildVicinity) -> Option<T> + 'static,
    ) -> Self {
        Self::from_source(
            row_count,
            column_count,
            builder,
            "TwoDimensionalChildBuilderDelegate",
        )
    }

    fn from_source(
        row_count: usize,
        column_count: usize,
        builder: impl Fn(ChildVicinity) -> Option<T> + 'static,
        _allocation_class: &'static str,
    ) -> Self {
        #[cfg(debug_assertions)]
        let builder = {
            let lifetime = incular_core::memory::allocations::ObjectLifetime::new(
                "widgets",
                _allocation_class,
            );
            // Keep the identity on the existing shared source, so cloning a
            // descriptor does not allocate or independently dispose it.
            move |vicinity| {
                let _lifetime = &lifetime;
                builder(vicinity)
            }
        };
        Self {
            row_count,
            column_count,
            builder: Rc::new(builder),
            eager_rows: None,
            add_repaint_boundaries: true,
            add_automatic_keep_alives: true,
        }
    }

    /// Creates a finite delegate from inclusive horizontal and vertical
    /// maxima. An axis with maximum -1 contains no children.
    pub fn try_from_max_indices(
        max_x_index: isize,
        max_y_index: isize,
        builder: impl Fn(ChildVicinity) -> Option<T> + 'static,
    ) -> Result<Self, TwoDimensionalConfigError> {
        let column_count =
            count_from_max_index(max_x_index, TwoDimensionalConfigError::InvalidMaxXIndex)?;
        let row_count =
            count_from_max_index(max_y_index, TwoDimensionalConfigError::InvalidMaxYIndex)?;
        Ok(Self::new(row_count, column_count, builder))
    }

    /// Changes this descriptor's finite horizontal bound. A rejected maximum
    /// leaves the descriptor unchanged. Republish it to update a mounted view.
    pub fn set_max_x_index(&mut self, index: isize) -> Result<(), TwoDimensionalConfigError> {
        self.column_count =
            count_from_max_index(index, TwoDimensionalConfigError::InvalidMaxXIndex)?;
        Ok(())
    }

    /// Changes this descriptor's finite vertical bound.
    pub fn set_max_y_index(&mut self, index: isize) -> Result<(), TwoDimensionalConfigError> {
        self.row_count = count_from_max_index(index, TwoDimensionalConfigError::InvalidMaxYIndex)?;
        Ok(())
    }

    /// Creates a delegate from a rectangular eager matrix.
    #[must_use]
    pub fn from_rows(rows: Vec<Vec<T>>) -> Self
    where
        T: Clone + 'static,
    {
        Self::from_shared_rows(Rc::new(rows))
    }

    /// Creates an eager delegate for an existing immutable matrix.
    /// Distinct descriptors over the same matrix can retain their cells.
    #[must_use]
    pub fn from_shared_rows(rows: Rc<Vec<Vec<T>>>) -> Self
    where
        T: Clone + 'static,
    {
        let row_count = rows.len();
        let column_count = rows.iter().map(Vec::len).max().unwrap_or(0);
        let cells = rows.clone();
        let mut delegate = Self::from_source(
            row_count,
            column_count,
            move |vicinity| {
                cells
                    .get(vicinity.y_index)
                    .and_then(|row| row.get(vicinity.x_index))
                    .cloned()
            },
            "TwoDimensionalChildListDelegate",
        );
        delegate.eager_rows = Some(rows);
        delegate
    }

    /// Reports whether replacing the old delegate's source invalidates its
    /// children. Lazy builders may always produce different output; eager
    /// delegates compare the identity of the original immutable matrix.
    #[must_use]
    pub fn should_rebuild(&self, old: &Self) -> bool {
        match (&self.eager_rows, &old.eager_rows) {
            (Some(rows), Some(previous)) => !Rc::ptr_eq(rows, previous),
            _ => true,
        }
    }

    fn source_replacement_invalidates(&self, previous: &Self) -> bool {
        // Like Flutter, replacing a descriptor with itself is not a
        // delegate update even if the direct builder hook returns true.
        !Rc::ptr_eq(&self.builder, &previous.builder) && self.should_rebuild(previous)
    }

    /// Controls whether each mounted widget child owns a repaint boundary.
    ///
    /// Enabled by default for both builder and eager list delegates. A
    /// renderer-neutral viewport layout continues to return the source values.
    #[must_use]
    pub fn add_repaint_boundaries(mut self, enabled: bool) -> Self {
        self.add_repaint_boundaries = enabled;
        self
    }

    pub(crate) const fn adds_repaint_boundaries(&self) -> bool {
        self.add_repaint_boundaries
    }

    /// Allows mounted cells to request that their state survive scrolling
    /// outside the cache window. Enabled by default for both delegate types.
    #[must_use]
    pub fn add_automatic_keep_alives(mut self, enabled: bool) -> Self {
        self.add_automatic_keep_alives = enabled;
        self
    }

    /// Returns the finite row count.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.row_count
    }

    /// Returns the finite column count.
    #[must_use]
    pub fn column_count(&self) -> usize {
        self.column_count
    }

    /// Requests the source child without running the builder outside either bound.
    #[must_use]
    pub fn build(&self, vicinity: ChildVicinity) -> Option<T> {
        if vicinity.y_index >= self.row_count || vicinity.x_index >= self.column_count {
            return None;
        }
        (self.builder)(vicinity)
    }
}

/// How a two-axis cache extent is interpreted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheExtentStyle {
    /// Cache this many physical pixels on each side of each axis.
    #[default]
    Pixels,
    /// Cache this many viewport dimensions on each side of each axis.
    Viewport,
}

/// How a diagonal gesture is distributed between the two positions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiagonalDragBehavior {
    /// Lock to the dominant axis (main-axis wins ties).
    #[default]
    None,
    /// Apply both components independently.
    Free,
    /// Give the dominant component full weight and attenuate the minor one.
    /// Incular's stateless attenuation; it matches neither Flutter weighted
    /// mode, which lock an axis instead (see [`Self::WeightedEvent`]).
    Weighted,
    /// Flutter `DiagonalDragBehavior.weightedEvent`: until one axis leads the
    /// other by the touch slop since the drag started, both axes scroll;
    /// then that axis alone scrolls until the drag ends. Driven by
    /// [`TwoDimensionalScrollable::start_drag`] and
    /// [`TwoDimensionalScrollable::drag_update`].
    WeightedEvent,
    /// Flutter `DiagonalDragBehavior.weightedContinuous`: every update in
    /// which one axis leads the other by the touch slop scrolls that axis
    /// alone; other updates scroll both.
    WeightedContinuous,
}

/// Flutter `_VerticalOuterDimensionState`'s `lockedAxis` and
/// `lastDragOffset`, reset when a drag ends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct DragLock {
    locked_axis: Option<Axis>,
    last_offset: Option<Offset>,
}

/// Result of applying a two-dimensional logical delta.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TwoDimensionalScrollDelta {
    /// Horizontal physics result.
    pub horizontal: ScrollDelta,
    /// Vertical physics result.
    pub vertical: ScrollDelta,
    /// Unconsumed logical components.
    pub unconsumed: Offset,
}

/// The two independent scroll positions and gesture policy.
#[derive(Clone, Debug)]
pub struct TwoDimensionalScrollable {
    horizontal_controller: ScrollController,
    vertical_controller: ScrollController,
    horizontal_physics: ScrollPhysics,
    vertical_physics: ScrollPhysics,
    physics_is_explicit: [bool; 2],
    horizontal_axis_direction: AxisDirection,
    vertical_axis_direction: AxisDirection,
    diagonal_drag_behavior: DiagonalDragBehavior,
    drag_start_behavior: DragStartBehavior,
    hit_test_behavior: crate::HitTestBehavior,
    exclude_from_semantics: bool,
    main_axis: Axis,
    drag_lock: std::cell::Cell<DragLock>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TwoDimensionalScrollOptions {
    directions: (AxisDirection, AxisDirection),
    diagonal: DiagonalDragBehavior,
    drag_start: DragStartBehavior,
}

/// The live scroll positions and gesture settings of a mounted grid.
pub struct TwoDimensionalScrollableState {
    controllers: std::cell::RefCell<[ScrollController; 2]>,
    options: std::cell::Cell<TwoDimensionalScrollOptions>,
    changed: incular_core::reactivity::DependencySource,
}

impl TwoDimensionalScrollableState {
    pub(crate) fn new(
        horizontal: &ScrollController,
        vertical: &ScrollController,
        options: TwoDimensionalScrollOptions,
    ) -> Self {
        Self {
            controllers: std::cell::RefCell::new([horizontal.clone(), vertical.clone()]),
            options: std::cell::Cell::new(options),
            changed: Default::default(),
        }
    }

    pub(crate) fn sync(
        &self,
        horizontal: &ScrollController,
        vertical: &ScrollController,
        options: TwoDimensionalScrollOptions,
    ) {
        let controllers_changed = {
            let mut controllers = self.controllers.borrow_mut();
            let changed = &controllers[0] != horizontal || &controllers[1] != vertical;
            if changed {
                *controllers = [horizontal.clone(), vertical.clone()];
            }
            changed
        };
        let options_changed = self.options.replace(options) != options;
        if controllers_changed || options_changed {
            self.changed.notify();
        }
    }

    /// Physical directions used by the horizontal and vertical positions.
    #[must_use]
    pub fn axis_directions(&self) -> (AxisDirection, AxisDirection) {
        self.changed.track();
        self.options.get().directions
    }

    /// How the mounted view distributes diagonal gesture deltas.
    #[must_use]
    pub fn diagonal_drag_behavior(&self) -> DiagonalDragBehavior {
        self.changed.track();
        self.options.get().diagonal
    }

    /// Whether the first drag starts at the down or recognition point.
    #[must_use]
    pub fn drag_start_behavior(&self) -> DragStartBehavior {
        self.changed.track();
        self.options.get().drag_start
    }

    /// The currently attached position on the requested axis.
    #[must_use]
    pub fn controller(&self, axis: Axis) -> ScrollController {
        self.changed.track();
        self.controllers.borrow()[usize::from(axis == Axis::Vertical)].clone()
    }

    /// The mounted horizontal position.
    #[must_use]
    pub fn horizontal_controller(&self) -> ScrollController {
        self.controller(Axis::Horizontal)
    }

    /// The mounted vertical position.
    #[must_use]
    pub fn vertical_controller(&self) -> ScrollController {
        self.controller(Axis::Vertical)
    }
}

impl TwoDimensionalScrollable {
    /// Resolves the nearest mounted two-dimensional scroll view, if present.
    #[must_use]
    pub fn maybe_of(
        context: &crate::BuildContext<'_>,
    ) -> Option<Rc<TwoDimensionalScrollableState>> {
        let state = context.depend_on_shared::<TwoDimensionalScrollableState>()?;
        state.changed.track();
        Some(state)
    }

    /// Resolves the nearest mounted two-dimensional scroll view.
    ///
    /// # Panics
    /// Panics if the context has no such ancestor. Use [Self::maybe_of]
    /// when a missing scope is expected.
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> Rc<TwoDimensionalScrollableState> {
        Self::maybe_of(context)
            .expect("TwoDimensionalScrollable::of requires an ancestor TwoDimensionalScrollable")
    }

    /// Creates a two-axis scrollable from independent controllers.
    /// Construction touches no shared controller state — axis context
    /// publishes with geometry at layout, so building a model over an
    /// occupied controller changes nothing.
    #[must_use]
    pub fn new(
        horizontal_controller: ScrollController,
        vertical_controller: ScrollController,
    ) -> Self {
        Self {
            horizontal_controller,
            vertical_controller,
            horizontal_physics: ScrollPhysics::clamping(),
            vertical_physics: ScrollPhysics::clamping(),
            physics_is_explicit: [false; 2],
            horizontal_axis_direction: AxisDirection::Right,
            vertical_axis_direction: AxisDirection::Down,
            diagonal_drag_behavior: DiagonalDragBehavior::None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::HitTestBehavior::Opaque,
            exclude_from_semantics: false,
            main_axis: Axis::Vertical,
            drag_lock: std::cell::Cell::new(DragLock::default()),
        }
    }

    /// Creates a scrollable with two fresh controllers.
    #[must_use]
    pub fn with_new_controllers() -> Self {
        Self::new(ScrollController::new(), ScrollController::new())
    }

    /// Returns the horizontal controller.
    #[must_use]
    pub fn horizontal_controller(&self) -> ScrollController {
        self.horizontal_controller.clone()
    }

    /// Returns the vertical controller.
    #[must_use]
    pub fn vertical_controller(&self) -> ScrollController {
        self.vertical_controller.clone()
    }

    /// Suppresses both positions' accessibility scroll actions without hiding
    /// content or disabling touch, keyboard, and programmatic scrolling.
    pub fn set_exclude_from_semantics(&mut self, exclude: bool) {
        self.exclude_from_semantics = exclude;
    }

    /// Configures physics independently for each axis.
    pub fn set_physics(&mut self, horizontal: ScrollPhysics, vertical: ScrollPhysics) {
        self.horizontal_physics = horizontal;
        self.vertical_physics = vertical;
        self.physics_is_explicit = [true; 2];
    }

    /// Overrides only the given axis. Pass `None` to use its inherited
    /// policy when mounted, or the clamping default when used independently.
    pub fn set_axis_physics(&mut self, axis: Axis, physics: Option<ScrollPhysics>) {
        let (current, explicit) = match axis {
            Axis::Horizontal => (
                &mut self.horizontal_physics,
                &mut self.physics_is_explicit[0],
            ),
            Axis::Vertical => (&mut self.vertical_physics, &mut self.physics_is_explicit[1]),
        };
        *current = physics.unwrap_or_else(ScrollPhysics::clamping);
        *explicit = physics.is_some();
    }

    /// Configures physical directions as local configuration. Shared
    /// controller state is untouched — directions publish with geometry
    /// at layout — so configuring a model over an owned controller never
    /// alters the owner's notifications.
    ///
    /// # Panics
    ///
    /// Panics unless `horizontal` is a horizontal direction and `vertical`
    /// a vertical one. Use [`Self::try_set_axis_directions`] to handle
    /// invalid directions.
    pub fn set_axis_directions(&mut self, horizontal: AxisDirection, vertical: AxisDirection) {
        self.try_set_axis_directions(horizontal, vertical)
            .expect("axis directions must match their axes; use try_set_axis_directions");
    }

    /// Configures physical directions, or reports which one is on the wrong
    /// axis. Nothing is stored on error.
    ///
    /// # Errors
    ///
    /// Returns [`TwoDimensionalConfigError::HorizontalNotHorizontal`] or
    /// [`TwoDimensionalConfigError::VerticalNotVertical`].
    pub fn try_set_axis_directions(
        &mut self,
        horizontal: AxisDirection,
        vertical: AxisDirection,
    ) -> Result<(), TwoDimensionalConfigError> {
        check_axis_directions(horizontal, vertical)?;
        self.horizontal_axis_direction = horizontal;
        self.vertical_axis_direction = vertical;
        Ok(())
    }

    /// Sets the tie-breaking/main axis used by axis locking.
    pub fn set_main_axis(&mut self, main_axis: Axis) {
        self.main_axis = main_axis;
    }

    /// Sets diagonal gesture distribution.
    pub fn set_diagonal_drag_behavior(&mut self, behavior: DiagonalDragBehavior) {
        self.diagonal_drag_behavior = behavior;
    }

    /// Sets which hits this scroll surface passes to siblings behind it.
    pub fn set_hit_test_behavior(&mut self, behavior: crate::HitTestBehavior) {
        self.hit_test_behavior = behavior;
    }

    /// Returns the physical directions used by the two positions.
    #[must_use]
    pub fn axis_directions(&self) -> (AxisDirection, AxisDirection) {
        (self.horizontal_axis_direction, self.vertical_axis_direction)
    }

    /// Updates both controller ranges after a viewport layout pass.
    ///
    /// Paired publication through the Scroll owner: both authorities
    /// validate and both states commit before either axis dispatches, so
    /// a rejection leaves the pair exactly as it was — including the
    /// same-controller aliasing the pair operation refuses. Attached
    /// viewports publish through their leases instead (see the tree's
    /// two-dimensional preparation).
    pub fn update_extents(
        &self,
        horizontal_content: f32,
        horizontal_viewport: f32,
        vertical_content: f32,
        vertical_viewport: f32,
    ) -> Result<(), MetricWriteError> {
        ScrollController::update_extent_pair(
            &self.horizontal_controller,
            ViewportMetricsUpdate::with_axis(
                horizontal_content,
                horizontal_viewport,
                Axis::Horizontal,
                self.horizontal_axis_direction.is_reversed(),
                self.horizontal_physics,
            ),
            &self.vertical_controller,
            ViewportMetricsUpdate::with_axis(
                vertical_content,
                vertical_viewport,
                Axis::Vertical,
                self.vertical_axis_direction.is_reversed(),
                self.vertical_physics,
            ),
        )
    }

    /// Flutter `_handleDragStart`: begins a drag at `global_position`,
    /// clearing any axis lock of the previous drag.
    pub fn start_drag(&self, global_position: Offset) {
        let mut lock = DragLock {
            locked_axis: None,
            last_offset: Some(global_position),
        };
        if matches!(
            self.diagonal_drag_behavior,
            DiagonalDragBehavior::WeightedEvent | DiagonalDragBehavior::WeightedContinuous
        ) {
            lock.locked_axis = Self::evaluate_locked_axis(lock.last_offset, global_position);
        }
        self.drag_lock.set(lock);
    }

    /// Flutter `_handleDragUpdate`: applies one drag update of `delta`, the
    /// pointer now at `global_position`. The weighted modes split it by the
    /// axis lock (`weightedEvent` locks once per drag, `weightedContinuous`
    /// re-evaluates against the previous update); the other modes behave as
    /// [`Self::apply_delta`].
    #[must_use]
    pub fn drag_update(&self, delta: Offset, global_position: Offset) -> TwoDimensionalScrollDelta {
        let mut lock = self.drag_lock.get();
        match self.diagonal_drag_behavior {
            DiagonalDragBehavior::WeightedContinuous => {
                lock.locked_axis = Self::evaluate_locked_axis(lock.last_offset, global_position);
                lock.last_offset = Some(global_position);
            }
            DiagonalDragBehavior::WeightedEvent => {
                if lock.locked_axis.is_none() && lock.last_offset.is_some() {
                    lock.locked_axis =
                        Self::evaluate_locked_axis(lock.last_offset, global_position);
                }
            }
            _ => return self.apply_delta(delta),
        }
        self.drag_lock.set(lock);
        let delta = match lock.locked_axis {
            None => delta,
            Some(Axis::Horizontal) => Offset::new(delta.x, 0.0),
            Some(Axis::Vertical) => Offset::new(0.0, delta.y),
        };
        self.apply_delta(delta)
    }

    /// Flutter `_handleDragEnd` / `_handleDragCancel`: forgets the lock.
    pub fn end_drag(&self) {
        self.drag_lock.set(DragLock::default());
    }

    /// The axis the current drag is locked to, if any.
    #[must_use]
    pub fn locked_axis(&self) -> Option<Axis> {
        self.drag_lock.get().locked_axis
    }

    /// Flutter `_evaluateLockedAxis`: an axis wins when its distance from
    /// `last` exceeds the other's by at least `kTouchSlop`.
    pub(crate) fn evaluate_locked_axis(last: Option<Offset>, offset: Offset) -> Option<Axis> {
        let last = last?;
        let differential = (last.x - offset.x).abs() - (last.y - offset.y).abs();
        if differential.abs() >= incular_gestures::constants::TOUCH_SLOP {
            Some(if differential > 0.0 {
                Axis::Horizontal
            } else {
                Axis::Vertical
            })
        } else {
            None
        }
    }

    /// Applies a diagonal logical delta according to the configured behavior.
    /// The weighted Flutter modes need drag state and apply both components
    /// here; use [`Self::drag_update`] for them.
    #[must_use]
    pub fn apply_delta(&self, delta: Offset) -> TwoDimensionalScrollDelta {
        let directionally_adjusted = Offset::new(
            if self.horizontal_axis_direction.is_reversed() {
                -delta.x
            } else {
                delta.x
            },
            if self.vertical_axis_direction.is_reversed() {
                -delta.y
            } else {
                delta.y
            },
        );
        let (horizontal_delta, vertical_delta) = match self.diagonal_drag_behavior {
            DiagonalDragBehavior::Free
            | DiagonalDragBehavior::WeightedEvent
            | DiagonalDragBehavior::WeightedContinuous => {
                (directionally_adjusted.x, directionally_adjusted.y)
            }
            DiagonalDragBehavior::None => {
                let horizontal_dominant = directionally_adjusted.x.abs()
                    > directionally_adjusted.y.abs()
                    || (directionally_adjusted.x.abs() == directionally_adjusted.y.abs()
                        && self.main_axis == Axis::Horizontal);
                if horizontal_dominant {
                    (directionally_adjusted.x, 0.0)
                } else {
                    (0.0, directionally_adjusted.y)
                }
            }
            DiagonalDragBehavior::Weighted => {
                let horizontal = directionally_adjusted.x.abs();
                let vertical = directionally_adjusted.y.abs();
                let total = horizontal + vertical;
                if total <= f32::EPSILON {
                    (0.0, 0.0)
                } else {
                    let horizontal_weight = 0.5 + horizontal / total * 0.5;
                    let vertical_weight = 0.5 + vertical / total * 0.5;
                    (
                        directionally_adjusted.x * horizontal_weight,
                        directionally_adjusted.y * vertical_weight,
                    )
                }
            }
        };
        let horizontal = self
            .horizontal_controller
            .apply_physics(self.horizontal_physics, horizontal_delta);
        let vertical = self
            .vertical_controller
            .apply_physics(self.vertical_physics, vertical_delta);
        TwoDimensionalScrollDelta {
            horizontal,
            vertical,
            unconsumed: Offset::new(horizontal.unconsumed, vertical.unconsumed),
        }
    }
}

/// Child constraints for one cell of a two-dimensional viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoDimensionalConstraints {
    /// Minimum width.
    pub min_width: f32,
    /// Maximum width for this column.
    pub max_width: f32,
    /// Minimum height.
    pub min_height: f32,
    /// Maximum height for this row.
    pub max_height: f32,
}

impl TwoDimensionalConstraints {
    /// Creates loose cell constraints bounded by one row and column extent.
    #[must_use]
    pub fn new(column_extent: f32, row_extent: f32) -> Self {
        let column_extent = column_extent.max(0.0);
        let row_extent = row_extent.max(0.0);
        Self {
            min_width: 0.0,
            max_width: column_extent,
            min_height: 0.0,
            max_height: row_extent,
        }
    }

    /// Converts to the common box constraint type.
    #[must_use]
    pub fn as_box_constraints(self) -> Constraints {
        Constraints::new(
            self.min_width,
            self.max_width,
            self.min_height,
            self.max_height,
        )
    }

    /// Constrains a measured child size.
    #[must_use]
    pub fn constrain(self, size: Size) -> Size {
        self.as_box_constraints().constrain(size)
    }

    /// Returns the largest cell size allowed by this constraint.
    #[must_use]
    pub fn biggest(self) -> Size {
        Size::new(self.max_width, self.max_height)
    }
}

/// A child after layout, with independent logical and physical offsets.
pub struct TwoDimensionalChildLayout<T> {
    /// Child vicinity.
    pub vicinity: ChildVicinity,
    /// Child value.
    pub child: T,
    /// Logical layout offset after subtracting controller offsets.
    pub layout_offset: Offset,
    /// Physical paint origin after axis-direction mapping.
    pub paint_offset: Offset,
    /// Measured child size.
    pub size: Size,
    /// Constraints supplied to the child.
    pub constraints: TwoDimensionalConstraints,
    /// Original physical paint rectangle.
    pub paint_rect: Rect,
    /// Intersection with the viewport clip.
    pub paint_extent: Rect,
    /// Whether the child contributes to paint and hit testing.
    pub visible: bool,
}

/// A two-dimensional child's assigned position, or an unlaid snapshot.
/// Missing coordinates and visibility are represented without a sentinel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TwoDimensionalViewportParentData {
    pub vicinity: Option<ChildVicinity>,
    pub layout_offset: Option<Offset>,
    pub paint_offset: Option<Offset>,
    pub visible: Option<bool>,
}

impl std::fmt::Display for TwoDimensionalViewportParentData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("vicinity=")?;
        match self.vicinity {
            Some(vicinity) => write!(f, "{vicinity}")?,
            None => f.write_str("<unassigned>")?,
        }
        for (name, offset) in [
            ("layoutOffset", self.layout_offset),
            ("paintOffset", self.paint_offset),
        ] {
            write!(f, "; {name}=")?;
            match offset {
                Some(offset) => write!(f, "Offset({:.1}, {:.1})", offset.x, offset.y)?,
                None => f.write_str("null")?,
            }
        }
        if self.visible == Some(true) {
            f.write_str("; visible; ")
        } else {
            f.write_str("; not visible; ")
        }
    }
}

impl<T> TwoDimensionalChildLayout<T> {
    /// Snapshots the actual layout and paint offsets and whether this child
    /// intersects the viewport. This does not remeasure or build the child.
    #[must_use]
    pub fn parent_data(&self) -> TwoDimensionalViewportParentData {
        TwoDimensionalViewportParentData {
            vicinity: Some(self.vicinity),
            layout_offset: Some(self.layout_offset),
            paint_offset: Some(self.paint_offset),
            visible: Some(self.visible),
        }
    }
}

/// Adds typed parent data to a direct child of a two-dimensional viewport.
/// This data does not request keep-alive or affect the child's layout.
/// The viewport reads it from the mounted cell, including while it is parked.
pub struct TwoDimensionalCellData<T> {
    value: T,
    child: crate::Widget,
}

impl<T: 'static> TwoDimensionalCellData<T> {
    #[must_use]
    pub fn new(value: T, child: impl Into<crate::Widget>) -> Self {
        Self {
            value,
            child: child.into(),
        }
    }
}

pub(crate) struct TwoDimensionalCellDataEntry(pub(crate) Box<dyn Any>);

impl<T: 'static> From<TwoDimensionalCellData<T>> for crate::Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(cell: TwoDimensionalCellData<T>) -> Self {
        // The declaration's local key identifies the cell. A global
        // key remains solely on the original child.
        let local_key = cell
            .child
            .key()
            .filter(|key| key.global_identity().is_none())
            .cloned();
        let keep_alive = cell.child.explicit_keep_alive_request();
        let mut widget = Self::environment_scope_with_notification(
            TwoDimensionalCellDataEntry(Box::new(cell.value)),
            cell.child,
            |_, _| false,
        )
        .with_keep_alive_request(keep_alive);
        widget.set_key(local_key);
        widget
    }
}

/// The direct parent data of an already mounted two-dimensional cell.
/// Parked cells have no current layout offsets but retain their typed data.
#[derive(Clone, Copy, Debug)]
pub struct TwoDimensionalCellParentData<'a, T> {
    pub layout: TwoDimensionalViewportParentData,
    pub keep_alive: bool,
    pub data: Option<&'a T>,
}

/// A two-dimensional viewport layout result.
pub struct TwoDimensionalViewportLayout<T> {
    /// Viewport size.
    pub size: Size,
    /// Logical content size.
    pub content_size: Size,
    /// Independently materialized row range, without the pinned rows.
    pub row_range: Range<usize>,
    /// Independently materialized column range, without the pinned columns.
    pub column_range: Range<usize>,
    /// Leading rows that stay in place while the others scroll.
    pub pinned_rows: usize,
    /// Leading columns that stay in place while the others scroll.
    pub pinned_columns: usize,
    /// Rectangular cache window in logical viewport coordinates.
    pub cache_rect: Rect,
    /// Children sorted in main-axis paint order.
    pub children: Vec<TwoDimensionalChildLayout<T>>,
    /// Whether any child/content exceeds the viewport.
    pub has_visual_overflow: bool,
    /// Horizontal sliver-compatible constraints.
    pub horizontal_sliver_constraints: SliverConstraints,
    /// Vertical sliver-compatible constraints.
    pub vertical_sliver_constraints: SliverConstraints,
}

impl<T> TwoDimensionalViewportLayout<T> {
    /// Whether this layout holds the cell, pinned or inside the cache window.
    #[must_use]
    pub fn materializes(&self, vicinity: ChildVicinity) -> bool {
        (vicinity.y_index < self.pinned_rows || self.row_range.contains(&vicinity.y_index))
            && (vicinity.x_index < self.pinned_columns
                || self.column_range.contains(&vicinity.x_index))
    }

    /// Hit-tests visible child boxes from front to back in viewport coordinates.
    /// Paint overflow is not interactive. Like a render-box hit test, left
    /// and top edges are included, and right and bottom edges are excluded.
    #[must_use]
    pub fn hit_test(&self, point: Offset) -> Option<ChildVicinity> {
        for child in self.children.iter().rev() {
            let visible = child.paint_extent;
            let local = point - visible.origin;
            if child.visible
                && local.x >= 0.0
                && local.x < visible.size.width
                && local.y >= 0.0
                && local.y < visible.size.height
            {
                return Some(child.vicinity);
            }
        }
        None
    }

    /// Finds a laid-out child by vicinity.
    #[must_use]
    pub fn child(&self, vicinity: ChildVicinity) -> Option<&TwoDimensionalChildLayout<T>> {
        self.children
            .iter()
            .find(|child| child.vicinity == vicinity)
    }
}

/// Caller-supplied geometry of the columns or rows along one axis.
#[derive(Clone, Debug, Default)]
struct Tracks {
    /// Leading tracks that do not scroll.
    pinned: usize,
    /// Exact extents of the leading tracks. The others use the estimate.
    extents: Option<Rc<[f32]>>,
}

impl PartialEq for Tracks {
    fn eq(&self, other: &Self) -> bool {
        self.pinned == other.pinned
            && match (&self.extents, &other.extents) {
                (Some(left), Some(right)) => Rc::ptr_eq(left, right) || left == right,
                (None, None) => true,
                _ => false,
            }
    }
}

impl Tracks {
    fn extents(&self) -> &[f32] {
        self.extents.as_deref().unwrap_or_default()
    }

    /// Writes the extents that differ from `previous` into the index, so
    /// that resizing one of many columns touches that column alone.
    fn apply(&self, previous: &Self, index: &MeasuredExtentIndex) {
        for (item, extent) in self.extents().iter().enumerate().take(index.len()) {
            if previous.extents().get(item) != Some(extent) {
                let _ = index.set_measured_extent(item, *extent);
            }
        }
    }
}

/// Independent row/column viewport state and cache.
pub struct TwoDimensionalViewport<T> {
    delegate: TwoDimensionalChildDelegate<T>,
    horizontal_controller: ScrollController,
    vertical_controller: ScrollController,
    horizontal_physics: ScrollPhysics,
    vertical_physics: ScrollPhysics,
    physics_is_explicit: [bool; 2],
    horizontal_axis_direction: AxisDirection,
    vertical_axis_direction: AxisDirection,
    main_axis: Axis,
    cache_extent: f32,
    cache_extent_style: CacheExtentStyle,
    clip_behavior: Clip,
    row_estimate: f32,
    column_estimate: f32,
    tracks: [Tracks; 2],
    rows: MeasuredExtentIndex,
    columns: MeasuredExtentIndex,
    cache: BTreeMap<ChildVicinity, T>,
    last_layout: Option<(Size, Offset)>,
}

/// Immutable two-dimensional viewport configuration captured by a widget
/// descriptor. Measured extent indexes and the materialized child cache are
/// deliberately absent and live only in retained runtime state.
#[doc(hidden)]
#[derive(Clone)]
pub struct TwoDimensionalViewportConfig<T> {
    delegate: TwoDimensionalChildDelegate<T>,
    horizontal_controller: ScrollController,
    vertical_controller: ScrollController,
    horizontal_physics: ScrollPhysics,
    vertical_physics: ScrollPhysics,
    physics_is_explicit: [bool; 2],
    horizontal_axis_direction: AxisDirection,
    vertical_axis_direction: AxisDirection,
    pub(crate) diagonal_drag_behavior: DiagonalDragBehavior,
    pub(crate) drag_start_behavior: DragStartBehavior,
    pub(crate) hit_test_behavior: crate::HitTestBehavior,
    pub(crate) exclude_from_semantics: bool,
    pub(crate) keyboard_dismiss: Option<crate::ScrollViewKeyboardDismissBehavior>,
    // Native edge chrome is independent of the viewport's clip.
    pub(crate) overscroll_styles: [crate::scroll_behavior::OverscrollStyle; 2],
    pub(crate) overscroll_media_size: Option<Size>,
    pub(crate) decoration_clips: [Clip; 2],
    pub(crate) increment_calculator: Option<crate::ScrollIncrementCalculator>,
    pub(crate) restoration_id: Option<RestorationKey>,
    pub(crate) restoration_bucket: Option<RestorationScope>,
    pub(crate) primary_selection: PrimaryScrollSelection,
    pub(crate) uses_primary_scope: bool,
    main_axis: Axis,
    cache_extent: f32,
    cache_extent_style: CacheExtentStyle,
    clip_behavior: Clip,
    row_estimate: f32,
    column_estimate: f32,
    tracks: [Tracks; 2],
}

impl<T> std::fmt::Debug for TwoDimensionalViewportConfig<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TwoDimensionalViewportConfig")
            .field("rows", &self.delegate.row_count())
            .field("columns", &self.delegate.column_count())
            .field("horizontal_controller", &self.horizontal_controller)
            .field("vertical_controller", &self.vertical_controller)
            .field("horizontal_physics", &self.horizontal_physics)
            .field("vertical_physics", &self.vertical_physics)
            .field("horizontal_axis_direction", &self.horizontal_axis_direction)
            .field("vertical_axis_direction", &self.vertical_axis_direction)
            .field("main_axis", &self.main_axis)
            .field("diagonal_drag_behavior", &self.diagonal_drag_behavior)
            .field("drag_start_behavior", &self.drag_start_behavior)
            .field("hit_test_behavior", &self.hit_test_behavior)
            .field("restoration_id", &self.restoration_id)
            .field("cache_extent", &self.cache_extent)
            .field("cache_extent_style", &self.cache_extent_style)
            .field("clip_behavior", &self.clip_behavior)
            .field("row_estimate", &self.row_estimate)
            .field("column_estimate", &self.column_estimate)
            .field("column_tracks", &self.tracks[0])
            .field("row_tracks", &self.tracks[1])
            .finish()
    }
}

impl<T> PartialEq for TwoDimensionalViewportConfig<T> {
    fn eq(&self, other: &Self) -> bool {
        self.delegate.row_count == other.delegate.row_count
            && self.delegate.column_count == other.delegate.column_count
            && self.delegate.add_repaint_boundaries == other.delegate.add_repaint_boundaries
            && self.delegate.add_automatic_keep_alives == other.delegate.add_automatic_keep_alives
            && !self
                .delegate
                .source_replacement_invalidates(&other.delegate)
            && self.horizontal_controller == other.horizontal_controller
            && self.vertical_controller == other.vertical_controller
            && self.horizontal_physics == other.horizontal_physics
            && self.vertical_physics == other.vertical_physics
            && self.physics_is_explicit == other.physics_is_explicit
            && self.horizontal_axis_direction == other.horizontal_axis_direction
            && self.vertical_axis_direction == other.vertical_axis_direction
            && self.main_axis == other.main_axis
            && self.diagonal_drag_behavior == other.diagonal_drag_behavior
            && self.drag_start_behavior == other.drag_start_behavior
            && self.hit_test_behavior == other.hit_test_behavior
            && self.exclude_from_semantics == other.exclude_from_semantics
            && self.keyboard_dismiss == other.keyboard_dismiss
            && self.overscroll_styles == other.overscroll_styles
            && self.overscroll_media_size == other.overscroll_media_size
            && self.decoration_clips == other.decoration_clips
            && self.increment_calculator == other.increment_calculator
            && self.primary_selection == other.primary_selection
            && self.uses_primary_scope == other.uses_primary_scope
            && self.restoration_id == other.restoration_id
            && match (&self.restoration_bucket, &other.restoration_bucket) {
                (Some(left), Some(right)) => left.same_location(right),
                (None, None) => true,
                _ => false,
            }
            && self.cache_extent == other.cache_extent
            && self.cache_extent_style == other.cache_extent_style
            && self.clip_behavior == other.clip_behavior
            && self.row_estimate == other.row_estimate
            && self.column_estimate == other.column_estimate
            && self.tracks == other.tracks
    }
}

impl<T> TwoDimensionalViewport<T> {
    /// Creates a viewport with independent estimated row and column extents.
    ///
    /// # Panics
    ///
    /// Panics unless both estimates are finite and positive. Use
    /// [`Self::try_new`] to handle invalid estimates.
    #[must_use]
    pub fn new(
        delegate: TwoDimensionalChildDelegate<T>,
        horizontal_controller: ScrollController,
        vertical_controller: ScrollController,
        row_estimate: f32,
        column_estimate: f32,
    ) -> Self {
        Self::try_new(
            delegate,
            horizontal_controller,
            vertical_controller,
            row_estimate,
            column_estimate,
        )
        .expect("viewport estimates must be finite and positive; use try_new")
    }

    /// Creates a viewport, or reports why an estimate is invalid.
    ///
    /// # Errors
    ///
    /// Returns [`TwoDimensionalConfigError::InvalidEstimate`] unless both
    /// estimates are finite and positive.
    pub fn try_new(
        delegate: TwoDimensionalChildDelegate<T>,
        horizontal_controller: ScrollController,
        vertical_controller: ScrollController,
        row_estimate: f32,
        column_estimate: f32,
    ) -> Result<Self, TwoDimensionalConfigError> {
        if !(row_estimate.is_finite()
            && row_estimate > 0.0
            && column_estimate.is_finite()
            && column_estimate > 0.0)
        {
            return Err(TwoDimensionalConfigError::InvalidEstimate);
        }
        Ok(Self {
            rows: MeasuredExtentIndex::new_sparse(delegate.row_count(), row_estimate),
            columns: MeasuredExtentIndex::new_sparse(delegate.column_count(), column_estimate),
            delegate,
            horizontal_controller,
            vertical_controller,
            horizontal_physics: ScrollPhysics::clamping(),
            vertical_physics: ScrollPhysics::clamping(),
            physics_is_explicit: [false; 2],
            horizontal_axis_direction: AxisDirection::Right,
            vertical_axis_direction: AxisDirection::Down,
            main_axis: Axis::Vertical,
            cache_extent: 250.0,
            cache_extent_style: CacheExtentStyle::Pixels,
            clip_behavior: Clip::HardEdge,
            row_estimate,
            column_estimate,
            tracks: Default::default(),
            cache: BTreeMap::new(),
            last_layout: None,
        })
    }

    /// Returns the shared controller for the horizontal position.
    #[must_use]
    pub fn horizontal_controller(&self) -> ScrollController {
        self.horizontal_controller.clone()
    }

    /// Returns the shared controller for the vertical position.
    #[must_use]
    pub fn vertical_controller(&self) -> ScrollController {
        self.vertical_controller.clone()
    }

    pub(crate) fn into_retained_config(self) -> TwoDimensionalViewportConfig<T> {
        TwoDimensionalViewportConfig {
            delegate: self.delegate,
            horizontal_controller: self.horizontal_controller,
            vertical_controller: self.vertical_controller,
            horizontal_physics: self.horizontal_physics,
            vertical_physics: self.vertical_physics,
            physics_is_explicit: self.physics_is_explicit,
            horizontal_axis_direction: self.horizontal_axis_direction,
            vertical_axis_direction: self.vertical_axis_direction,
            diagonal_drag_behavior: DiagonalDragBehavior::None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::HitTestBehavior::Opaque,
            exclude_from_semantics: false,
            keyboard_dismiss: None,
            overscroll_styles: [crate::scroll_behavior::OverscrollStyle::None; 2],
            overscroll_media_size: None,
            decoration_clips: [Clip::HardEdge; 2],
            increment_calculator: None,
            restoration_id: None,
            restoration_bucket: None,
            primary_selection: PrimaryScrollSelection::Local,
            uses_primary_scope: false,
            main_axis: self.main_axis,
            cache_extent: self.cache_extent,
            cache_extent_style: self.cache_extent_style,
            clip_behavior: self.clip_behavior,
            row_estimate: self.row_estimate,
            column_estimate: self.column_estimate,
            tracks: self.tracks,
        }
    }

    /// Configures independent axis physics.
    pub fn set_physics(&mut self, horizontal: ScrollPhysics, vertical: ScrollPhysics) {
        self.horizontal_physics = horizontal;
        self.vertical_physics = vertical;
        self.physics_is_explicit = [true; 2];
    }

    /// Overrides only the given axis. Pass `None` to use its inherited
    /// policy when mounted, or the clamping default when used independently.
    pub fn set_axis_physics(&mut self, axis: Axis, physics: Option<ScrollPhysics>) {
        let (current, explicit) = match axis {
            Axis::Horizontal => (
                &mut self.horizontal_physics,
                &mut self.physics_is_explicit[0],
            ),
            Axis::Vertical => (&mut self.vertical_physics, &mut self.physics_is_explicit[1]),
        };
        *current = physics.unwrap_or_else(ScrollPhysics::clamping);
        *explicit = physics.is_some();
    }

    /// The delegate owned by this viewport. Reading it does not build cells.
    #[must_use]
    pub const fn delegate(&self) -> &TwoDimensionalChildDelegate<T> {
        &self.delegate
    }

    #[must_use]
    pub const fn main_axis(&self) -> Axis {
        self.main_axis
    }

    #[must_use]
    pub const fn cache_extent(&self) -> f32 {
        self.cache_extent
    }

    #[must_use]
    pub const fn clip_behavior(&self) -> Clip {
        self.clip_behavior
    }

    /// The size published by the last successful layout. A newly created
    /// viewport has no geometry yet, even when both controllers have
    /// configured startup offsets.
    #[must_use]
    pub fn viewport_dimension(&self) -> Option<Size> {
        self.last_layout.map(|(size, _)| size)
    }

    /// The viewport's configured horizontal and vertical directions.
    #[must_use]
    pub const fn axis_directions(&self) -> (AxisDirection, AxisDirection) {
        (self.horizontal_axis_direction, self.vertical_axis_direction)
    }

    /// Configures both directions before installing or laying out this
    /// viewport. Invalid horizontal or vertical directions are rejected
    /// without touching either shared controller.
    pub fn with_axis_directions(
        mut self,
        horizontal: AxisDirection,
        vertical: AxisDirection,
    ) -> Result<Self, TwoDimensionalConfigError> {
        self.try_set_axis_directions(horizontal, vertical)?;
        Ok(self)
    }

    /// Configures physical directions as local configuration, published
    /// with geometry at layout. Shared controller state is untouched.
    ///
    /// # Panics
    ///
    /// Panics unless `horizontal` is a horizontal direction and `vertical`
    /// a vertical one. Use [`Self::try_set_axis_directions`] to handle
    /// invalid directions.
    pub fn set_axis_directions(&mut self, horizontal: AxisDirection, vertical: AxisDirection) {
        self.try_set_axis_directions(horizontal, vertical)
            .expect("axis directions must match their axes; use try_set_axis_directions");
    }

    /// Configures physical directions, or reports which one is on the wrong
    /// axis. Nothing is stored on error.
    ///
    /// # Errors
    ///
    /// Returns [`TwoDimensionalConfigError::HorizontalNotHorizontal`] or
    /// [`TwoDimensionalConfigError::VerticalNotVertical`].
    pub fn try_set_axis_directions(
        &mut self,
        horizontal: AxisDirection,
        vertical: AxisDirection,
    ) -> Result<(), TwoDimensionalConfigError> {
        check_axis_directions(horizontal, vertical)?;
        self.horizontal_axis_direction = horizontal;
        self.vertical_axis_direction = vertical;
        Ok(())
    }

    /// Sets paint ordering's main axis.
    pub fn set_main_axis(&mut self, main_axis: Axis) {
        self.main_axis = main_axis;
    }

    /// Sets the rectangular cache extent.
    ///
    /// # Panics
    ///
    /// Panics unless `extent` is finite and non-negative. Use
    /// [`Self::try_set_cache_extent`] to handle invalid extents.
    pub fn set_cache_extent(&mut self, extent: f32, style: CacheExtentStyle) {
        self.try_set_cache_extent(extent, style)
            .expect("cache extent must be finite and non-negative; use try_set_cache_extent");
    }

    /// Sets the rectangular cache extent, or reports why it is invalid.
    ///
    /// # Errors
    ///
    /// Returns [`TwoDimensionalConfigError::InvalidCacheExtent`] unless
    /// `extent` is finite and non-negative.
    pub fn try_set_cache_extent(
        &mut self,
        extent: f32,
        style: CacheExtentStyle,
    ) -> Result<(), TwoDimensionalConfigError> {
        if !(extent.is_finite() && extent >= 0.0) {
            return Err(TwoDimensionalConfigError::InvalidCacheExtent);
        }
        self.cache_extent = extent;
        self.cache_extent_style = style;
        Ok(())
    }

    /// Sets the clip policy returned to the tree paint adapter.
    pub fn set_clip_behavior(&mut self, clip_behavior: Clip) {
        self.clip_behavior = clip_behavior;
    }

    /// Keeps the first tracks along `axis` in place while the others scroll:
    /// columns for [`Axis::Horizontal`], rows for [`Axis::Vertical`].
    ///
    /// Pinned cells paint above the ones that scroll beneath them and are hit
    /// first, so give them an opaque background. When the pinned tracks fill
    /// the viewport, the others have no room until it grows.
    pub fn set_pinned(&mut self, axis: Axis, count: usize) {
        self.tracks[usize::from(axis == Axis::Vertical)].pinned = count;
    }

    /// Gives the first tracks along `axis` exact extents: column widths for
    /// [`Axis::Horizontal`], row heights for [`Axis::Vertical`]. Tracks after
    /// the last one keep the estimate.
    ///
    /// Changing the extents of a mounted viewport lays its cells out again
    /// without building them again.
    ///
    /// # Errors
    ///
    /// Returns [`TwoDimensionalConfigError::InvalidExtent`] unless every extent
    /// is finite and positive.
    pub fn try_set_extents(
        &mut self,
        axis: Axis,
        extents: impl Into<Rc<[f32]>>,
    ) -> Result<(), TwoDimensionalConfigError> {
        let extents = extents.into();
        if !extents
            .iter()
            .all(|extent| extent.is_finite() && *extent > 0.0)
        {
            return Err(TwoDimensionalConfigError::InvalidExtent);
        }
        let vertical = axis == Axis::Vertical;
        let next = Tracks {
            pinned: self.tracks[usize::from(vertical)].pinned,
            extents: Some(extents),
        };
        let index = if vertical { &self.rows } else { &self.columns };
        next.apply(&Tracks::default(), index);
        self.tracks[usize::from(vertical)] = next;
        Ok(())
    }

    /// Records an exact measured row extent.
    pub fn set_row_extent(&self, index: usize, extent: f32) -> bool {
        self.rows.set_measured_extent(index, extent)
    }

    /// Records an exact measured column extent.
    pub fn set_column_extent(&self, index: usize, extent: f32) -> bool {
        self.columns.set_measured_extent(index, extent)
    }

    /// Returns the row extent index revision.
    #[must_use]
    pub fn row_revision(&self) -> u64 {
        self.rows.revision()
    }

    /// Returns the column extent index revision.
    #[must_use]
    pub fn column_revision(&self) -> u64 {
        self.columns.revision()
    }

    /// Returns a cell's estimated/measured logical offset.
    #[must_use]
    pub fn logical_offset(&self, vicinity: ChildVicinity) -> Offset {
        let scrolled = |index: usize, tracks: &Tracks, controller: &ScrollController| {
            if index < tracks.pinned {
                0.0
            } else {
                controller.offset()
            }
        };
        let [columns, rows] = &self.tracks;
        Offset::new(
            self.columns.offset_for_index(vicinity.x_index)
                - scrolled(vicinity.x_index, columns, &self.horizontal_controller),
            self.rows.offset_for_index(vicinity.y_index)
                - scrolled(vicinity.y_index, rows, &self.vertical_controller),
        )
    }

    /// How many leading tracks stay in place, and how much room they take.
    fn pinned_extent(tracks: &Tracks, index: &MeasuredExtentIndex) -> (usize, f32) {
        match tracks.pinned.min(index.len()) {
            0 => (0, 0.0),
            count if count == index.len() => (count, index.total_extent()),
            count => (count, index.offset_for_index(count)),
        }
    }

    /// Where a cell of `child_size` is painted in a viewport of `size`.
    fn paint_offset(&self, vicinity: ChildVicinity, size: Size, child_size: Size) -> Offset {
        let logical = self.logical_offset(vicinity);
        Offset::new(
            if self.horizontal_axis_direction == AxisDirection::Left {
                size.width - (logical.x + child_size.width)
            } else {
                logical.x
            },
            if self.vertical_axis_direction == AxisDirection::Up {
                size.height - (logical.y + child_size.height)
            } else {
                logical.y
            },
        )
    }

    /// Where a cell kept alive outside the materialized window belongs.
    pub(crate) fn parked_offset(&self, vicinity: ChildVicinity, size: Size) -> Offset {
        let extent = Size::new(
            extent_at(&self.columns, vicinity.x_index),
            extent_at(&self.rows, vicinity.y_index),
        );
        self.paint_offset(vicinity, size, extent)
    }

    fn controller_offsets(&self) -> Offset {
        Offset::new(
            self.horizontal_controller.offset(),
            self.vertical_controller.offset(),
        )
    }

    pub(crate) fn scroll_window_is_dirty(&self) -> bool {
        self.last_layout
            .is_some_and(|(_, offset)| offset != self.controller_offsets())
    }

    /// Performs a layout pass with each child constrained by its independent
    /// row and column extent, publishing through the checked unattached
    /// path: both axes must be free, validated before anything mutates.
    /// Retained viewports publish through their leases instead (see the
    /// tree's two-dimensional preparation).
    pub fn layout(
        &mut self,
        size: Size,
    ) -> Result<TwoDimensionalViewportLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        self.layout_with_measure(size, |_, constraints| constraints.biggest())
    }

    /// Performs a layout pass using a renderer-neutral child measurement
    /// callback, under the same checked-publication rule as
    /// [`layout`](Self::layout).
    pub fn layout_with_measure(
        &mut self,
        size: Size,
        measure: impl Fn(&T, TwoDimensionalConstraints) -> Size,
    ) -> Result<TwoDimensionalViewportLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        self.layout_with_measure_inner(
            size,
            measure,
            None,
            TwoDimensionalChildDelegate::build,
            |_| false,
        )
    }

    /// Lease-driven retained layout: publishes both axes through the
    /// live pair instead of the unattached path. Framework-internal: the
    /// tree claims the pair, lends the handles for the call, and
    /// restores them afterwards.
    pub(crate) fn layout_with_attachments(
        &mut self,
        size: Size,
        measure: impl Fn(&T, TwoDimensionalConstraints) -> Size,
        leases: (&MetricAttachment, &MetricAttachment),
        build_child: impl Fn(&TwoDimensionalChildDelegate<T>, ChildVicinity) -> Option<T>,
        prepare_child: impl Fn(T, bool, bool) -> T,
        keep_alive: impl Fn(ChildVicinity) -> bool,
    ) -> Result<TwoDimensionalViewportLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        self.layout_with_measure_inner(
            size,
            measure,
            Some(leases),
            |delegate, vicinity| {
                build_child(delegate, vicinity).map(|child| {
                    prepare_child(
                        child,
                        delegate.add_repaint_boundaries,
                        delegate.add_automatic_keep_alives,
                    )
                })
            },
            keep_alive,
        )
    }

    pub(crate) fn cached_child(&self, vicinity: ChildVicinity) -> Option<&T> {
        self.cache.get(&vicinity)
    }

    pub(crate) fn cached_child_mut(&mut self, vicinity: ChildVicinity) -> Option<&mut T> {
        self.cache.get_mut(&vicinity)
    }

    /// The single implementation behind every 2D publication path, so
    /// headless, checked, and lease-driven layouts share identical
    /// measurement and caching behavior. Both convergence publications
    /// commit through the Scroll owner's paired operation: both
    /// authorities validate and both states commit before either axis
    /// dispatches, with the lent leases when present and the checked
    /// unattached path otherwise.
    fn layout_with_measure_inner(
        &mut self,
        size: Size,
        measure: impl Fn(&T, TwoDimensionalConstraints) -> Size,
        leases: Option<(&MetricAttachment, &MetricAttachment)>,
        build_child: impl Fn(&TwoDimensionalChildDelegate<T>, ChildVicinity) -> Option<T>,
        keep_alive: impl Fn(ChildVicinity) -> bool,
    ) -> Result<TwoDimensionalViewportLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        // Authority first: without leases both axes must be free, or
        // nothing mutates — no partial pair publication, no measured
        // children, no callbacks, and no axis-context updates either:
        // geometry authority includes the context consumers use to
        // interpret metrics, so a rejected layout leaves the context
        // exactly as it found it.
        if leases.is_none()
            && let Some(owner) = self
                .horizontal_controller
                .metric_owner()
                .or_else(|| self.vertical_controller.metric_owner())
        {
            return Err(MetricWriteError::attached(owner));
        }
        // Axis context travels inside each pair value and commits with
        // the geometry — no separate context mutation anywhere on this
        // path, before or after authority validation.
        let horizontal_axis = (
            Axis::Horizontal,
            self.horizontal_axis_direction.is_reversed(),
        );
        let vertical_axis = (Axis::Vertical, self.vertical_axis_direction.is_reversed());
        let publish_pair = |horizontal_controller: &ScrollController,
                            horizontal: ViewportMetricsUpdate,
                            vertical_controller: &ScrollController,
                            vertical: ViewportMetricsUpdate|
         -> Result<(), MetricWriteError> {
            match leases {
                Some((horizontal_lease, vertical_lease)) => {
                    ScrollController::publish_attached_pair(
                        horizontal_controller,
                        horizontal_lease,
                        horizontal,
                        vertical_controller,
                        vertical_lease,
                        vertical,
                    )
                }
                None => ScrollController::update_extent_pair(
                    horizontal_controller,
                    horizontal,
                    vertical_controller,
                    vertical,
                ),
            }
        };
        publish_pair(
            &self.horizontal_controller,
            ViewportMetricsUpdate::with_axis(
                self.columns.total_extent(),
                size.width,
                horizontal_axis.0,
                horizontal_axis.1,
                self.horizontal_physics,
            ),
            &self.vertical_controller,
            ViewportMetricsUpdate::with_axis(
                self.rows.total_extent(),
                size.height,
                vertical_axis.0,
                vertical_axis.1,
                self.vertical_physics,
            ),
        )?;

        let (cache_x, cache_y) = self.cache_padding(size);
        let window_offset = self.controller_offsets();
        // The other tracks scroll in the room the pinned ones leave.
        let scrolled_range =
            |index: &MeasuredExtentIndex, (pinned, pinned_extent), offset, room: f32, cache| {
                let range = index.materialized_range(offset + pinned_extent, room, cache);
                range.start.max(pinned)..range.end.max(pinned)
            };
        let (pinned_columns, pinned_width) = Self::pinned_extent(&self.tracks[0], &self.columns);
        let (pinned_rows, pinned_height) = Self::pinned_extent(&self.tracks[1], &self.rows);
        let row_range = scrolled_range(
            &self.rows,
            (pinned_rows, pinned_height),
            window_offset.y,
            size.height - pinned_height,
            cache_y,
        );
        let column_range = scrolled_range(
            &self.columns,
            (pinned_columns, pinned_width),
            window_offset.x,
            size.width - pinned_width,
            cache_x,
        );

        let mut raw_children = Vec::new();
        let mut measured_rows = BTreeMap::<usize, f32>::new();
        let mut measured_columns = BTreeMap::<usize, f32>::new();
        for y_index in (0..pinned_rows).chain(row_range.clone()) {
            let row_extent = extent_at(&self.rows, y_index);
            for x_index in (0..pinned_columns).chain(column_range.clone()) {
                let vicinity = ChildVicinity::new(x_index, y_index);
                let child = match self.cache.entry(vicinity) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => match build_child(&self.delegate, vicinity) {
                        Some(child) => entry.insert(child),
                        None => continue,
                    },
                }
                .clone();
                let column_extent = extent_at(&self.columns, x_index);
                let constraints = TwoDimensionalConstraints::new(column_extent, row_extent);
                let child_size = constraints.constrain(measure(&child, constraints));
                measured_rows
                    .entry(y_index)
                    .and_modify(|extent| *extent = extent.max(child_size.height))
                    .or_insert(child_size.height);
                measured_columns
                    .entry(x_index)
                    .and_modify(|extent| *extent = extent.max(child_size.width))
                    .or_insert(child_size.width);
                raw_children.push((vicinity, child, child_size, constraints));
            }
        }
        for (index, extent) in measured_rows {
            let _ = self
                .rows
                .set_measured_extent(index, extent.max(f32::EPSILON));
        }
        for (index, extent) in measured_columns {
            let _ = self
                .columns
                .set_measured_extent(index, extent.max(f32::EPSILON));
        }
        publish_pair(
            &self.horizontal_controller,
            ViewportMetricsUpdate::with_axis(
                self.columns.total_extent(),
                size.width,
                horizontal_axis.0,
                horizontal_axis.1,
                self.horizontal_physics,
            ),
            &self.vertical_controller,
            ViewportMetricsUpdate::with_axis(
                self.rows.total_extent(),
                size.height,
                vertical_axis.0,
                vertical_axis.1,
                self.vertical_physics,
            ),
        )?;

        let cache_rect = Rect::from_origin_size(
            Offset::new(
                (self.horizontal_controller.offset() - cache_x).max(0.0),
                (self.vertical_controller.offset() - cache_y).max(0.0),
            ),
            Size::new(size.width + cache_x * 2.0, size.height + cache_y * 2.0),
        );
        self.cache.retain(|vicinity, _| {
            (vicinity.y_index < pinned_rows || row_range.contains(&vicinity.y_index))
                && (vicinity.x_index < pinned_columns || column_range.contains(&vicinity.x_index))
                || keep_alive(*vicinity)
        });

        // Measuring may have replaced an estimate among the pinned tracks.
        let (_, pinned_width) = Self::pinned_extent(&self.tracks[0], &self.columns);
        let (_, pinned_height) = Self::pinned_extent(&self.tracks[1], &self.rows);
        // The part of the viewport a cell can show in: the pinned tracks
        // cover the cells that scroll beneath them.
        let pane = |vicinity: ChildVicinity| {
            let left = if vicinity.x_index < pinned_columns {
                0.0
            } else {
                pinned_width
            };
            let top = if vicinity.y_index < pinned_rows {
                0.0
            } else {
                pinned_height
            };
            let pane = Size::new((size.width - left).max(0.0), (size.height - top).max(0.0));
            Rect::from_origin_size(
                Offset::new(
                    if self.horizontal_axis_direction == AxisDirection::Left {
                        0.0
                    } else {
                        left
                    },
                    if self.vertical_axis_direction == AxisDirection::Up {
                        0.0
                    } else {
                        top
                    },
                ),
                pane,
            )
        };
        let mut children = raw_children
            .into_iter()
            .map(|(vicinity, child, child_size, constraints)| {
                let logical_offset = self.logical_offset(vicinity);
                let paint_offset = self.paint_offset(vicinity, size, child_size);
                let paint_rect = Rect::from_origin_size(paint_offset, child_size);
                let pane = pane(vicinity);
                let paint_extent = paint_rect
                    .intersection(pane)
                    .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO));
                // Turning off clipping lets partially visible children
                // paint past the edge, not fully cached children paint.
                let visible = paint_rect.intersects(pane);
                TwoDimensionalChildLayout {
                    vicinity,
                    child,
                    layout_offset: logical_offset,
                    paint_offset,
                    size: child_size,
                    constraints,
                    paint_rect,
                    paint_extent,
                    visible,
                }
            })
            .collect::<Vec<_>>();
        // Vicinities are unique, so an unstable sort yields the same order.
        // Pinned columns paint over the cells that scroll, pinned rows over
        // both, and the corner they share over everything.
        let pane_order = |vicinity: ChildVicinity| {
            u8::from(vicinity.x_index < pinned_columns)
                + 2 * u8::from(vicinity.y_index < pinned_rows)
        };
        children.compact_sort_by(|left, right| {
            let (left, right) = (left.vicinity, right.vicinity);
            pane_order(left)
                .cmp(&pane_order(right))
                .then_with(|| match self.main_axis {
                    Axis::Horizontal => {
                        (left.x_index, left.y_index).cmp(&(right.x_index, right.y_index))
                    }
                    Axis::Vertical => {
                        (left.y_index, left.x_index).cmp(&(right.y_index, right.x_index))
                    }
                })
        });

        let content_size = Size::new(self.columns.total_extent(), self.rows.total_extent());
        let has_visual_overflow =
            content_size.width > size.width || content_size.height > size.height;
        let horizontal_sliver_constraints = SliverConstraints::new(
            Axis::Horizontal,
            self.horizontal_axis_direction.is_reversed(),
            self.horizontal_controller.offset(),
            0.0,
            0.0,
            size.width,
            size.height,
            size.width,
            size.width + cache_x * 2.0,
            -cache_x,
        );
        let vertical_sliver_constraints = SliverConstraints::new(
            Axis::Vertical,
            self.vertical_axis_direction.is_reversed(),
            self.vertical_controller.offset(),
            0.0,
            0.0,
            size.height,
            size.width,
            size.height,
            size.height + cache_y * 2.0,
            -cache_y,
        );
        self.last_layout = Some((size, window_offset));
        Ok(TwoDimensionalViewportLayout {
            size,
            content_size,
            row_range,
            column_range,
            pinned_rows,
            pinned_columns,
            cache_rect,
            children,
            has_visual_overflow,
            horizontal_sliver_constraints,
            vertical_sliver_constraints,
        })
    }

    /// Scrolls enough to reveal a child in either or both axes. Alignment is
    /// `0` for leading, `0.5` for center, and `1` for trailing, within the
    /// room that pinned rows and columns leave. An axis on which the child is
    /// pinned does not move.
    pub fn show_in_viewport(
        &self,
        layout: &TwoDimensionalViewportLayout<T>,
        vicinity: ChildVicinity,
        alignment_x: f32,
        alignment_y: f32,
    ) -> bool {
        let Some(child) = layout.child(vicinity) else {
            return false;
        };
        let reveal = |controller: &ScrollController,
                      (pinned, pinned_extent): (usize, f32),
                      index: usize,
                      offset: f32,
                      (viewport, extent): (f32, f32),
                      alignment: f32| {
            if index < pinned {
                return false;
            }
            let room = (viewport - pinned_extent - extent).max(0.0);
            controller.jump_to(
                offset + controller.offset() - pinned_extent - room * alignment.clamp(0.0, 1.0),
            )
        };
        let changed_x = reveal(
            &self.horizontal_controller,
            Self::pinned_extent(&self.tracks[0], &self.columns),
            vicinity.x_index,
            child.layout_offset.x,
            (layout.size.width, child.size.width),
            alignment_x,
        );
        let changed_y = reveal(
            &self.vertical_controller,
            Self::pinned_extent(&self.tracks[1], &self.rows),
            vicinity.y_index,
            child.layout_offset.y,
            (layout.size.height, child.size.height),
            alignment_y,
        );
        changed_x || changed_y
    }

    fn cache_padding(&self, size: Size) -> (f32, f32) {
        match self.cache_extent_style {
            CacheExtentStyle::Pixels => (self.cache_extent, self.cache_extent),
            CacheExtentStyle::Viewport => (
                self.cache_extent * size.width,
                self.cache_extent * size.height,
            ),
        }
    }
}

impl<T> TwoDimensionalViewportConfig<T> {
    pub(crate) fn use_primary_controller(&mut self, controller: ScrollController) {
        match self.main_axis {
            Axis::Horizontal => self.horizontal_controller = controller,
            Axis::Vertical => self.vertical_controller = controller,
        }
        self.uses_primary_scope = true;
    }

    /// The axis used for child paint order and default reveal queries.
    #[must_use]
    pub fn main_axis(&self) -> Axis {
        self.main_axis
    }

    /// The configured physical horizontal and vertical directions.
    #[must_use]
    pub fn axis_directions(&self) -> (AxisDirection, AxisDirection) {
        (self.horizontal_axis_direction, self.vertical_axis_direction)
    }

    pub(crate) fn scrollable_options(&self) -> TwoDimensionalScrollOptions {
        TwoDimensionalScrollOptions {
            directions: self.axis_directions(),
            diagonal: self.diagonal_drag_behavior,
            drag_start: self.drag_start_behavior,
        }
    }

    /// The caller's cache extent, before converting viewport-relative units.
    #[must_use]
    pub fn cache_extent(&self) -> f32 {
        self.cache_extent
    }

    /// The clip policy for the grid's painting bounds.
    #[must_use]
    pub fn clip_behavior(&self) -> Clip {
        self.clip_behavior
    }

    pub(crate) fn resolve_scroll_physics(
        &self,
        horizontal_parent: ScrollPhysics,
        vertical_parent: ScrollPhysics,
    ) -> (ScrollPhysics, ScrollPhysics) {
        let [horizontal_is_explicit, vertical_is_explicit] = self.physics_is_explicit;
        (
            if horizontal_is_explicit {
                self.horizontal_physics.apply_to(horizontal_parent)
            } else {
                horizontal_parent
            },
            if vertical_is_explicit {
                self.vertical_physics.apply_to(vertical_parent)
            } else {
                vertical_parent
            },
        )
    }

    pub(crate) fn set_resolved_scroll_physics(
        &mut self,
        (horizontal, vertical): (ScrollPhysics, ScrollPhysics),
    ) {
        self.horizontal_physics = horizontal;
        self.vertical_physics = vertical;
    }

    /// Inner horizontal position first, then its outer vertical position.
    pub(crate) fn scroll_interactions(
        &self,
    ) -> [(&ScrollController, Axis, bool, ScrollPhysics); 2] {
        [
            (
                &self.horizontal_controller,
                Axis::Horizontal,
                self.horizontal_axis_direction.is_reversed(),
                self.horizontal_physics,
            ),
            (
                &self.vertical_controller,
                Axis::Vertical,
                self.vertical_axis_direction.is_reversed(),
                self.vertical_physics,
            ),
        ]
    }
}

impl<T: Clone> TwoDimensionalViewportConfig<T> {
    /// Fresh row and column indexes with the explicit extents in place. They
    /// hold only the tracks that differ from the estimate, so that the number
    /// of rows costs nothing.
    fn extent_indexes(&self) -> (MeasuredExtentIndex, MeasuredExtentIndex) {
        let rows = MeasuredExtentIndex::new_sparse(self.delegate.row_count(), self.row_estimate);
        let columns =
            MeasuredExtentIndex::new_sparse(self.delegate.column_count(), self.column_estimate);
        self.tracks[0].apply(&Tracks::default(), &columns);
        self.tracks[1].apply(&Tracks::default(), &rows);
        (rows, columns)
    }

    pub(crate) fn instantiate(&self) -> TwoDimensionalViewport<T> {
        let (rows, columns) = self.extent_indexes();
        TwoDimensionalViewport {
            delegate: self.delegate.clone(),
            horizontal_controller: self.horizontal_controller.clone(),
            vertical_controller: self.vertical_controller.clone(),
            horizontal_physics: self.horizontal_physics,
            vertical_physics: self.vertical_physics,
            physics_is_explicit: self.physics_is_explicit,
            horizontal_axis_direction: self.horizontal_axis_direction,
            vertical_axis_direction: self.vertical_axis_direction,
            main_axis: self.main_axis,
            cache_extent: self.cache_extent,
            cache_extent_style: self.cache_extent_style,
            clip_behavior: self.clip_behavior,
            row_estimate: self.row_estimate,
            column_estimate: self.column_estimate,
            tracks: self.tracks.clone(),
            rows,
            columns,
            cache: BTreeMap::new(),
            last_layout: None,
        }
    }

    pub(crate) fn update_runtime(&self, viewport: &mut TwoDimensionalViewport<T>) {
        let topology_changed = viewport.delegate.row_count() != self.delegate.row_count()
            || viewport.delegate.column_count() != self.delegate.column_count()
            || viewport.row_estimate != self.row_estimate
            || viewport.column_estimate != self.column_estimate
            // A track that lost its explicit extent goes back to the estimate.
            || std::iter::zip(&viewport.tracks, &self.tracks)
                .any(|(old, new)| new.extents().len() < old.extents().len());
        let delegate_changed = self
            .delegate
            .source_replacement_invalidates(&viewport.delegate)
            || viewport.delegate.add_repaint_boundaries != self.delegate.add_repaint_boundaries
            || viewport.delegate.add_automatic_keep_alives
                != self.delegate.add_automatic_keep_alives;

        viewport.delegate = self.delegate.clone();
        viewport.horizontal_controller = self.horizontal_controller.clone();
        viewport.vertical_controller = self.vertical_controller.clone();
        viewport.horizontal_physics = self.horizontal_physics;
        viewport.vertical_physics = self.vertical_physics;
        viewport.physics_is_explicit = self.physics_is_explicit;
        viewport.horizontal_axis_direction = self.horizontal_axis_direction;
        viewport.vertical_axis_direction = self.vertical_axis_direction;
        viewport.main_axis = self.main_axis;
        viewport.cache_extent = self.cache_extent;
        viewport.cache_extent_style = self.cache_extent_style;
        viewport.clip_behavior = self.clip_behavior;

        if !topology_changed {
            self.tracks[0].apply(&viewport.tracks[0], &viewport.columns);
            self.tracks[1].apply(&viewport.tracks[1], &viewport.rows);
        }
        viewport.tracks = self.tracks.clone();

        if topology_changed {
            viewport.row_estimate = self.row_estimate;
            viewport.column_estimate = self.column_estimate;
            (viewport.rows, viewport.columns) = self.extent_indexes();
            viewport.cache.clear();
        } else if delegate_changed {
            viewport.cache.clear();
        }
    }
}

/// A two-dimensional scroll view that owns the scrollable and viewport pair.
pub struct TwoDimensionalScrollView<T> {
    scrollable: TwoDimensionalScrollable,
    viewport: TwoDimensionalViewport<T>,
    explicit_controllers: [bool; 2],
    decoration_clips: [Clip; 2],
    primary: Option<bool>,
    restoration_id: Option<RestorationKey>,
    keyboard_dismiss: Option<crate::ScrollViewKeyboardDismissBehavior>,
    increment_calculator: Option<crate::ScrollIncrementCalculator>,
}

pub(crate) const fn grid_restoration_axis_id(axis: Axis) -> &'static str {
    match axis {
        Axis::Horizontal => "InnerHorizontalTwoDimensionalScrollable",
        Axis::Vertical => "OuterVerticalTwoDimensionalScrollable",
    }
}

impl<T> TwoDimensionalScrollView<T> {
    /// Creates a scroll view with fresh horizontal and vertical controllers.
    #[must_use]
    pub fn new(
        delegate: TwoDimensionalChildDelegate<T>,
        row_estimate: f32,
        column_estimate: f32,
    ) -> Self {
        Self::with_axis_controllers(delegate, None, None, row_estimate, column_estimate)
    }

    /// Creates a scroll view with caller-supplied controllers, one per axis.
    /// Their initial positions are applied when the view first lays out.
    #[must_use]
    pub fn with_controllers(
        delegate: TwoDimensionalChildDelegate<T>,
        horizontal: ScrollController,
        vertical: ScrollController,
        row_estimate: f32,
        column_estimate: f32,
    ) -> Self {
        Self::with_axis_controllers(
            delegate,
            Some(horizontal),
            Some(vertical),
            row_estimate,
            column_estimate,
        )
    }

    /// Supplies either axis controller independently. A missing controller
    /// on the main axis can inherit the nearest primary scope when mounted.
    #[must_use]
    pub fn with_axis_controllers(
        delegate: TwoDimensionalChildDelegate<T>,
        horizontal: Option<ScrollController>,
        vertical: Option<ScrollController>,
        row_estimate: f32,
        column_estimate: f32,
    ) -> Self {
        let explicit_controllers = [horizontal.is_some(), vertical.is_some()];
        let scrollable = TwoDimensionalScrollable::new(
            horizontal.unwrap_or_default(),
            vertical.unwrap_or_default(),
        );
        let viewport = TwoDimensionalViewport::new(
            delegate,
            scrollable.horizontal_controller(),
            scrollable.vertical_controller(),
            row_estimate,
            column_estimate,
        );
        Self {
            scrollable,
            viewport,
            explicit_controllers,
            decoration_clips: [Clip::HardEdge; 2],
            primary: None,
            restoration_id: None,
            keyboard_dismiss: None,
            increment_calculator: None,
        }
    }

    /// Selects the axis that can use a primary controller, and also controls
    /// viewport paint order and the gesture lock tie-breaker.
    #[must_use]
    pub fn main_axis(mut self, axis: Axis) -> Self {
        self.scrollable.set_main_axis(axis);
        self.viewport.set_main_axis(axis);
        self
    }

    /// Forces or disables use of a primary controller on the main axis.
    /// The default follows the enclosing scope's platform and axis policy.
    /// Supplying a controller for that same axis with `primary(true)` is a
    /// debug configuration error.
    #[must_use]
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = Some(primary);
        self
    }

    /// Changes the physical directions of the view and its two positions.
    ///
    /// # Errors
    ///
    /// A direction on the wrong axis is rejected without changing either.
    pub fn try_set_axis_directions(
        &mut self,
        horizontal: AxisDirection,
        vertical: AxisDirection,
    ) -> Result<(), TwoDimensionalConfigError> {
        self.scrollable
            .try_set_axis_directions(horizontal, vertical)?;
        self.viewport.try_set_axis_directions(horizontal, vertical)
    }

    /// Sets which point supplies the first delta after drag recognition.
    #[must_use]
    pub fn drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
        self.scrollable.drag_start_behavior = behavior;
        self
    }

    /// Clips the overscroll decoration on the given axis, independently of
    /// the viewport's own clip. Defaults to [`Clip::HardEdge`] on each axis.
    #[must_use]
    pub fn decoration_clip_behavior(mut self, axis: Axis, clip: Clip) -> Self {
        self.decoration_clips[usize::from(axis == Axis::Vertical)] = clip;
        self
    }

    /// Configures hit testing on the mounted scroll surface. Defaults to
    /// opaque; translucent allows hits not claimed by a child through.
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: crate::HitTestBehavior) -> Self {
        self.scrollable.set_hit_test_behavior(behavior);
        self
    }

    /// Sets when a user drag dismisses the keyboard. Without an override,
    /// the mounted ScrollConfiguration supplies the policy.
    #[must_use]
    pub fn keyboard_dismiss_behavior(
        mut self,
        behavior: crate::ScrollViewKeyboardDismissBehavior,
    ) -> Self {
        self.keyboard_dismiss = Some(behavior);
        self
    }

    /// Sets the logical increment used by a scroll action for a mounted
    /// position. The calculator sees that position's live metrics and can
    /// return zero to leave it stationary.
    #[must_use]
    pub fn increment_calculator(
        mut self,
        calculator: impl Fn(crate::ScrollIncrementDetails) -> f32 + 'static,
    ) -> Self {
        self.increment_calculator = Some(crate::ScrollIncrementCalculator::new(calculator));
        self
    }

    /// Gives this scroll view a stable scope for its two persisted offsets.
    /// Without a valid identifier and an enclosing restoration scope,
    /// the scroll view does not bind its controllers to persistence.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = RestorationKey::new(id).ok();
        self
    }

    /// The configured outer scope identifier, if restoration is enabled.
    #[must_use]
    pub fn configured_restoration_id(&self) -> Option<&str> {
        self.restoration_id.as_ref().map(RestorationKey::as_str)
    }

    /// The stable child scope identifier for one logical scroll position.
    #[must_use]
    pub const fn restoration_axis_id(axis: Axis) -> &'static str {
        grid_restoration_axis_id(axis)
    }

    /// Returns the scrollable model.
    #[must_use]
    pub fn scrollable(&self) -> &TwoDimensionalScrollable {
        &self.scrollable
    }

    /// Returns the mutable scrollable model.
    pub fn scrollable_mut(&mut self) -> &mut TwoDimensionalScrollable {
        &mut self.scrollable
    }

    /// Returns the viewport model.
    #[must_use]
    pub fn viewport(&self) -> &TwoDimensionalViewport<T> {
        &self.viewport
    }

    /// Returns the mutable viewport model.
    pub fn viewport_mut(&mut self) -> &mut TwoDimensionalViewport<T> {
        &mut self.viewport
    }

    pub(crate) fn into_retained_config(self) -> TwoDimensionalViewportConfig<T> {
        let mut config = self.viewport.into_retained_config();
        // An explicit low-level policy takes precedence only on its own axis.
        let [horizontal_is_explicit, vertical_is_explicit] = self.scrollable.physics_is_explicit;
        if !config.physics_is_explicit[0] && horizontal_is_explicit {
            config.horizontal_physics = self.scrollable.horizontal_physics;
            config.physics_is_explicit[0] = true;
        }
        if !config.physics_is_explicit[1] && vertical_is_explicit {
            config.vertical_physics = self.scrollable.vertical_physics;
            config.physics_is_explicit[1] = true;
        }
        let explicit = self.explicit_controllers[usize::from(config.main_axis == Axis::Vertical)];
        debug_assert!(
            self.primary != Some(true) || !explicit,
            "TwoDimensionalScrollView.primary was explicitly set to true, but a ScrollController was provided for its main axis."
        );
        config.primary_selection = PrimaryScrollSelection::for_view(explicit, self.primary);
        config.diagonal_drag_behavior = self.scrollable.diagonal_drag_behavior;
        config.drag_start_behavior = self.scrollable.drag_start_behavior;
        config.hit_test_behavior = self.scrollable.hit_test_behavior;
        config.exclude_from_semantics = self.scrollable.exclude_from_semantics;
        config.restoration_id = self.restoration_id;
        config.keyboard_dismiss = self.keyboard_dismiss;
        config.decoration_clips = self.decoration_clips;
        config.increment_calculator = self.increment_calculator;
        config
    }

    /// Applies one gesture/wheel delta.
    #[must_use]
    pub fn apply_delta(&self, delta: Offset) -> TwoDimensionalScrollDelta {
        self.scrollable.apply_delta(delta)
    }

    /// Lays out the independently virtualized grid, under the same
    /// checked-publication rule as the viewport's
    /// [`layout`](TwoDimensionalViewport::layout).
    pub fn layout(
        &mut self,
        size: Size,
    ) -> Result<TwoDimensionalViewportLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        self.viewport.layout(size)
    }
}

fn extent_at(index: &MeasuredExtentIndex, item: usize) -> f32 {
    let start = index.offset_for_index(item);
    let end = if item + 1 < index.len() {
        index.offset_for_index(item + 1)
    } else {
        index.total_extent()
    };
    (end - start).max(f32::EPSILON)
}
