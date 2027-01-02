//! Declarative widgets backed by persistent element and render-object arenas.
//!
//! A [`Widget`] is a cheap value. [`WidgetTree`] owns mounted identity and all
//! mutable layout/paint state. Reconciliation only examines direct children of
//! the element being updated.

use incular_core::compact_sort::CompactSort as _;
use incular_core::recursion::with_recursive_tree_stack;
use incular_core::time::Instant;
use std::{
    any::{Any, TypeId},
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

/// The window-local lifecycle flag captured by focus callbacks.
#[derive(Clone)]
pub(crate) struct SelectionFocusActivity(pub(crate) Rc<Cell<bool>>);

impl Default for SelectionFocusActivity {
    fn default() -> Self {
        Self(Rc::new(Cell::new(true)))
    }
}

type HapticHandler = Rc<dyn Fn(incular_platform::HapticFeedbackType)>;

/// A window-local handle stays current when the embedder replaces its sink.
#[derive(Clone, Default)]
pub(crate) struct HapticFeedbackSink(Rc<RefCell<Option<HapticHandler>>>);

impl HapticFeedbackSink {
    pub(crate) fn emit(&self, effect: incular_platform::HapticFeedbackType) {
        let handler = self.0.borrow().clone();
        if let Some(handler) = handler {
            handler(effect);
        }
    }
}

type SemanticEventHandler = Rc<dyn Fn(Option<SemanticNodeId>, incular_platform::SemanticsEvent)>;

#[derive(Clone, Default)]
pub(crate) struct SemanticEventSink(Rc<RefCell<Option<SemanticEventHandler>>>);

impl SemanticEventSink {
    pub(crate) fn is_bound(&self) -> bool {
        self.0.borrow().is_some()
    }

    pub(crate) fn emit(
        &self,
        node: Option<SemanticNodeId>,
        event: incular_platform::SemanticsEvent,
    ) {
        let handler = self.0.borrow().clone();
        if let Some(handler) = handler {
            handler(node, event);
        }
    }
}

/// Sequence numbering widget trees so scroll-attachment owners stay
/// distinct across trees (and runtimes) even when arena indices overlap.
static TREE_SEQUENCE: IdGenerator = IdGenerator::new();

use icu_segmenter::GraphemeClusterSegmenter;
use incular_animation::AnimationController;
use incular_config::{
    Alignment, Axis, AxisDirection, Clip, Constraints, CrossAxisAlignment, EdgeInsets, FlexFit,
    MainAxisAlignment, MainAxisSize, RuntimeEnvironment, StackFit, TextDirection,
    VerticalDirection, WrapAlignment, WrapCrossAlignment,
};
use incular_core::DragStartBehavior;
use incular_core::{
    Arena, ArenaId, BuildContext as DependencyContext, Color, ConsumerId, DirtyFlags, IdGenerator,
    Invalidation, KeyboardEvent, KeyboardKey, NamedKey, Offset, Rect, Size, TrackpadGesture,
    TrackpadGesturePhase, Transform as CoreTransform,
};
use incular_image::ImageHandle;
use incular_rendering as incular_painting;
use incular_rendering::{
    Annotation, BlendMode, Border, Brush, ColorFilter, CornerRadii, DisplayList, DropShadowEffect,
    FillRule, GaussianBlur, ImageSampling, LayerAnchor, LayerLink, LayerTree, PaintCommand, Path,
    RRect, Stroke, normalize_opacity, normalize_sigma, resolve_linked_follower_world_transform,
};
use incular_scroll::{
    ActivityOrigin, AttachmentConflict, FlingSimulation, MetricAttachment, MetricOwner,
    OwnedActivity, ScrollController, ScrollDragDetails, ScrollNotification,
    ScrollNotificationSubscription, ScrollPhysics, ScrollbarGeometry, SliverConstraints,
    ViewportMetricsUpdate, scrollbar_geometry_for_axis,
};
use incular_semantics::{
    Role as SemanticRole, SemanticActionKind, SemanticNode, SemanticNodeId, SemanticState,
    SemanticsDiagnostics, SemanticsTree, TextSelection as SemanticTextSelection,
};
use incular_text::{
    RichText, StrutStyle, StyledTextRun, TextAffinity, TextAlign, TextDiagnostics,
    TextEditingController, TextEngine, TextHeightBehavior, TextLayout, TextLayoutOptions,
    TextOverflow, TextRange, TextScaler, TextSelection, TextStyle,
};
use std::sync::Arc;

#[cfg(feature = "devtools")]
use incular_devtools_protocol::{DebugValue, DevWidgetId, TraceEvent, TracePhase};

use crate::advanced_scrolling::{
    ChildVicinity, DraggableScrollableActuator, DraggableScrollableSheet, ListWheelScrollView,
    ListWheelViewport, RawScrollbar, RawScrollbarStyle, TwoDimensionalScrollView,
    TwoDimensionalViewport,
};
use crate::advanced_scrolling::{
    draggable::DraggableSheetConfig, two_dimensional::TwoDimensionalViewportConfig,
    wheel::WheelViewportConfig,
};
use crate::compositing::ShaderCallback;
use crate::drag_drop::{DragSessionId, RetainedDragSource, RetainedDragTarget};
use crate::external_drop::{ExternalDropTargetBinding, ExternalDropTargetMarker};
use crate::focus_keyboard::FocusTraversalPolicyKind;
use crate::gestures::{
    DragEndDetails, DragStartDetails, DragUpdateDetails, FlingLimits, GestureAction, GestureArena,
    GestureArenaEntry, GestureArenaKey, GestureArenaMember, GestureCallbacks, GestureDecision,
    GestureDisposition, PointerEvent, PointerGestureRecognizer, ScaleGestureDetector,
};
use crate::layout::OverflowBoxFit;
use crate::overscroll_indicator::ScrollOverscrollIndicator;
use crate::painting_effects::BoxShadow;
use crate::raw_input::{GestureRecognizer, RawInputKind};
use crate::recursion::{DiagnosticNode, DiagnosticNodeId, RecursionDiagnostics};
pub use crate::recursion::{FramePhase, RecursionReport};
use crate::render_object::{
    CursorFrame, RenderGeometry, RenderLayers, RenderNode, RenderObjectPayload, SemanticsDirty,
};
use crate::scrolling::{
    SliverChildId, SliverViewportConfig, SliverViewportDelegate, SliverViewportLayout,
};
use crate::selection::{
    SelectableChildPolicy, SelectionAreaController, SelectionContainerDelegate,
    SelectionListenerNotifier,
};
use incular_core::fast_hash::{FastBuildHasher, FastHashMap, FastHashSet, remove_rare};

mod autofill;
mod back_route;
#[cfg(debug_assertions)]
pub(crate) mod build_invalidation;
mod builder_diagnostics;
pub use builder_diagnostics::debug_widget_builder_value;
mod context;
pub(crate) use context::InheritedFocusNode;
mod departing;
mod descriptors;
mod editable_overlays;
mod explicit_scrollbar;
mod external_drop;
mod flex_overflow;
mod focus;
mod focus_reading_order;
pub use focus::{DirectionalFocusResolution, SequentialFocusResolution};
mod global_keys;
pub(crate) mod hit_index;
pub use global_keys::{
    GlobalKeyLifecycleEvent, GlobalKeyLifecyclePhase, GlobalKeyLifecycleTrace,
    debug_children_have_duplicate_keys, debug_items_have_duplicate_keys,
};
mod object_keys;
pub use object_keys::GlobalObjectKey;
mod interaction;
mod invariants;
mod layout;
mod layout_error;
mod painting;
mod pan_zoom;
pub(crate) mod password_echo;
mod scroll_contacts;
pub(crate) use painting::image_picture_bounds;
mod custom_painter_repaints;
mod property_updates;
mod raw_input;
mod reconciliation;
mod rendering;
mod retained;
mod retained_state;
mod sliver_layer_scopes;
pub(crate) use retained_state::{RetainedSlot, RetainedState};
mod selection_events;
mod selection_order;
mod semantics;
mod specs;
mod text;
pub use text::FloatingCaretGeometry;
pub use text::{TextEditingCallback, TextEditingCallbackError};
mod values;
mod widget;

pub(crate) use context::LayoutBuilderCallback;
pub(crate) use context::MediaQueryTextScale;
pub use context::building_element;
#[cfg(debug_assertions)]
pub use context::building_epoch;
pub use context::{
    BuildContext, DisposableBuildContext, DisposableBuildContextError, InheritedScopeValue,
    RawGestureLayoutError, debug_check_has_media_query, debug_check_has_table,
    debug_check_has_widgets_localizations,
};
pub(crate) use context::{missing_media_query, missing_widgets_localizations};
pub use descriptors::*;
pub use specs::{
    AnimationRetargetBridge, ButtonSpec, ExplicitSemantics, FrameDelegate, FrameGeometry,
    FrameTick, RasterSourceEffects, TextFieldSpec,
};
pub(crate) use specs::{
    ChildLayoutMode, DecorationHitGeometry, DirectionRequirement, GestureSemanticPolicy,
};
pub(crate) use specs::{RebuildWhen, WidgetKind};
use specs::{SemanticCallbacks, SemanticProperties};

use semantics::widget_text;
pub(crate) use widget::WidgetType;
use widget::{
    fractional_constraints, physical_scroll_offset, scroll_constraints, scroll_delta_for_axis,
    scroll_size, scroll_translation, scroll_viewport_extent, sliver_anchor, sliver_mirror_origin,
    sliver_precision_origin, sliver_scroll_translation, sliver_viewport_size,
    unconstrained_constraints,
};

pub use flex_overflow::{ConstraintOverflowDiagnostic, FlexOverflowDiagnostic};
#[doc(hidden)]
pub use invariants::{InvariantCategory, InvariantViolation};
pub use layout_error::{LayoutError, WidgetSite};
#[cfg(debug_assertions)]
mod debug_clip_shapes;
mod debug_dumps;
pub use debug_dumps::DebugViewDescription;
#[cfg(debug_assertions)]
mod debug_focus_boxes;
#[cfg(debug_assertions)]
mod debug_overflow_indicator;
mod image_paint_diagnostics;
pub use image_paint_diagnostics::{
    DEFAULT_DEBUG_IMAGE_OVERHEAD_ALLOWANCE, DebugOversizedImages, ImagePaintObserver,
    ImagePaintSizeInfo, OversizedImageObserver, OversizedImageWarning,
};
pub use painting::{PointerHitTest, SliverPaddingHit};
pub use rendering::{image_fit_rects, image_repeat_destinations, render_kind};
pub use values::*;
pub use widget::{CreationSite, Widget};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    pub mounts: u64,
    pub unmounts: u64,
    pub rebuilds: u64,
    pub layouts: u64,
    /// Debug layouts with overflow in an unclipped ConstraintsTransformBox.
    pub unclipped_constraint_overflows: u64,
    pub paints: u64,
    pub composites: u64,
    pub scroll_events: u64,
    pub scroll_offset_updates: u64,
    pub animation_ticks: u64,
    pub lazy_layouts: u64,
    pub items_built: u64,
    pub items_mounted: u64,
    pub items_unmounted: u64,
    pub items_reused: u64,
    /// Reconciliation prefix/suffix fast-path hits (children matched in place
    /// without entering the keyed middle-diff).
    pub reconciliation_fast_paths: u64,
    // Task 15 structural breakdown. All cheap monotonic counters.
    /// `reconcile_children` invocations that reached scanning (parent changed).
    pub child_list_scans: u64,
    /// Child updates skipped because the retained element already equaled the
    /// desired widget (the unchanged-subtree bailout).
    pub identical_child_bailouts: u64,
    /// Widget type comparisons performed during compatibility checks.
    pub widget_type_comparisons: u64,
    /// Key comparisons performed during compatibility checks and lookups.
    pub key_comparisons: u64,
    /// Full widget configuration equality checks (deep ==).
    pub config_comparisons: u64,
    /// Descriptors visited by key-topology prevalidation (mount and
    /// update entry checks). Exactly one linear pass per validated
    /// subtree — never per level of a later descent.
    pub prevalidation_visits: u64,
    /// Descriptors visited by key-topology prevalidation (mount and
    /// update entry checks). Exactly one linear pass per validated
    /// subtree — never per level of a later descent.
    /// Old-key maps built for keyed middle ranges.
    pub key_maps_built: u64,
    /// Entries inserted into those key maps.
    pub key_map_entries: u64,
    /// Keyed lookups against those maps.
    pub key_lookups: u64,
    /// Chunk visits, slot inspections, and candidate rows in extent transfer.
    /// Candidate rows additionally use logarithmic extent-index lookups.
    pub transfer_probes: u64,
    /// New elements mounted during reconciliation.
    pub elements_created: u64,
    /// Existing elements reused (compatible match) during reconciliation.
    pub elements_reused: u64,
    /// Elements unmounted during reconciliation.
    pub elements_removed: u64,
    /// Reused elements whose position changed relative to the previous list.
    pub elements_moved: u64,
    /// Every invalidation request (before deduplication).
    pub dirty_requests: u64,
    /// Requests that transitioned a retained object into a dirty state.
    pub dirty_queue_insertions: u64,
    /// Requests coalesced because the target was already dirty.
    pub dirty_queue_deduplicated: u64,
    /// LAYOUT passes skipped because constraints were unchanged.
    pub layout_cache_hits: u64,
    /// Retained display lists kept without recording: one per clean render
    /// object the paint pass visited, and one per clean subtree it skipped.
    pub display_lists_reused: u64,
    /// Render objects the paint pass entered. Only nodes on a path to a
    /// pending paint are entered, so a frame with nothing to paint adds none.
    pub paint_visits: u64,
    /// Compositor-only mutations (transform/opacity/effect) that skipped
    /// BUILD/LAYOUT/PAINT entirely.
    pub compositor_only_updates: u64,
    /// Semantic nodes a semantics pass re-collected into the retained graph.
    /// A targeted update re-collects only the dirty node's boundary path.
    pub semantics_nodes_assembled: u64,
    /// Elements a semantics pass entered. Only elements on a path to a
    /// marked one are entered below a kept child list, so changing one
    /// child's text adds its path, not its siblings.
    pub semantics_visits: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeneratedChildIdentity {
    Sliver(String),
    Advanced(String),
    LayoutBuilder,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TreeError {
    #[error("a warm-up frame owns this UI thread; finish it before drawing another runtime")]
    WarmUpFrameInProgress,
    #[error("element {0:?} is not mounted")]
    MissingElement(ElementId),
    /// The named traversal edge points under its own physical subtree.
    #[error(
        "The traversalParent {parent_index} cannot be the child of the traversalChild {child_index} in hit-test order",
        parent_index = .parent.0.index(),
        child_index = .child.0.index()
    )]
    InvalidSemanticTraversalParent { parent: ElementId, child: ElementId },
    /// A published expandable node is inconsistent with its offered actions.
    #[error("{reason}")]
    InvalidExpandableSemantics {
        element: ElementId,
        reason: &'static str,
    },
    #[error(transparent)]
    DuplicateChildSemanticsConfiguration(
        #[from] incular_semantics::DuplicateChildSemanticsConfiguration,
    ),
    #[error("the child semantics delegate returned a configuration that was not supplied to it")]
    ForeignChildSemanticsConfiguration,
    #[error("the source and destination are not in the same render tree")]
    UnrelatedRenderTrees,
    #[error("the element transform includes perspective; use the paint matrix or point conversion")]
    NonAffineElementTransform,
    #[error("{}", global_keys::format_duplicate_sibling_key(.key, *.parent, .parent_description.as_deref()))]
    DuplicateKey {
        key: Key,
        parent: Option<ElementId>,
        /// Description of the incoming parent, even before it has an element.
        parent_description: Option<Box<str>>,
    },
    /// Two widgets carry the same [`GlobalKey`] in one build. Flutter
    /// reports the same as a duplicate `GlobalKey` in the widget tree.
    #[error("{}", global_keys::format_duplicate_global_key(.key, .parents.as_deref()))]
    DuplicateGlobalKey {
        key: Key,
        /// Immediate owners of both declarations when known.
        parents: Option<Box<[String; 2]>>,
    },
    /// One controller cannot drive two mounted overlay portals, even in distinct views.
    #[error(
        "Failed to attach OverlayPortalController at {attempted:?}. It is already attached to {owner:?} in widget tree {owner_tree}."
    )]
    DuplicateOverlayPortalController {
        owner_tree: u64,
        owner: ElementId,
        attempted: ElementId,
    },
    /// A second live viewport attempted to attach a scroll controller
    /// that already drives another viewport. One offset/extent record
    /// cannot silently stand for unrelated viewports: the owner keeps its
    /// geometry, and the newcomer fails here before overwriting anything.
    /// Carries the owning tree (always) with its viewport element when
    /// the owner lives in this tree, plus the rejected element here.
    /// Cloned handles are the same controller (never a second
    /// attachment); read-only coordination such as scrollbars never
    /// claims.
    #[error(
        "scroll controller already drives tree-{owner_tree} viewport {owner:?}: \
         refusing second live attachment at {attempted:?} \
         (detach or unmount the first viewport, or use a separate controller)"
    )]
    DuplicateScrollAttachment {
        owner_tree: u64,
        owner: Option<ElementId>,
        attempted: ElementId,
    },
    #[error("generated child {child:?} for owner {owner:?} is invalid: {source}")]
    InvalidGeneratedChild {
        owner: ElementId,
        child: GeneratedChildIdentity,
        #[source]
        source: Box<TreeError>,
    },
    #[doc(hidden)]
    #[error("{widget} was given unbounded {dimension} during layout")]
    UnboundedPreviewLayout {
        widget: &'static str,
        dimension: &'static str,
    },
    #[doc(hidden)]
    #[error("{0}")]
    PreviewLayoutCallback(String),
    /// A widget could not be laid out: which one, where it was written, what
    /// it received and how to fix it. [`Self::cause`] has the bare problem.
    #[error(transparent)]
    Layout(Box<LayoutError>),
    /// A scroll view fills an axis that has no limit.
    #[error(transparent)]
    UnboundedViewport(incular_rendering::ViewportConstraintError),
    /// A structured render layout diagnostic with summary, description, and hints.
    #[error(transparent)]
    LayoutDiagnostics(incular_core::FlutterError),
    #[error("invalid {widget} configuration: {reason}")]
    InvalidWidgetConfiguration {
        widget: &'static str,
        reason: String,
    },
    /// A follower cannot depend on a leader inside its own subtree.
    #[error("LeaderLayer anchor must come before FollowerLayer in paint order")]
    LeaderAfterFollower,
    /// A debug frame ended with two attached leaders on one link.
    #[error("Multiple LeaderLayers still use the same LayerLink after the frame")]
    DuplicateLeaderLink,
    /// A debug Flex layout cannot distribute remaining space if its parent
    /// leaves the main axis unbounded.
    #[error(
        "RenderFlex children have non-zero flex but incoming {dimension} constraints are unbounded \
         (first affected child: {child_index}).\nSee also: Constrain the flex to a finite {dimension}, \
         or shrink-wrap with MainAxisSize::Min and give each flexible child FlexFit::Loose."
    )]
    UnboundedFlex {
        dimension: &'static str,
        render: RenderObjectId,
        child_index: usize,
    },
    /// A widget needs a text direction but neither it nor any ancestor
    /// [`Directionality`](crate::Directionality) supplies one.
    ///
    /// Flutter has no ambient default direction either: `Directionality.of`
    /// fails (always), and layout widgets such as `Row` assert in debug builds
    /// that a direction exists whenever their layout order depends on it.
    /// Wrap the subtree in `Directionality`, or give the widget an explicit
    /// `text_direction`.
    #[error(
        "no Directionality ancestor found for {widget}: {reason}; wrap the subtree in \
         a `Directionality` or pass an explicit text direction"
    )]
    MissingDirectionality {
        /// The widget (or render behaviour) that requires the direction.
        widget: &'static str,
        /// Why a direction is required in this configuration.
        reason: &'static str,
    },
    /// No live window record matched the requested window identity.
    #[error("window is not mounted")]
    WindowUnknown,
}

impl TreeError {
    /// The problem itself, without the widget it happened in.
    #[must_use]
    pub fn cause(&self) -> &Self {
        match self {
            Self::Layout(error) => &error.cause,
            _ => self,
        }
    }

    /// [`Self::cause`], by value.
    #[must_use]
    pub fn into_cause(self) -> Self {
        match self {
            Self::Layout(error) => error.cause,
            _ => self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum AdvancedChildKey {
    Wheel(usize),
    SignedWheel(i64),
    TwoDimensional(ChildVicinity),
    Sheet,
}

/// The children of an element or render node. Most have one or two, which
/// need no allocation of their own.
pub(crate) type ChildIds<T> = smallvec::SmallVec<[T; 2]>;

/// Makes `children` hold just `ids`, with no places to spare.
fn assign_child_ids<T: Copy>(children: &mut ChildIds<T>, ids: &[T]) {
    if ids.len() <= children.inline_size() {
        *children = ChildIds::from_slice(ids);
    } else {
        children.clear();
        children.reserve_exact(ids.len());
        children.extend_from_slice(ids);
    }
}

pub struct Element {
    pub parent: Option<ElementId>,
    pub(crate) children: ChildIds<ElementId>,
    pub widget: Widget,
    pub render: RenderObjectId,
    pub dirty: DirtyFlags,
    scrolling_state: Option<Box<ElementScrollingState>>,
    auxiliary_state: Option<Box<ElementAuxiliaryState>>,
    /// What the child of a layout builder was built from, for a builder that
    /// depends on constraints or has a revision. Every component is a
    /// builder, and most need only [`ElementFlags::BUILDER_CURRENT`].
    builder_state: Option<Box<LayoutBuilderState>>,
    /// Dependency owner used while this element materializes a builder.
    build_context: DependencyContext,
    /// Separate dependency owner used by render lowering so rebuilding a
    /// LayoutBuilder cannot erase dependencies observed by a retained render
    /// object (for example DefaultTextStyle).
    render_context: DependencyContext,
    /// Environment supplied directly by this element, if any. The value lives
    /// in the retained BuildContext environment rather than an ambient stack.
    environment_override: Option<Box<InheritedScopeValue>>,
    /// Whether this element cuts off all environments installed above it.
    environment_boundary: bool,
    flags: ElementFlags,
    /// Which [`TrackedElements`] indexes hold this element, one bit each.
    tracked: u32,
    /// DevTools-only instrumentation. Zero cost in production builds.
    #[cfg(feature = "devtools")]
    pub dev: ElementDevData,
}

bitflags::bitflags! {
    /// What an [`Element`] remembers in one bit each.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct ElementFlags: u8 {
        /// The child of a layout builder is built and not stale.
        const BUILDER_CURRENT = 1 << 0;
        /// A retained Focus attempts autofocus once per attachment.
        const DID_AUTOFOCUS = 1 << 1;
        /// An element below was updated on its own, or did not finish an
        /// update: the description held here no longer says what it shows.
        const DESCRIBED_APART = 1 << 2;
    }
}

#[derive(Default)]
struct ElementScrollingState {
    restoration: Option<Box<ViewportRestorationBinding>>,
    /// Parallel to `children` for a sliver viewport. IDs are viewport-scoped
    /// and remain stable while the cache window moves.
    sliver_child_ids: Vec<SliverChildId>,
    /// [`crate::scrolling::sliver_paint_slots`] of `sliver_child_ids`, kept
    /// with them: pointer hit tests, paint and child syncs all read it, and
    /// deriving it scans every child.
    sliver_paint_slots: Option<Box<[usize]>>,
    /// Parallel to `children` for a sliver viewport. This is separate from
    /// the retained identity because reorderable and grid slivers may use a
    /// stable row/item ID while their accessibility position is different.
    sliver_child_semantic_indices: Vec<Option<usize>>,
    /// Pinned children are painted above normal flow children while logical
    /// accessibility order remains unchanged.
    sliver_overlay_ids: FastHashSet<SliverChildId>,
    sliver_layer_scopes: Option<Box<crate::tree::sliver_layer_scopes::SliverLayerScopes>>,
    /// Stable identities for lazily materialized advanced-scrolling children.
    advanced_child_keys: Vec<AdvancedChildKey>,
    sliver_delegate_revision: u64,
    sliver_scroll_revision: u64,
    packed_grids: Option<Box<PackedGridColumns>>,
    /// Offset used by the last completed sliver layout.
    sliver_layout_offset: Option<f32>,
    scoped_media_rows: Option<Box<SliverScopedMediaRows>>,
    /// Last consumed wheel-controller revision, mirroring
    /// `sliver_scroll_revision`.
    wheel_scroll_revision: u64,
}

impl ElementScrollingState {
    /// Replaces the sliver ids and the paint order derived from them.
    fn set_sliver_child_ids(&mut self, ids: Vec<SliverChildId>) {
        self.sliver_paint_slots = crate::scrolling::sliver_paint_slots(&ids);
        self.sliver_child_ids = ids;
    }

    fn clear_sliver_child_ids(&mut self) {
        self.sliver_child_ids.clear();
        self.sliver_paint_slots = None;
    }

    fn remove_sliver_child_id(&mut self, position: usize) {
        self.sliver_child_ids.remove(position);
        self.sliver_paint_slots = crate::scrolling::sliver_paint_slots(&self.sliver_child_ids);
    }
}

/// Full scope paths and physical column counts for packed grids. Reuse
/// both buffers so ordinary scrolling does not allocate a reflow journal.
#[derive(Default)]
struct PackedGridColumns {
    last: Vec<crate::scrolling::PackedGridReport>,
    scratch: Vec<crate::scrolling::PackedGridReport>,
}

/// Owns only the binding installed by this viewport, not one supplied by a
/// controller elsewhere. Clearing or unmounting does not erase saved data.
struct ViewportRestorationBinding {
    scope: incular_core::RestorationScope,
    controller: ScrollController,
    key: incular_core::RestorationKey,
    page_fraction: Option<f32>,
}

impl Drop for ViewportRestorationBinding {
    fn drop(&mut self) {
        self.controller
            .unbind_restoration_if(&self.scope, &self.key);
    }
}

/// Retains transparent MediaQuery wrappers while lazy rows stay materialized.
struct SliverScopedMediaRows {
    axis: Axis,
    sweep: bool,
    descriptors: FastHashMap<SliverChildId, ScopedMediaRow>,
}

struct ScopedMediaRow {
    unscoped: Widget,
    scoped: Widget,
    seen: bool,
}

/// A scroll view's overscroll indicator with the subscription that feeds it.
/// Dropping the registration unsubscribes from the controller.
struct OverscrollIndicatorRegistration {
    indicator: Rc<ScrollOverscrollIndicator>,
    /// The controller subscribed to; a swapped controller resubscribes.
    controller: incular_scroll::ScrollController,
    _subscription: ScrollNotificationSubscription,
}

/// A child's inherited IndexedStack branch, separate from its render and key.
struct IndexedVisibilityBinding {
    stack: ElementId,
    build: DependencyContext,
    render: DependencyContext,
    visible: bool,
}

/// Independent, uncommon element state. A notification listener, text field or
/// layout builder can coexist with scrolling state without enlarging every node.
#[derive(Default)]
struct ElementAuxiliaryState {
    last_visible_content_sensitivity: Option<incular_config::ContentSensitivity>,
    /// RAII registrations are rebuilt after layout so lazy children are included.
    notification_subscriptions: Vec<ScrollNotificationSubscription>,
    /// The overscroll indicator of a scroll view that paints one, fed by its own
    /// notifications and kept apart from the notification listeners above.
    overscroll_indicator: Option<OverscrollIndicatorRegistration>,
    /// Horizontal then vertical. Desktop and undecorated grids allocate no pair.
    grid_overscroll_indicators: Option<Box<[Option<OverscrollIndicatorRegistration>; 2]>>,
    action_listener_registrations: Option<incular_gestures::ActionListenerRegistrations>,
    /// Boxed, like the failure below: every row of a lazy list has auxiliary
    /// state, and almost none is an editor or a failed preview.
    editor: Option<Box<EditorState>>,
    dependency_effect: Option<Box<DependencyEffectState>>,
    preview_layout_failure: Option<Box<crate::widget_previews::PreviewLayoutFailure>>,
    indexed_visibility: Option<Box<IndexedVisibilityBinding>>,
    implicit_keep_alive: Option<crate::advanced_slivers::ImplicitAutomaticKeepAlive>,
    /// Tracked only while debug allocation observers exist at mount time.
    #[cfg(debug_assertions)]
    allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

/// What a text field subscribed to and learned about its text.
#[derive(Default)]
struct EditorState {
    edit_transform_subscription: Option<incular_core::reactivity::Subscription>,
    edit_changed_subscription: Option<incular_text::TextEditingSubscription>,
    /// Spell checks of user edits (Flutter `_performSpellCheck`).
    spell_check_subscription: Option<incular_text::TextEditingSubscription>,
    /// The latest spell check results of a text field (Flutter's
    /// `EditableTextState.spellCheckResults`).
    spell_check_session: Option<Rc<crate::spell_check::SpellCheckSession>>,
    native_spell_checker: Option<Rc<dyn incular_platform::SpellCheckService>>,
    spell_check_refresh_on_enable: bool,
    #[cfg(debug_assertions)]
    unavailable_spell_check_notice: Option<Rc<()>>,
}

/// What the current child of a layout builder was built from.
struct LayoutBuilderState {
    constraints: Constraints,
    revision: u64,
}

struct DependencyEffectState {
    context: DependencyContext,
    pending: bool,
}

impl Element {
    fn scrolling_state_mut(&mut self) -> &mut ElementScrollingState {
        self.scrolling_state
            .get_or_insert_with(|| Box::new(ElementScrollingState::default()))
    }

    fn auxiliary_state_mut(&mut self) -> &mut ElementAuxiliaryState {
        self.auxiliary_state
            .get_or_insert_with(|| Box::new(ElementAuxiliaryState::default()))
    }

    fn editor_state(&self) -> Option<&EditorState> {
        self.auxiliary_state.as_ref()?.editor.as_deref()
    }

    /// The editor state if there is any; [`Self::editor_state_mut`] creates it.
    fn existing_editor_state_mut(&mut self) -> Option<&mut EditorState> {
        self.auxiliary_state.as_mut()?.editor.as_deref_mut()
    }

    fn editor_state_mut(&mut self) -> &mut EditorState {
        self.auxiliary_state_mut()
            .editor
            .get_or_insert_with(Box::default)
    }

    /// Whether an overscroll indicator of this scroll view is animating.
    fn overscroll_animating(&self) -> bool {
        self.auxiliary_state.as_ref().is_some_and(|state| {
            let grid = state.grid_overscroll_indicators.iter();
            state
                .overscroll_indicator
                .iter()
                .chain(grid.flat_map(|pair| pair.iter().flatten()))
                .any(|registration| registration.indicator.is_animating())
        })
    }

    fn reset_layout_builder_state(&mut self) {
        if self.layout_builder_current() || self.builder_state.is_some() {
            LAYOUT_BUILDER_RESETS.set(LAYOUT_BUILDER_RESETS.get().wrapping_add(1));
        }
        self.flags.remove(ElementFlags::BUILDER_CURRENT);
        if let Some(state) = self.builder_state.as_mut() {
            state.revision = 0;
        }
        if let Some(state) = self.auxiliary_state.as_mut() {
            state.preview_layout_failure = None;
        }
    }

    /// Makes the next layout build the child again, at the same revision.
    fn expire_layout_builder_child(&mut self) {
        self.flags.remove(ElementFlags::BUILDER_CURRENT);
    }

    /// Records what the child just built came from.
    fn set_layout_builder_built(&mut self, built: LayoutBuilderState, constraint_dependent: bool) {
        self.flags.insert(ElementFlags::BUILDER_CURRENT);
        if !constraint_dependent && built.revision == 0 && self.builder_state.is_none() {
            return;
        }
        match &mut self.builder_state {
            Some(state) => **state = built,
            state => *state = Some(Box::new(built)),
        }
    }

    /// Whether a layout builder has built its child and nothing but the
    /// constraints or its revision can have made that stale.
    fn layout_builder_current(&self) -> bool {
        self.flags.contains(ElementFlags::BUILDER_CURRENT)
    }

    /// Whether a builder that depends on constraints built its current child
    /// for `constraints`.
    fn layout_builder_built_for(&self, constraints: Constraints) -> bool {
        self.layout_builder_current()
            && self
                .builder_state
                .as_ref()
                .is_some_and(|state| state.constraints == constraints)
    }

    fn layout_builder_revision(&self) -> u64 {
        self.builder_state
            .as_ref()
            .map_or(0, |state| state.revision)
    }

    fn sliver_child_ids(&self) -> &[SliverChildId] {
        self.scrolling_state
            .as_ref()
            .map_or(&[], |state| &state.sliver_child_ids)
    }

    /// Paint order of a sliver viewport's children under `order`, as slots
    /// into `children`; `None` when they paint in child order.
    fn sliver_paint_slots(&self, order: crate::scrolling::SliverPaintOrder) -> Option<&[usize]> {
        if order == crate::scrolling::SliverPaintOrder::LastIsTop {
            return None;
        }
        let state = self.scrolling_state.as_ref()?;
        debug_assert_eq!(
            state.sliver_paint_slots,
            crate::scrolling::sliver_paint_slots(&state.sliver_child_ids),
            "sliver paint slots are kept with the ids they order"
        );
        state.sliver_paint_slots.as_deref()
    }

    fn sliver_child_semantic_indices(&self) -> &[Option<usize>] {
        self.scrolling_state
            .as_ref()
            .map_or(&[], |state| &state.sliver_child_semantic_indices)
    }

    fn advanced_child_keys(&self) -> &[AdvancedChildKey] {
        self.scrolling_state
            .as_ref()
            .map_or(&[], |state| &state.advanced_child_keys)
    }

    fn sliver_overlay_ids(&self) -> Option<&FastHashSet<SliverChildId>> {
        self.scrolling_state
            .as_ref()
            .map(|state| &state.sliver_overlay_ids)
    }

    fn sliver_delegate_revision(&self) -> u64 {
        self.scrolling_state
            .as_ref()
            .map_or(0, |state| state.sliver_delegate_revision)
    }

    fn sliver_scroll_revision(&self) -> u64 {
        self.scrolling_state
            .as_ref()
            .map_or(0, |state| state.sliver_scroll_revision)
    }

    fn wheel_scroll_revision(&self) -> u64 {
        self.scrolling_state
            .as_ref()
            .map_or(0, |state| state.wheel_scroll_revision)
    }
}

/// Per-element counters and the latest invalidation cause, captured only
/// while the `devtools` feature is enabled.
#[cfg(feature = "devtools")]
#[derive(Default, Clone, Debug)]
pub struct ElementDevData {
    pub builds: u64,
    pub layouts: u64,
    pub paints: u64,
    pub composites: u64,
    pub semantic_updates: u64,
    /// Monotonic per-node content revision for incremental tree deltas.
    pub revision: u64,
    pub last_cause: Option<InvalidationCause>,
    /// Small ordered cause set coalesced until the next observed build. This
    /// avoids inventing a single winner when several real invalidations land
    /// before a frame.
    pub invalidation_causes: Vec<InvalidationCause>,
    /// Structured, bounded configuration change set for Why Did This Rebuild.
    pub property_changes: Vec<incular_devtools_protocol::PropertyChange>,
    pub layout_history: Vec<LayoutHistoryRecord>,
    pub layout_reason: Option<String>,
    pub paint_reason: Option<String>,
    pub composite_reason: Option<String>,
}

#[cfg(feature = "devtools")]
#[derive(Clone, Debug)]
pub struct LayoutHistoryRecord {
    pub sequence: u64,
    pub old_constraints: Option<Constraints>,
    pub new_constraints: Constraints,
    pub old_size: Size,
    pub new_size: Size,
    pub cause: Option<String>,
}

/// Why an element last entered BUILD. Recorded by the runtime at the exact
/// invalidation sites; retained bounded summaries only.
#[cfg(feature = "devtools")]
#[derive(Clone, Debug)]
pub enum InvalidationCause {
    Signal {
        id: u64,
        name: Option<String>,
        old: Option<String>,
        new: Option<String>,
    },
    ParentReconciliation,
    WidgetConfigurationChanged,
    EnvironmentChanged,
    LocaleChanged,
    WindowMetricsChanged,
    ConstraintsChanged,
    Animation,
    TaskCompletion,
    Navigation,
    Restoration,
    Manual,
    Mounted,
}

#[cfg(feature = "devtools")]
impl InvalidationCause {
    pub fn summary(&self) -> String {
        match self {
            Self::Signal { name, .. } => {
                format!("Signal {}", name.as_deref().unwrap_or("<unnamed>"))
            }
            Self::ParentReconciliation => "parent reconciliation".into(),
            Self::WidgetConfigurationChanged => "widget changed".into(),
            Self::EnvironmentChanged => "environment".into(),
            Self::LocaleChanged => "locale".into(),
            Self::WindowMetricsChanged => "window metrics".into(),
            Self::ConstraintsChanged => "constraints".into(),
            Self::Animation => "animation".into(),
            Self::TaskCompletion => "task completion".into(),
            Self::Navigation => "navigation".into(),
            Self::Restoration => "restoration".into(),
            Self::Manual => "manual invalidation".into(),
            Self::Mounted => "mounted".into(),
        }
    }
}
/// States of Flutter visibility that have different child wrapper identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum VisibilityRetentionTopology {
    MaintainedSize,
    Offstage,
    OffstageWithTickerGate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HiddenLayout {
    Offstage,
    PreserveSpace,
    SkipMeasure,
}

/// Receives a child's laid-out size. Framework widgets use it the way
/// Flutter's read `RenderBox.size` through a `GlobalKey`; it only records the
/// size and must not rebuild synchronously.
#[derive(Clone)]
#[doc(hidden)]
pub struct SizeObserver(pub(crate) Rc<dyn Fn(Size)>);

impl std::fmt::Debug for SizeObserver {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SizeObserver(..)")
    }
}

impl PartialEq for SizeObserver {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Policy for an already-retained child. Removal is resolved before lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HiddenVisibility {
    pub layout: HiddenLayout,
    pub animation: bool,
    pub semantics: bool,
    pub interactivity: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextFieldRender {
    pub(crate) controller: TextEditingController,
    pub(crate) literal_spans: Option<Arc<EditableLiteralSpans>>,
    pub(crate) inline: Option<InlinePlaceholders>,
    pub(crate) has_editable_overlays: bool,
    pub(crate) desired: Size,
    pub(crate) style: TextStyle,
    pub(crate) input_font_size: Option<f32>,
    pub(crate) strut: Option<Box<StrutStyle>>,
    pub(crate) placeholder: String,
    pub(crate) placeholder_color: Color,
    pub(crate) focused_border: Option<(incular_rendering::Border, f32)>,
    pub(crate) focused_border_outset: incular_config::EdgeInsets,
    pub(crate) content_padding: incular_config::EdgeInsets,
    pub(crate) clip_behavior: incular_config::Clip,
    pub(crate) fixed_scroll_offset: Option<f32>,
    pub(crate) scroll_controller: Option<incular_scroll::ScrollController>,
    pub(crate) scroll_physics: Option<incular_scroll::ScrollPhysics>,
    pub(crate) allow_implicit_caret_scrolling: bool,
    pub(crate) multiline: bool,
    pub(crate) center_single_line: bool,
    pub(crate) min_lines: Option<usize>,
    pub(crate) max_lines: Option<usize>,
    pub(crate) expands: bool,
    pub(crate) force_line: bool,
    pub(crate) text_width_basis: incular_text::TextWidthBasis,
    pub(crate) text_height_behavior: Option<TextHeightBehavior>,
    pub(crate) text_align: TextAlign,
    pub(crate) text_direction: TextDirection,
    pub(crate) enabled: bool,
    pub(crate) read_only: bool,
    pub(crate) obscure_text: bool,
    pub(crate) obscuring_character: char,
    pub(crate) cursor_width: f32,
    pub(crate) cursor_height: Option<f32>,
    pub(crate) cursor_radius: f32,
    pub(crate) cursor_opacity_animates: bool,
    pub(crate) show_cursor: bool,
    pub(crate) paint_cursor_above_text: bool,
    pub(crate) painters: Option<Rc<crate::editable_paint::EditorPainters>>,
    pub(crate) selection_handle_links: Option<Rc<[incular_rendering::LayerLink; 2]>>,
    pub(crate) cursor_color: Color,
    pub(crate) background_cursor_color: Option<Color>,
    pub(crate) selection_color: Option<Color>,
    pub(crate) selection_height_style: incular_text::BoxHeightStyle,
    pub(crate) selection_width_style: incular_text::BoxWidthStyle,
    pub(crate) autocorrection_text_rect_color: Option<Color>,
    pub(crate) spell_check_selection_color: Option<Color>,
    /// The resolved misspelled style while spell checking runs (Flutter's
    /// `misspelledTextStyle` of an enabled configuration with a service).
    pub(crate) misspelled_text_style: Option<TextStyle>,
    pub(crate) paragraph_layout: bool,
}

/// A compact paragraph policy so adding a width basis does not grow every
/// retained render descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParagraphWidthPolicy {
    WrapParent,
    WrapLongestLine,
    NoWrapParent,
    NoWrapLongestLine,
}

impl ParagraphWidthPolicy {
    pub(crate) fn new(wrap: bool, basis: incular_text::TextWidthBasis) -> Self {
        use incular_text::TextWidthBasis;
        match (wrap, basis) {
            (true, TextWidthBasis::Parent) => Self::WrapParent,
            (true, TextWidthBasis::LongestLine) => Self::WrapLongestLine,
            (false, TextWidthBasis::Parent) => Self::NoWrapParent,
            (false, TextWidthBasis::LongestLine) => Self::NoWrapLongestLine,
        }
    }

    pub fn soft_wrap(self) -> bool {
        matches!(self, Self::WrapParent | Self::WrapLongestLine)
    }

    pub fn basis(self) -> incular_text::TextWidthBasis {
        match self {
            Self::WrapParent | Self::NoWrapParent => incular_text::TextWidthBasis::Parent,
            Self::WrapLongestLine | Self::NoWrapLongestLine => {
                incular_text::TextWidthBasis::LongestLine
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RenderKind {
    Box {
        desired: Size,
        color: Color,
    },
    Shape {
        path: Arc<Path>,
        fill: Option<Brush>,
        stroke: Option<Box<(Brush, Stroke)>>,
        desired: Size,
    },
    CustomPaint {
        desired: Option<Size>,
        drawing: Option<Rc<crate::painting_effects::FixedDrawing>>,
        painter: Option<crate::painting_effects::PainterDelegate>,
        foreground_painter: Option<crate::painting_effects::PainterDelegate>,
        /// Which render child is the widget's child, which sets the size. The
        /// others are semantic regions of the painters.
        child: Option<u8>,
    },
    Colored {
        color: crate::BoxColor,
        is_anti_alias: bool,
    },
    Decorated {
        desired: Option<Size>,
        background: Option<Brush>,
        border: Option<Border>,
        radius: CornerRadii,
        paint_position: crate::DecorationPosition,
        has_content: bool,
        has_paint_child: bool,
        /// Flutter BoxDecoration's opaque inside outline covers this inset.
        background_inset: f32,
    },
    Banner {
        message: String,
        text_direction: TextDirection,
        location: crate::utilities::BannerLocation,
        layout_direction: TextDirection,
        color: Color,
        text_style: Box<TextStyle>,
        shadow: BoxShadow,
    },
    Button {
        desired: Size,
        color: Color,
        hover_color: Option<Color>,
        pressed_color: Option<Color>,
        focused_color: Option<Color>,
        disabled_color: Option<Color>,
        border_radius: CornerRadii,
        enabled: bool,
        focusable_when_disabled: bool,
    },
    Padding {
        padding: EdgeInsets,
    },
    Constrained {
        constraints: Constraints,
        fill_axes: (bool, bool),
    },
    Limited {
        max_width: f32,
        max_height: f32,
    },
    Overflow {
        min_width: Option<f32>,
        max_width: Option<f32>,
        min_height: Option<f32>,
        max_height: Option<f32>,
        alignment: Alignment,
        fit: OverflowBoxFit,
    },
    SizedOverflow {
        size: Size,
        alignment: Alignment,
    },
    Unconstrained {
        constrained_axis: Option<Axis>,
        alignment: Alignment,
        transform: Option<ConstraintMapper>,
        clip_behavior: Clip,
    },
    ProxyLayout {
        mode: ChildLayoutMode,
    },
    Fractional {
        width_factor: Option<f32>,
        height_factor: Option<f32>,
        alignment: Alignment,
    },
    Baseline {
        baseline: f32,
        baseline_type: incular_text::TextBaseline,
    },
    RepaintBoundary,
    ConditionalRepaintBoundary {
        enabled: bool,
    },
    AnimationTicker {
        controller: AnimationController,
        auto_start: bool,
        repeat: Option<bool>,
        revision: Rc<Cell<u64>>,
        retarget: Option<AnimationRetargetBridge>,
        frame: Option<FrameDelegate>,
    },
    Gesture,
    Align {
        alignment: Alignment,
        width_factor: Option<f32>,
        height_factor: Option<f32>,
    },
    Flex {
        flex: incular_layout::Flex,
        clip_behavior: Clip,
        text_baseline: Option<incular_text::TextBaseline>,
    },
    Flexible {
        flex: u32,
        fit: incular_config::FlexFit,
        is_expanded: bool,
    },
    ListBody {
        direction: AxisDirection,
    },
    OverflowBar {
        spacing: f32,
        overflow_spacing: f32,
        overflow_alignment: WrapCrossAlignment,
        alignment: Option<MainAxisAlignment>,
        overflow_direction: VerticalDirection,
        text_direction: TextDirection,
    },
    Wrap {
        wrap: incular_layout::Wrap,
        clip_behavior: Clip,
    },
    Table {
        columns: usize,
        column_spacing: f32,
        row_spacing: f32,
        column_widths: Vec<(usize, incular_layout::TableColumnWidth)>,
        default_column_width: incular_layout::TableColumnWidth,
        border: Option<Rc<crate::TableBorder>>,
        default_vertical_alignment: incular_layout::TableCellVerticalAlignment,
        text_direction: TextDirection,
        text_baseline: Option<incular_text::TextBaseline>,
        row_decoration_slots: Option<Rc<Vec<usize>>>,
        sparse_grid: Option<Rc<crate::layout::table::SparseTableGrid>>,
    },
    Stack {
        stack: incular_layout::Stack,
    },
    CustomLayout {
        delegate: crate::custom_layout::CustomLayoutDelegate,
    },
    LayoutId {
        id: crate::custom_layout::LayoutChildId,
    },
    Positioned {
        left: Option<f32>,
        top: Option<f32>,
        right: Option<f32>,
        bottom: Option<f32>,
        width: Option<f32>,
        height: Option<f32>,
    },
    IndexedStack {
        alignment: Alignment,
        index: Option<usize>,
        fit: StackFit,
        clip_behavior: Clip,
    },
    ClipRect {
        clip_behavior: Clip,
        clipper: Option<crate::layout::ClipDelegate>,
    },
    ClipRRect {
        radius: crate::BorderRadius,
        text_direction: Option<TextDirection>,
        clip_behavior: Clip,
        clipper: Option<crate::layout::ClipDelegate>,
    },
    ClipOval {
        clip_behavior: Clip,
        clipper: Option<crate::layout::ClipDelegate>,
    },
    ClipPath {
        path: Option<Arc<Path>>,
        clip_behavior: Clip,
        clipper: Option<crate::layout::ClipDelegate>,
    },
    LayoutBuilder,
    Visibility {
        visible: bool,
        maintain_size: bool,
        skip_hidden_measure: bool,
        /// Flutter `maintainInteractivity`: a hidden child still receives
        /// pointer hits.
        interactive: bool,
    },
    AspectRatio {
        ratio: f32,
    },
    SizeObserver {
        observer: SizeObserver,
    },
    Text {
        text: String,
        style: Arc<TextStyle>,
        align: TextAlign,
        text_direction: TextDirection,
        width_policy: ParagraphWidthPolicy,
        max_lines: Option<usize>,
        overflow: TextOverflow,
        /// View pixels per logical pixel, separate from text scaling.
        device_pixel_ratio: f64,
        selection_color: Color,
        height_behavior: TextHeightBehavior,
        hyphens: incular_text::Hyphens,
        /// Per-span styles of a rich paragraph (`text` is their flattened text).
        spans: Option<Arc<[StyledTextRun]>>,
        /// Inline `WidgetSpan` boxes; children fill them in slot order.
        inline: Option<Arc<InlinePlaceholders>>,
        /// Flutter `StrutStyle`, scaled by the text scaler.
        strut: Option<Box<StrutStyle>>,
    },
    SelectableText {
        text: String,
        style: Arc<TextStyle>,
        align: TextAlign,
    },
    SelectionArea,
    SelectionContainer,
    SelectionListener,
    IndexedSemantics,
    SemanticsDebugger {
        label_style: Box<TextStyle>,
        max_nodes: usize,
    },
    Image {
        image: Option<ImageHandle>,
        debug_image_label: Option<Arc<str>>,
        width: Option<f32>,
        height: Option<f32>,
        scale: f32,
        fit: ImageFit,
        repeat: ImageRepeat,
        alignment: Alignment,
        sampling: ImageSampling,
        is_anti_alias: bool,
        blend_mode: BlendMode,
        center_slice: Option<Rect>,
        flip_horizontally: bool,
        source_effects: RasterSourceEffects,
    },
    /// Boxed: text fields are rare and this is the largest payload.
    TextField(Box<TextFieldRender>),
    Scroll {
        controller: ScrollController,
        restoration_bucket: Option<Rc<incular_core::RestorationScope>>,
        uses_primary_scope: bool,
        owns_scroll_position: bool,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
        clip_behavior: Clip,
        drag_start_behavior: DragStartBehavior,
        behavior: crate::scroll_behavior::ResolvedScrollBehavior,
    },
    RawScrollbar {
        controller: ScrollController,
        style: Rc<RawScrollbarStyle>,
        shape: Option<crate::advanced_scrolling::raw_scrollbar::ScrollbarThumbShape>,
        notification_snapshot:
            Option<crate::advanced_scrolling::raw_scrollbar::ScrollbarNotificationSnapshot>,
        text_direction: TextDirection,
    },
    ListWheelScrollView {
        config: Rc<WheelViewportConfig<Widget>>,
    },
    ListWheelViewport {
        config: Rc<WheelViewportConfig<Widget>>,
    },
    DraggableScrollableSheet {
        config: Rc<DraggableSheetConfig<Widget>>,
    },
    DraggableScrollableActuator {
        actuator: DraggableScrollableActuator,
    },
    TwoDimensionalScrollView {
        config: Rc<TwoDimensionalViewportConfig<Widget>>,
    },
    TwoDimensionalViewport {
        config: Rc<TwoDimensionalViewportConfig<Widget>>,
    },
    PersistentHeader {
        controller: ScrollController,
        axis: Axis,
        reverse: bool,
        pinned: bool,
    },
    SliverViewport {
        config: Rc<SliverViewportConfig>,
    },
    Translate {
        controller: TranslationController,
    },
    Transform {
        transform: CoreTransform,
        projection: Option<Rc<incular_core::Matrix4>>,
        collapse_source_paint: bool,
        origin: Option<Offset>,
        alignment: Option<Alignment>,
        fraction: Option<Offset>,
        transform_hit_tests: bool,
        slot: Option<crate::custom_layout::FlowSlot>,
        filter_quality: Option<incular_rendering::FilterQuality>,
    },
    InlineScale {
        scale: f32,
    },
    Affine {
        controller: AffineController,
    },
    Scale {
        controller: ScaleController,
        origin: Option<Offset>,
        filter_quality: Option<incular_rendering::FilterQuality>,
    },
    Rotation {
        controller: RotationController,
        origin: Option<Offset>,
        alignment: Option<Alignment>,
        filter_quality: Option<incular_rendering::FilterQuality>,
    },
    FittedBox {
        fit: ImageFit,
        alignment: Alignment,
        clip_behavior: Clip,
    },
    Opacity {
        alpha: f32,
        controller: Option<OpacityController>,
    },
    Blur {
        sigma_x: f32,
        sigma_y: f32,
        profile: incular_rendering::BlurProfile,
        tile_mode: incular_rendering::TileMode,
        sample_bounds: Option<Rect>,
        controller: Option<BlurController>,
    },
    ViewportStretch {
        axis: Axis,
        strength: f32,
    },
    DropShadow {
        offset: Offset,
        sigma_x: f32,
        sigma_y: f32,
        color: Color,
        shadow_only: bool,
        controller: Option<DropShadowController>,
    },
    ImageFilterChain {
        stages: Arc<[incular_rendering::ImageFilter]>,
        enabled: bool,
    },
    ColorFiltered {
        filter: Box<ColorFilter>,
        source_bounded: bool,
        controller: Option<ColorFilterController>,
    },
    Blend {
        mode: BlendMode,
    },
    ShaderMask {
        shader: ShaderCallback,
        blend_mode: BlendMode,
        has_child: bool,
    },
    BackdropFilter {
        blur: GaussianBlur,
        blend_mode: BlendMode,
        enabled: bool,
        matrix: Option<incular_core::Transform>,
        filter_config: Option<Arc<incular_rendering::ImageFilterConfig>>,
        backdrop_key: Option<incular_rendering::BackdropKey>,
    },
    AnnotatedRegion {
        annotation: Annotation,
        sized: bool,
    },
    Leader {
        link: LayerLink,
    },
    Follower {
        link: LayerLink,
        show_when_unlinked: bool,
        offset: Offset,
        target_anchor: LayerAnchor,
        follower_anchor: LayerAnchor,
    },
}

pub(crate) fn has_planar_perspective(matrix: &incular_core::Matrix4) -> bool {
    let values = matrix.columns();
    values[3] != 0. || values[7] != 0.
}

impl RenderKind {
    pub(crate) fn collapses_source_matrix_paint(&self) -> bool {
        matches!(
            self,
            Self::Transform {
                collapse_source_paint: true,
                ..
            }
        )
    }

    pub(crate) fn paint_affine_content(&self, transform: CoreTransform) -> CoreTransform {
        if self.collapses_source_matrix_paint() {
            CoreTransform::scale(0.)
        } else {
            transform
        }
    }

    pub(crate) fn paint_projective_content(&self, size: Size) -> Option<incular_core::Matrix4> {
        let matrix = self.projective_content(size)?;
        Some(if self.collapses_source_matrix_paint() {
            incular_core::Matrix4::ZERO
        } else {
            matrix
        })
    }

    pub(crate) fn projective_content(&self, size: Size) -> Option<incular_core::Matrix4> {
        use incular_core::Matrix4;
        let Self::Transform {
            projection: Some(matrix),
            origin,
            alignment,
            ..
        } = self
        else {
            return None;
        };
        let pivot = alignment
            .map(|align| origin.unwrap_or(Offset::ZERO) + align.along_size(size))
            .or(*origin)
            .unwrap_or(Offset::new(size.width * 0.5, size.height * 0.5));
        let (x, y) = (f64::from(pivot.x), f64::from(pivot.y));
        Some(
            Matrix4::translation(x, y, 0.)
                .multiply(**matrix)
                .multiply(Matrix4::translation(-x, -y, 0.)),
        )
    }
}

/// Snapshot of one sliver viewport. Semantic integration can expose
/// `logical_item_count` plus these materialized item indices without creating
/// one semantic node per logical item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SliverViewportDiagnostics {
    pub logical_item_count: usize,
    pub materialized_range: std::ops::Range<usize>,
    pub materialized_item_count: usize,
    /// Indices of children participating in layout, including cache rows.
    /// In a compound viewport these are per-sliver indices.
    pub laid_out_item_indices: Vec<usize>,
    /// Indices of parked keep-alive children, retained but not laid out.
    pub kept_alive_item_indices: Vec<usize>,
    pub scroll_offset: f32,
    pub viewport_extent: f32,
    pub cache_extent: f32,
    pub element_count: usize,
    pub render_object_count: usize,
    pub picture_layer_count: usize,
}
#[derive(Clone, Copy)]
struct ScrollDragRelease {
    velocity: f32,
    details: ScrollDragDetails,
}

/// Shared by the retained contact and its recognizer callbacks. Keeping
/// the target next to the existing remainder avoids another allocation.
struct ScrollDragDriver {
    controller: RefCell<ScrollController>,
    remainder: Cell<f32>,
}

impl ScrollDragDriver {
    fn new(controller: &ScrollController) -> Rc<Self> {
        Rc::new(Self {
            controller: RefCell::new(controller.clone()),
            remainder: Cell::new(0.),
        })
    }
}

/// Retained touch-drag scroll state for one gesture stream: the arena
/// member carrying its slop mechanics, the controller captured at press
/// time, the physics captured with it, the release velocity observed by
/// the end callback, and the activity token — owned here, never in the
/// copied recognizer callbacks (which share only plain drive data).
/// Ancestor viewports join through [`ScrollBracket::outer`]: the
/// innermost drive's leftover reaches them in press order, each under
/// its own explicit activity.
struct ScrollBracket {
    member: GestureArenaMember,
    controller: ScrollController,
    attachment: u64,
    physics: ScrollPhysics,
    release: Rc<Cell<Option<ScrollDragRelease>>>,
    activity: Option<OwnedActivity>,
    /// When the body owns a coordinated drag, its header still observes
    /// the same activity without participating in remainder routing.
    nested_header_activity: Option<(ScrollController, OwnedActivity)>,
    /// Axis the gesture accepted for (the innermost viewport's axis).
    /// Remainder routing propagates along this axis only; ancestors on
    /// another axis are skipped transparently, never consuming.
    axis: Axis,
    /// Physical remainder the innermost drive could not consume, along
    /// [`ScrollBracket::axis`]. Written by the recognizer callback,
    /// taken by the tree for outward routing after each motion action.
    drag_driver: Rc<ScrollDragDriver>,
    /// Ancestor scrollable viewports, innermost ancestor first, each
    /// with the activity this stream opened on it, if any.
    outer: Vec<NestedDrive>,
    /// The innermost ancestor viewport on the other axis, which the same
    /// member also drags (Flutter: each `Scrollable` is its own recognizer,
    /// so a vertical drag over a horizontal list scrolls the page). When the
    /// drag starts on that axis it replaces the fields above.
    cross: Option<Box<CrossScroll>>,
    grid_axis_resolution: GridAxisResolution,
    /// A weighted or free grid pan drives its horizontal position in
    /// parallel with the main (vertical) bracket.
    parallel_grid: Option<ParallelGridDrive>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GridAxisResolution {
    Contested,
    TwoAxes,
    RemainingAxis,
}

struct ParallelGridDrive {
    attachment: u64,
    pan: Rc<GridPanContact>,
    release: Rc<Cell<Option<ScrollDragRelease>>>,
}

struct GridPanContact {
    mode: Cell<crate::DiagonalDragBehavior>,
    origin: Cell<Option<Offset>>,
    locked: Cell<Option<Axis>>,
}

/// The cross-axis drive of a [`ScrollBracket`], adopted when the drag starts
/// along its axis.
struct CrossScroll {
    element: ElementId,
    controller: ScrollController,
    attachment: u64,
    physics: ScrollPhysics,
    release: Rc<Cell<Option<ScrollDragRelease>>>,
    axis: Axis,
    drag_driver: Rc<ScrollDragDriver>,
    outer: Vec<NestedDrive>,
}

/// One ancestor viewport in nested remainder routing: its press-time
/// capture plus the activity this stream opened on it, if any. Stale
/// tokens finish silently; only a current token closes with `End`.
struct NestedDrive {
    element: ElementId,
    controller: ScrollController,
    attachment: u64,
    axis: Axis,
    reverse: bool,
    physics: ScrollPhysics,
    activity: Option<OwnedActivity>,
}

/// One frame of a ballistic simulation: what to drive and whether it ended.
struct FlingFrame {
    offset_delta: f32,
    settled: bool,
}

#[derive(Clone, Copy)]
enum ScrollFlingGeometry {
    OrdinaryClamping((f32, f32, f32)),
    Nested((f32, f32, f32)),
    Rebound((f32, f32, f32)),
}

enum ScrollTickerMotion {
    BuiltIn(FlingSimulation),
    Custom {
        simulation: Box<dyn incular_animation::Simulation>,
        move_to: Option<
            Box<dyn Fn(incular_scroll::ScrollDriveSample) -> incular_scroll::ScrollDriveMove>,
        >,
        /// The motion aims at an item and steers by the live offset, so a
        /// layout may correct that offset under it.
        steers: bool,
    },
}

impl From<FlingSimulation> for ScrollTickerMotion {
    fn from(simulation: FlingSimulation) -> Self {
        Self::BuiltIn(simulation)
    }
}

impl ScrollTickerMotion {
    fn x(&self, seconds: f32) -> f32 {
        match self {
            Self::BuiltIn(value) => value.x(seconds),
            Self::Custom { simulation, .. } => {
                simulation.position(std::time::Duration::from_secs_f32(seconds))
            }
        }
    }

    fn dx(&self, seconds: f32) -> f32 {
        match self {
            Self::BuiltIn(value) => value.dx(seconds),
            Self::Custom { simulation, .. } => {
                simulation.velocity(std::time::Duration::from_secs_f32(seconds))
            }
        }
    }

    fn is_done(&self, seconds: f32) -> bool {
        match self {
            Self::BuiltIn(value) => value.is_done(seconds),
            Self::Custom { simulation, .. } => {
                simulation.is_done(std::time::Duration::from_secs_f32(seconds))
            }
        }
    }
}

/// Retained ballistic tenure transferred from a drag release: the same
/// activity token continues (no `End`/`Start` churn at handoff), pumped
/// by the runtime clock until settle, takeover, or teardown.
struct ScrollFlingDriver {
    controller: ScrollController,
    activity: OwnedActivity,
    // Only a tracked programmatic scroll has a future to complete.
    _completion: Option<incular_scroll::ScrollAnimationSignal>,
    /// The ballistic simulation (`createBallisticSimulation`), evaluated at
    /// the time elapsed since [`Self::started`].
    simulation: ScrollTickerMotion,
    /// Whether the simulation may carry the offset beyond the content
    /// (bouncing physics); clamping physics clamp every step.
    overscroll: bool,
    /// Bounds-dependent simulations restart at their current velocity when
    /// the viewport's scroll geometry changes.
    geometry: Option<ScrollFlingGeometry>,
    /// The caller's simulation may deliberately begin at different pixels.
    sample_initial_origin: bool,
    /// Flutter BallisticScrollActivity inherits this from its predecessor;
    /// a driven animateTo always suppresses hits on viewport children.
    ignores_child_pointers: bool,
    /// The first frame the driver ran. Flutter's animation controller starts
    /// its simulation clock at the first tick after the release, so that
    /// frame applies no motion.
    started: Option<Instant>,
    /// Where the simulation had put the content at the last frame, so each
    /// frame drives only the difference.
    simulated: f32,
    /// Offset the driver's own last [`OwnedActivity::drive`] committed.
    /// A pre-tick deviation means an external move (programmatic jump,
    /// bounds clamp) took over between frames; mid-drive interference
    /// is detected against the drive snapshot instead, so listener
    /// writes are never absorbed here.
    expected_offset: f32,
    /// Revision the driver's own last commit produced. Any state write
    /// between ticks — a jump, a bounds clamp, a pending-request
    /// application, controller replacement — bumps the revision, so a
    /// revision mismatch interrupts even when the offset happens to
    /// read back the same value. Same-value commands bump nothing and
    /// never interrupt.
    expected_revision: u64,
    /// Seconds into the simulation at the last frame; the velocity a hold
    /// carries into the next drag (`ScrollActivity.velocity`).
    elapsed: f32,
}

#[derive(Debug, PartialEq)]
struct ScrollbarDrag {
    render: RenderObjectId,
    /// The bracket this drag owns, taken at press time. Moves resolve the
    /// render's current controller for geometry (which a replacement may
    /// have swapped), but only the still-current token may close the
    /// bracket — stale cleanup can never end a newer activity, on this
    /// controller or a replacement's.
    activity: OwnedActivity,
    /// Pointer position relative to the rendered thumb's top, fixed for this
    /// captured gesture. Keeping this anchor avoids snapping on a thumb press.
    grab_offset: f32,
    motion: crate::advanced_scrolling::raw_scrollbar::ThumbDragMotion,
}

/// Snapshot of the active thumb drag for deterministic diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollbarDragDiagnostics {
    pub active: bool,
    pub grab_offset: f32,
    pub track_extent: f32,
    pub thumb_extent: f32,
    pub thumb_travel: f32,
    pub thumb_top: f32,
    pub scroll_offset: f32,
}
#[derive(Clone)]
struct SemanticBuild {
    element: ElementId,
    role: SemanticRole,
    label: Option<String>,
    value: Option<String>,
    description: Option<String>,
    bounds: Rect,
    reveal_bounds: Option<Rect>,
    state: SemanticState,
    actions: Vec<SemanticActionKind>,
    /// Its children did not move among themselves, so the ones it still has
    /// keep their reading order.
    order_stands: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RetainedGestureKind {
    Pointer,
    SharedDrag(incular_gestures::DragAxis),
    Scale,
    /// Flutter `ForcePressGestureRecognizer`, which `GestureDetector`
    /// builds for its `onForcePress*` callbacks.
    ForcePress,
}

/// A force selection dispatched by the standard editor gesture builder.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct EditorForceSelection {
    pub field: ElementId,
    pub position: Offset,
    pub starting: bool,
}

/// A force-press arena member: the recognizer and the transform from
/// window to the detector's local coordinates.
struct ForcePressMember {
    recognizer:
        incular_gestures::ArenaGestureRecognizer<incular_gestures::ForcePressGestureRecognizer>,
    local: Option<CoreTransform>,
    /// The pointer whose stream this member belongs to.
    pointer: u64,
    editor: bool,
}

struct ActiveGestureMember {
    element: ElementId,
    member: GestureArenaMember,
    kind: RetainedGestureKind,
    recognizer: Option<PointerGestureRecognizer>,
    force_press: Option<Box<ForcePressMember>>,
    live_tap_buttons: Option<u32>,
    on_cancel: Option<Rc<dyn Fn()>>,
}

#[derive(Clone, Copy)]
struct RuntimeSelectionDrag {
    member: GestureArenaMember,
    defer_press: bool,
}

struct ActiveGesture {
    element: ElementId,
    members: Vec<ActiveGestureMember>,
    /// The arena chooses a drag; the runtime applies the selected range.
    selectable_drag: Option<RuntimeSelectionDrag>,
    /// An inline text recognizer captured at a literal glyph.
    paragraph_gesture: Option<ElementId>,
    cancelled_elements: FastHashSet<ElementId>,
    start: Offset,
    /// An accepted Draggable attempt that found its source at capacity.
    /// Later motion from the same press may not start a replacement drag.
    drag_refused: bool,
    /// Mounted tap recognizers still tracking this non-primary contact
    /// without dispatching tap callbacks for it.
    quiet_taps: Vec<ElementId>,
    /// The press landed on a button below every detector on the route,
    /// so the detectors left their tap recognizers to the button.
    yields_taps: bool,
    projected_secondary_tap: bool,
}

/// Flutter's tap recognizer has one primary contact per mounted detector,
/// even though the retained arena routes each contact separately.
struct MountedTapContacts {
    primary: Option<GestureArenaKey>,
    additional: Vec<GestureArenaKey>,
}

struct ParagraphTapMemory {
    recognizer: incular_text::TextSpanGesture,
    memory: Rc<Cell<incular_gestures::TapMemory>>,
}

struct ActiveTrackpadGesture {
    element: ElementId,
}

struct ActiveRawGestureMember {
    element: ElementId,
    member: GestureArenaMember,
    type_id: TypeId,
    cancelled: bool,
}

struct ActiveRawGesture {
    element: ElementId,
    members: Vec<ActiveRawGestureMember>,
    // Most contacts do not resolve on Down. Allocate the action only for
    // the rare eager winner and keep the common capture compact.
    eager_down: Option<Box<(GestureArenaMember, GestureAction)>>,
}

struct ActiveDrag {
    session: DragSessionId,
    source: Rc<dyn RetainedDragSource>,
    member: GestureArenaMember,
    /// The source can disappear while its owning overlay is still mounted.
    source_element: Option<ElementId>,
    feedback_host: Option<ElementId>,
    /// The target that accepted the payload (Flutter `_activeTarget`).
    target: Option<(ElementId, Rc<dyn RetainedDragTarget>)>,
    /// Every target the pointer has entered, innermost first, including the
    /// rejecting ones (Flutter `_enteredTargets`).
    entered: Vec<(ElementId, Rc<dyn RetainedDragTarget>)>,
    /// Top-left of the feedback after the last actual drag update.
    feedback_origin: Offset,
    /// The release velocity of the drag recognizer's end action.
    velocity: crate::gestures::Velocity,
}

#[derive(Clone)]
struct ActiveExternalDrop {
    element: ElementId,
    operation: incular_platform::TransferOperation,
    last_event: incular_platform::ExternalDragEvent,
}

fn disposition_for(
    entries: &[GestureArenaEntry],
    member: GestureArenaMember,
) -> GestureDisposition {
    entries
        .iter()
        .find(|entry| entry.member == member)
        .map_or(GestureDisposition::Cancelled, |entry| entry.disposition)
}

/// One independently selectable source range. A rich paragraph can own
/// several members interleaved with the members of its inline widgets.
#[derive(Clone, Copy, Debug)]
struct SelectionMember {
    element: ElementId,
    range: incular_text::TextRange,
}

#[derive(Clone, Copy, Debug)]
struct StaticSelectionPoint {
    element: ElementId,
    byte: usize,
    /// Visual edge owning a collapsed boundary, recovered from shaped
    /// caret stops at click time. Handle placement follows it; byte-only
    /// consumers (ranges, synced controllers) ignore it.
    affinity: TextAffinity,
}

// Identity is the (element, byte) location: affinity selects a visual
// edge for handles but must never flip collapsed detection or
// anchor/extent roles.
impl PartialEq for StaticSelectionPoint {
    fn eq(&self, other: &Self) -> bool {
        self.element == other.element && self.byte == other.byte
    }
}

impl Eq for StaticSelectionPoint {}

impl PartialOrd for StaticSelectionPoint {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for StaticSelectionPoint {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.element, self.byte).cmp(&(other.element, other.byte))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StaticSelection {
    area: ElementId,
    anchor: StaticSelectionPoint,
    extent: StaticSelectionPoint,
}

/// Retains a selected descendant while its lazy viewport parks the row.
struct SelectionKeepAlive {
    handle: crate::KeepAliveHandle,
    route: crate::notification::NotificationRoute,
    seen: bool,
}

impl Drop for SelectionKeepAlive {
    fn drop(&mut self) {
        self.handle.release();
    }
}

/// Fragment-local carets left by a keyboard edge that moved across a region.
struct KeyboardSelectionCarets {
    selection: StaticSelection,
    collapsed: Vec<StaticSelectionPoint>,
}

#[cfg(feature = "devtools")]
struct DeepTraceCapture {
    started: Instant,
    events: Vec<TraceEvent>,
    event_starts: Vec<Instant>,
    stack: Vec<u32>,
    max_events: usize,
    dropped_events: u32,
}

#[cfg(feature = "devtools")]
impl DeepTraceCapture {
    fn new(max_events: usize) -> Self {
        Self {
            started: Instant::now(),
            events: Vec::with_capacity(max_events.min(4_096)),
            event_starts: Vec::with_capacity(max_events.min(4_096)),
            stack: Vec::new(),
            max_events,
            dropped_events: 0,
        }
    }

    fn elapsed_us(duration: Duration) -> u32 {
        u32::try_from(duration.as_micros()).unwrap_or(u32::MAX)
    }

    fn begin(&mut self, node: DevWidgetId, phase: TracePhase) -> Option<u32> {
        if self.events.len() >= self.max_events {
            self.dropped_events = self.dropped_events.saturating_add(1);
            return None;
        }
        let now = Instant::now();
        let index = u32::try_from(self.events.len()).ok()?;
        self.events.push(TraceEvent {
            node,
            phase,
            parent: self.stack.last().copied(),
            start_us: Self::elapsed_us(now.saturating_duration_since(self.started)),
            duration_us: 0,
        });
        self.event_starts.push(now);
        self.stack.push(index);
        Some(index)
    }

    fn end(&mut self, token: Option<u32>) {
        let Some(token) = token else { return };
        let Some(event) = self.events.get_mut(token as usize) else {
            return;
        };
        if let Some(started) = self.event_starts.get(token as usize) {
            event.duration_us = Self::elapsed_us(started.elapsed());
        }
        if self.stack.last() == Some(&token) {
            self.stack.pop();
        } else if let Some(position) = self.stack.iter().rposition(|entry| *entry == token) {
            self.stack.remove(position);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct RenderedOverlaySpace {
    host: RenderObjectId,
    paint_to_view: CoreTransform,
    graft: Option<MeasuredOverlayGraft>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MeasuredOverlayGraft {
    declaration: RenderObjectId,
    stack: RenderObjectId,
    entry: RenderObjectId,
}

pub use incular_gestures::PointerLocalTransform;

#[derive(Clone)]
struct RawPointerRouteEntry {
    element: ElementId,
    world_to_local: Option<PointerLocalTransform>,
}

struct RawPointerRoute {
    listeners: Vec<RawPointerRouteEntry>,
    /// The press hit path for TapRegionSurface, retained until release.
    tap_path: Vec<ElementId>,
    /// The editor focused when this contact began outside its group.
    editable_outside_owner: Option<ElementId>,
}

struct DeferredSingleTap {
    owner: ElementId,
    details: Option<incular_gestures::PendingTapRelease>,
    live_tap_buttons: Option<u32>,
    double_tap_owner: ElementId,
    deadline: Instant,
}

/// Cached source map for a custom editable's literal span tree. Ordinary
/// fields pay no mapping or run-shaping cost.
#[derive(Debug, PartialEq)]
pub(crate) struct EditableLiteralSpans {
    plain: String,
    hits: Arc<ParagraphMouseSpans>,
    semantics: semantics::paragraph::EditableSpanSemantics,
}

impl EditableLiteralSpans {
    fn new(plain: String, hits: Arc<ParagraphMouseSpans>) -> Self {
        let semantics = semantics::paragraph::EditableSpanSemantics::new(&hits.root, &plain);
        Self {
            plain,
            hits,
            semantics,
        }
    }

    fn is_current(&self, controller: &TextEditingController) -> bool {
        controller.preedit().is_none() && controller.with_value(|value| value.text == self.plain)
    }

    fn leading_foreground_color(&self, inherited: &TextStyle) -> Option<Color> {
        fn first_text_color(span: &incular_text::TextSpan, parent: &TextStyle) -> Option<Color> {
            let resolved = span.style.as_ref().map(|style| parent.merge(style));
            let style = resolved.as_ref().unwrap_or(parent);
            if !span.text.is_empty() {
                return Some(style.effective_foreground_color());
            }
            span.children.iter().find_map(|child| match child {
                incular_text::InlineSpan::Text(child) => first_text_color(child, style),
                incular_text::InlineSpan::Widget(_) => None,
            })
        }
        first_text_color(&self.hits.root, inherited)
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct ParagraphMouseSpans {
    root: incular_text::TextSpan,
    ranges: Vec<ParagraphMouseRange>,
}

#[derive(Debug, PartialEq)]
struct ParagraphMouseRange {
    source: std::ops::Range<usize>,
    path: Vec<usize>,
    annotation: Option<Arc<incular_text::TextSpanMouse>>,
}

#[derive(Clone)]
struct MouseSpanTarget {
    paragraph: Arc<ParagraphMouseSpans>,
    index: usize,
}

impl MouseSpanTarget {
    fn annotation(&self) -> Option<&incular_text::TextSpanMouse> {
        self.paragraph.ranges[self.index].annotation.as_deref()
    }

    fn text_span(&self) -> &incular_text::TextSpan {
        let mut current = &self.paragraph.root;
        for &index in &self.paragraph.ranges[self.index].path {
            let incular_text::InlineSpan::Text(child) = &current.children[index] else {
                unreachable!("paragraph span paths only contain literal text nodes");
            };
            current = child;
        }
        current
    }
}

impl std::fmt::Debug for MouseSpanTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.paragraph.ranges[self.index].source, f)
    }
}

impl PartialEq for MouseSpanTarget {
    fn eq(&self, other: &Self) -> bool {
        fn span_eq(left: &incular_text::TextSpan, right: &incular_text::TextSpan) -> bool {
            use incular_text::InlineSpan;
            // Flutter keys the annotation by TextSpan value. Locale and spell
            // metadata are not part of TextSpan.operator== at this revision.
            std::ptr::eq(left, right)
                || left.text == right.text
                    && left.style == right.style
                    && left.semantics_label == right.semantics_label
                    && left.semantics_identifier == right.semantics_identifier
                    && left.mouse == right.mouse
                    && left.children.len() == right.children.len()
                    && left
                        .children
                        .iter()
                        .zip(&right.children)
                        .all(|(left, right)| match (left, right) {
                            (InlineSpan::Text(left), InlineSpan::Text(right)) => {
                                span_eq(left, right)
                            }
                            (InlineSpan::Widget(left), InlineSpan::Widget(right)) => left == right,
                            _ => false,
                        })
        }

        self.index == other.index && Arc::ptr_eq(&self.paragraph, &other.paragraph)
            || span_eq(self.text_span(), other.text_span())
    }
}
impl Eq for MouseSpanTarget {}

struct MouseHoverEntry {
    element: ElementId,
    world_to_local: Option<PointerLocalTransform>,
    span: Option<MouseSpanTarget>,
}

impl MouseHoverEntry {
    fn same_annotation(&self, other: &Self) -> bool {
        match (&self.span, &other.span) {
            (None, None) => self.element == other.element,
            (Some(left), Some(right)) => left == right,
            _ => false,
        }
    }
}

/// Per-pointer and per-gesture interaction state, kept apart from the
/// element and render arenas it refers to by id.
/// One animation ticker as `tick_controllers` found it this frame.
struct TickerVisit {
    render: RenderObjectId,
    element: ElementId,
    controller: AnimationController,
    auto_start: bool,
    repeat: Option<bool>,
    revision: Rc<Cell<u64>>,
    frame: Option<FrameDelegate>,
}

#[derive(Default)]
struct InputState {
    gesture_arena: GestureArena,
    active_gestures: FastHashMap<GestureArenaKey, ActiveGesture>,
    editor_force_selections: Option<Rc<RefCell<Vec<EditorForceSelection>>>>,
    active_trackpad_gestures: FastHashMap<GestureArenaKey, ActiveTrackpadGesture>,
    active_pan_zoom: FastHashMap<GestureArenaKey, pan_zoom::ActivePanZoom>,
    shared_drags: HashMap<
        (u64, ElementId, incular_gestures::DragAxis),
        incular_gestures::MonodragGestureRecognizer,
    >,
    raw_recognizers: FastHashMap<ElementId, FastHashMap<TypeId, Box<dyn GestureRecognizer>>>,
    layout_gesture_factories:
        FastHashMap<ElementId, Vec<incular_gestures::ErasedGestureRecognizerFactory>>,
    raw_gesture_streams: FastHashMap<GestureArenaKey, ActiveRawGesture>,
    raw_pointer_routes: FastHashMap<GestureArenaKey, RawPointerRoute>,
    /// Global and per-pointer observers, created only by explicit callers.
    pointer_router: OnceCell<incular_gestures::PointerRouter>,
    /// The previous raw position of each pointer, for Flutter's `delta`.
    raw_pointer_positions: FastHashMap<GestureArenaKey, Offset>,
    /// The most recent hit-transform for each hovered annotation. Exits
    /// are delivered in its previous local coordinates, even after layout.
    mouse_hover: FastHashMap<GestureArenaKey, Vec<MouseHoverEntry>>,
    /// An emptied hover list kept for the next move to fill.
    spare_mouse_hover: Vec<MouseHoverEntry>,
    hover_hit_revision: u64,
    consumed_tap_pointers: FastHashSet<GestureArenaKey>,
    pointer_captures: FastHashMap<GestureArenaKey, ElementId>,
    active_drags: FastHashMap<GestureArenaKey, ActiveDrag>,
    active_external_drop: Option<ActiveExternalDrop>,
    scale_gestures: FastHashMap<ElementId, ScaleGestureDetector>,
    mounted_tap_contacts: FastHashMap<ElementId, MountedTapContacts>,
    /// First-tap records per widget, carried across presses for double taps.
    tap_memories: FastHashMap<ElementId, Rc<Cell<incular_gestures::TapMemory>>>,
    paragraph_tap_memories: FastHashMap<ElementId, FastHashMap<usize, ParagraphTapMemory>>,
    deferred_single_taps: Vec<DeferredSingleTap>,
    /// In-flight overlay thumb drag, if any. No manual `Drop` needed: the
    /// drag's activity token aborts silently when still current, matching
    /// the silent teardown policy for torn-down context.
    scrollbar_drag: Option<ScrollbarDrag>,
    explicit_scrollbar_press: Option<explicit_scrollbar::ExplicitScrollbarPress>,
    explicit_scrollbar_hover: Option<RenderObjectId>,
    /// Touch-drag scroll brackets by gesture stream. At most one scroll
    /// member exists per stream (innermost scrollable, only when no app
    /// recognizer competes), so at most one entry per key. Entries leave
    /// on stream teardown, member loss, fling transfer, and unmount;
    /// tree drop aborts any remainder silently through the tokens.
    scroll_brackets: FastHashMap<GestureArenaKey, ScrollBracket>,
    /// Scroll updates requesting blur, drained after retained input completes.
    keyboard_dismissals: Option<Rc<RefCell<Vec<ElementId>>>>,
    scroll_contact_groups: HashMap<(u64, u64), scroll_contacts::ScrollContactGroup>,
    scroll_drag_frame_time: Option<Instant>,
    /// Live ballistic tenures pumped once per frame by the runtime
    /// clock. Drivers leave on settle, takeover, external moves, and
    /// teardown; drops abort silently through the tokens.
    scroll_flings: Vec<ScrollFlingDriver>,
}

/// Fastest animation time scale DevTools (or an app) may request.
pub const MAX_ANIMATION_TIME_SCALE: f32 = 4.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PreviewLayoutPolicy {
    #[default]
    Normal,
    Boundary,
}

type IntrinsicExtentKey = (Axis, bool, u32);
type BoxConstraintKey = [u32; 4];

#[derive(Default)]
struct RenderMeasurementMemo {
    intrinsics: FastHashMap<IntrinsicExtentKey, f32>,
    /// The smallest and largest width at any height. A table asks each of
    /// its cells for both whenever one of them changes.
    cell_widths: Option<[f32; 2]>,
    baseline_metrics:
        FastHashMap<(BoxConstraintKey, incular_text::TextBaseline), (Size, Option<f32>)>,
    dry_mapped_bounds: FastHashMap<BoxConstraintKey, Constraints>,
    last_layout_mapping: Option<(BoxConstraintKey, Constraints)>,
}

/// Persistent UI state. IDs become invalid immediately after unmount.
pub struct WidgetTree {
    /// Stable identity distinguishing attachment owners across trees
    /// whose arena indices may overlap. Never reused within a process.
    tree_id: u64,
    #[cfg(debug_assertions)]
    build_invalidation: Rc<build_invalidation::BuildInvalidation>,
    elements: Arena<Element>,
    renders: Arena<RenderNode>,
    // Allocates only for pinned children of reversed sliver viewports.
    // Their subpixel paint placement must survive a large content-space
    // translation before arriving at the viewport edge.
    precise_sliver_placements: FastHashMap<RenderObjectId, (RenderObjectId, CoreTransform)>,
    // Keep ordinary affine paint queries off the extra ancestry walk.
    paragraphs_with_omitted_children: FastHashSet<RenderObjectId>,
    root: Option<ElementId>,
    diagnostics: Diagnostics,
    #[cfg(debug_assertions)]
    flex_overflow_diagnostics: Option<Box<flex_overflow::FlexOverflowDiagnostics>>,
    #[cfg(debug_assertions)]
    debug_focus_boxes: Option<Box<debug_focus_boxes::DebugFocusBoxes>>,
    #[cfg(debug_assertions)]
    debug_paint_clip_shapes: bool,
    #[cfg(debug_assertions)]
    debug_paint_padding: bool,
    #[cfg(debug_assertions)]
    debug_paint_baselines: bool,
    #[cfg(debug_assertions)]
    debug_check_intrinsic_sizes: bool,
    #[cfg(debug_assertions)]
    debug_paint_size: bool,
    #[cfg(debug_assertions)]
    debug_profile_layouts: bool,
    #[cfg(debug_assertions)]
    debug_profile_spans: debug_dumps::ProfileSpans,
    #[cfg(debug_assertions)]
    image_paint_diagnostics: Option<Box<image_paint_diagnostics::ImagePaintDiagnostics>>,
    #[cfg(debug_assertions)]
    debug_oversized_images: Option<Box<DebugOversizedImages>>,
    unmounted: Vec<ElementId>,
    /// Outgoing image observers keep a live-only source available to
    /// replacement mounts through this layout transaction, not beyond it.
    retiring_image_streams: Vec<incular_image::ImageStreamLiveUse>,
    preview_layout_active: bool,
    pending_preview_error_cards: Vec<ElementId>,
    preview_layout_reports: Vec<crate::widget_previews::PreviewLayoutError>,
    text_editing_callback_errors: Rc<RefCell<Vec<TextEditingCallbackError>>>,
    autofill_registry: Option<Box<autofill::AutofillRegistry>>,
    autofill_context_completions: Vec<incular_platform::autofill::AutofillContextAction>,
    /// Window-wide capture policy counted at element mutation boundaries.
    content_sensitivity_host: crate::SensitiveContentHost,
    content_sensitivity_delivery: crate::environment::ContentSensitivityDelivery,
    /// Live elements keyed by a [`GlobalKey`], those parked for a move,
    /// and the keys claimed by the running reconciliation.
    global_keys: global_keys::GlobalKeyRegistry,
    /// Local tile adoptions, created only while reflowing a packed grid.
    grid_tile_reflow: Option<Box<reconciliation::GridTileReflow>>,
    /// Removed elements kept mounted while their motion exit plays.
    departures: departing::Departures,
    /// Running `view_transition`s, painted above the scene.
    view_transitions: Vec<crate::dx::view_transition::Active>,
    snapshot_boundaries: FastHashSet<RenderObjectId>,
    frozen_snapshots: FastHashMap<RenderObjectId, painting::snapshot::FrozenSnapshot>,
    snapshot_platform_errors: FastHashSet<RenderObjectId>,
    snapshot_live_pictures: FastHashMap<RenderObjectId, incular_rendering::LayerId>,
    snapshot_live_fallbacks: FastHashMap<RenderObjectId, crate::painting_effects::SnapshotConfig>,
    text_engine: RefCell<TextEngine>,
    editable_target_platform: incular_config::TargetPlatform,
    text_keyboard_platform: incular_platform::autofill::AutofillKeyboardPlatform,
    dry_shape_refreshed_fonts: Cell<bool>,
    render_measurements: RefCell<FastHashMap<RenderObjectId, RenderMeasurementMemo>>,
    /// Layout dirtiness stopped at a retained, size-independent boundary.
    pending_layout_boundaries: FastHashSet<RenderObjectId>,
    /// The pending boundary being laid out apart from its parent. Layout
    /// marks from below stop here.
    flushing_layout_boundary: Option<RenderObjectId>,
    /// The builders whose layout is running, outermost first.
    builder_layouts: Vec<layout::BuilderLayout>,
    /// The current period of [`RenderNode::marked_path`]. A new one starts,
    /// ending every claim at once, when a node that carries it loses a mark,
    /// changes parents or changes how it treats a request. Zero while no
    /// claim can be made or used.
    marked_paths: Cell<u32>,
    layout_checks: FastHashMap<RenderObjectId, layout::dependencies::Checks>,
    default_spell_check_provider: Option<crate::DefaultSpellCheckProvider>,
    compositor: LayerTree,
    compositor_initialized: bool,
    custom_painter_repaints: Option<Box<custom_painter_repaints::CustomPainterRepaints>>,
    sliver_reclips: Option<Rc<RefCell<FastHashSet<ElementId>>>>,
    /// Maps the platform's monotonic frame clock onto the animation-only
    /// clock. Tokio, input, profiler timing and all other runtime clocks keep
    /// using real time.
    animation_time_scale: f32,
    animation_clock: Option<(Instant, Instant)>,
    next_action: u64,
    pending_handlers: Vec<(ActionId, Rc<dyn Fn()>)>,
    /// Scroll viewport attachments: viewport element to its live
    /// attachment handles — one per driven controller (a single entry
    /// for ordinary, sliver, and wheel viewports; a horizontal/vertical
    /// pair for two-dimensional viewports). One live viewport per
    /// controller; the handle is the only key that releases, so entries
    /// here always name live ownership. Entries leave on unmount and
    /// replacement; tree drop drains the map, and each handle's `Drop`
    /// runs silent teardown — so app-retained controllers remount
    /// cleanly elsewhere. Silence from drop is this host's chosen policy
    /// (listeners belong to torn-down context), not a universal Rust
    /// rule. Handles owned by other trees can never sit in this map.
    scroll_attachments: FastHashMap<ElementId, Vec<MetricAttachment>>,
    pending_editable_scroll_reveals: Vec<(RenderObjectId, ScrollController, u64, f32)>,
    /// Storage subscriptions for viewports addressed by ancestor keys.
    scroll_storage: FastHashMap<ElementId, ScrollNotificationSubscription>,
    /// Pointer, gesture, drag and scroll-interaction state.
    input: InputState,
    haptic_feedback: HapticFeedbackSink,
    semantic_events: SemanticEventSink,
    feedback_targets: crate::feedback::FeedbackTargets,
    semantics: SemanticsTree,
    #[cfg(debug_assertions)]
    semantic_role_issues: Vec<incular_semantics::SemanticRoleIssue>,
    semantic_ids: FastHashMap<ElementId, SemanticNodeId>,
    /// Elements whose semantics went into the node of another.
    absorbed_semantics: semantics::absorb::AbsorbedSemantics,
    /// Reserved identities for temporarily unpublished, still-mounted nodes.
    parked_mounted_semantic_ids: FastHashMap<ElementId, SemanticNodeId>,
    /// Mounted nodes whose identities may need to survive this semantic pass.
    semantic_parking_candidates: FastHashMap<SemanticNodeId, ElementId>,
    /// Geometry before the scrolling viewport's visibility clip. Only
    /// partially visible nodes need a separate show-on-screen rectangle.
    semantic_reveal_bounds: FastHashMap<ElementId, Rect>,
    /// A semantic parent (or the forest root) gets a separate point order
    /// only when its traversal children were sorted away from paint order.
    semantic_point_order: FastHashMap<Option<SemanticNodeId>, Vec<(u32, SemanticNodeId)>>,
    /// The optional scrolling pane below a sliver viewport's stable outer node.
    viewport_semantic_panes: FastHashMap<ElementId, SemanticNodeId>,
    /// Optional render-phase snapshots of local accessibility bounds insets.
    /// Most nodes use their unmodified layout rectangle.
    semantic_bounds_insets: FastHashMap<RenderObjectId, EdgeInsets>,
    table_semantic_wrappers: FastHashMap<ElementId, semantics::table::TableSemanticWrappers>,
    paragraph_semantic_nodes: FastHashMap<ElementId, Vec<SemanticNodeId>>,
    paragraph_semantic_targets:
        FastHashMap<SemanticNodeId, (ElementId, Option<incular_text::TextSpanGesture>)>,
    // Each blocker and the non-boundary ancestors through which it reaches siblings.
    semantics_block_reach: FastHashSet<ElementId>,
    /// Collect every element on the next semantics pass, ignoring the
    /// per-render marks (first pass, and after semantics were re-enabled).
    semantics_full_pass: bool,
    /// Layout, compositor and scroll counters at the last semantics pass.
    /// Followers track leaders elsewhere in the tree, so any change to them
    /// re-collects every follower.
    semantics_geometry_stamp: (u64, u64, u64),
    /// Geometry generation already published for pre-paint follower readers.
    follower_link_geometry_stamp: Option<(u64, u64, u64)>,
    /// Buffers reused by every semantics pass.
    semantics_scratch: semantics::SemanticsScratch,
    child_configuration_routes: semantics::child_configurations::ChildConfigurationRoutes,
    /// Whether the semantics pass runs; see [`WidgetTree::set_semantics_enabled`].
    semantics_enabled: bool,
    /// Bumped by every semantic mark that can move a node, and by a full
    /// collection: cached sibling reading orders are valid only while it
    /// stands.
    semantic_geometry_epoch: u64,
    /// Bumped each time a render's `subtree_needs_paint` is set, so a paint
    /// visit can tell that none of the children it skipped as clean was
    /// marked while it painted the others.
    paint_marks: u64,
    // Only size-dependent CustomPainter regions observe this demand.
    painter_semantics_demand: OnceCell<PainterSemanticsDemand>,
    /// The focused editor whose host clipboard permits semantic Paste.
    semantic_pasteable_editor: Option<ElementId>,
    /// Recording buffer reused by every picture repaint. A layer copies it
    /// only when the recorded picture differs from the one it retains.
    paint_scratch: DisplayList,
    /// Flex layout buffers, one per flex currently laying out.
    flex_scratch: Vec<layout::flex_measure::FlexScratch>,
    /// Spare child-list copies for `layout_render_inner`, one per nesting
    /// level of nodes with three or more children.
    layout_child_lists: Vec<Vec<RenderObjectId>>,
    /// Spare working sets for `reconcile_dynamic_children`, one per nesting level.
    dynamic_child_scratch: Vec<reconciliation::DynamicChildScratch>,
    /// Spare element-ID lists for child reconciliation.
    element_id_lists: Vec<Vec<ElementId>>,
    /// The emptied copy of a sliver viewport's previous child IDs, which
    /// the next `reconcile_sliver_children` fills.
    spare_sliver_child_ids: Vec<SliverChildId>,
    /// The last child hit index an invalidation dropped, whose buffers the
    /// next index built reuses.
    spare_hit_index: Cell<Option<Box<hit_index::ChildHitIndex>>>,
    /// The child-layer list `sync_render_children` builds, handed back by
    /// the compositor so the next call reuses its buffer.
    spare_child_layers: Vec<incular_rendering::LayerId>,
    mount_scratch: reconciliation::MountScratch,
    proxy_repaint_regions: FastHashSet<RenderObjectId>,
    composited_layer_updates: FastHashSet<RenderObjectId>,
    /// Visit list of `update_compositor`, kept so a frame does not allocate
    /// one entry per compositor-driven node.
    compositor_scratch: Vec<(RenderObjectId, ElementId)>,
    /// Animation tickers `tick_controllers` advances, kept so an animation
    /// frame does not collect and sort a fresh list of them.
    ticker_scratch: Vec<TickerVisit>,
    /// The last flattened scene that held popups, and the same scene with
    /// them lifted above everything else. Empty while no popup is open.
    lifted_scene: Option<(
        DisplayList,
        DisplayList,
        Option<retained::TransientPaintOrder>,
    )>,
    static_selections: FastHashMap<ElementId, StaticSelection>,
    /// The first pointer edge of a direct selection command is not visible
    /// until the other edge is provided.
    pending_pointer_selection_edges: FastHashMap<ElementId, (StaticSelectionPoint, bool)>,
    /// Identifies a fragment that originated a direct word selection, and
    /// the last range that this sequence published.
    paragraph_word_origins: FastHashMap<ElementId, (ElementId, TextRange, StaticSelection)>,
    selection_keep_alives: FastHashMap<ElementId, FastHashMap<ElementId, SelectionKeepAlive>>,
    keyboard_selection_carets: FastHashMap<ElementId, KeyboardSelectionCarets>,
    /// Last command order for paint; it avoids sorting every selected leaf.
    selection_paint_order: FastHashMap<ElementId, Vec<SelectionMember>>,
    selection_registrations:
        FastHashMap<ElementId, crate::selection_container::SelectionRegistration>,
    dependency_root: DependencyContext,
    /// Aspects shared by `RuntimeEnvironment` scopes with equal environments.
    media_query_aspects: context::MediaQueryAspectCache,
    /// Counts semantics passes; see `RenderNode::semantics_mark_pass`.
    semantics_pass: u32,
    /// Reused buffers of `sync_render_children`: the new and the previous
    /// render child list of the element being synced.
    child_list_scratch: (Vec<RenderObjectId>, Vec<RenderObjectId>),
    automatic_keep_alives: crate::advanced_slivers::AutomaticKeepAliveQueue,
    /// The element behind each consumer. The render consumer of an element is
    /// paired with its build consumer and found through that entry.
    inherited_consumers: FastHashMap<ConsumerId, ElementId>,
    environment: RuntimeEnvironment,
    overlay_portal_leases: FastHashMap<ElementId, crate::navigation_scopes::PortalControllerLease>,
    transient_placements: FastHashMap<
        crate::transient::TransientSurfaceId,
        crate::transient::RetainedTransientPlacement,
    >,
    native_transient_bounds: Option<Rect>,
    native_transient_presentations: FastHashSet<crate::transient::TransientSurfaceId>,
    /// Popup roots filled by a view or measured Overlay. The empty part of
    /// this surface never claims pointer hits.
    layout_overlay_popups: FastHashSet<RenderObjectId>,
    projected_view_overlay_roots: FastHashSet<RenderObjectId>,
    /// Popup roots whose coordinates no longer follow the declaration's ancestors.
    view_space_overlay_roots: FastHashSet<RenderObjectId>,
    /// Local-to-view transforms for measured Overlay roots; other detached
    /// roots already use view coordinates.
    rendered_overlay_spaces: FastHashMap<RenderObjectId, RenderedOverlaySpace>,
    measured_overlay_declarations: FastHashMap<RenderObjectId, RenderObjectId>,
    /// Each host's (entry, popup) pairs, grouped by entry and in the
    /// order the popups paint above that entry.
    measured_overlay_slots: FastHashMap<RenderObjectId, Vec<(RenderObjectId, RenderObjectId)>>,
    /// Work lists of `resolve_transient_placements`, kept so a layout with
    /// open popups does not allocate them again.
    transient_scratch: TransientScratch,
    detached_overlay_compositor: Option<Box<retained::DetachedOverlayCompositor>>,
    /// Frame tickers whose subtree paints above the page
    /// ([`FrameTick::is_raised`]).
    raised: Vec<ElementId>,
    recursion_diagnostics: RecursionDiagnostics,
    tracked: TrackedElements,
    /// Runtime-only focus attachments; a standalone WidgetTree keeps its
    /// direct FocusNode behavior.
    hosted_focus_nodes: Option<BTreeMap<ElementId, incular_gestures::FocusNodeAttachment>>,
    standalone_focus_geometry: Option<BTreeSet<ElementId>>,
    focus_geometry_stamp: Option<(u64, u64)>,
    pending_focus_attachment_revision: u64,
    hosted_scope_membership_dirty: bool,
    requested_focus_parents: BTreeMap<ElementId, incular_gestures::FocusNode>,
    resolved_focus_parents: BTreeMap<ElementId, ElementId>,
    resolved_focus_children: BTreeMap<ElementId, Vec<ElementId>>,
    focus_change_bindings: BTreeMap<ElementId, focus::FocusChangeBinding>,
    focus_semantics_bindings: Option<focus::FocusSemanticsBindings>,
    focus_semantic_actions_enabled: bool,
    /// Autofocus requests from newly mounted elements, consumed by the host
    /// after reconciliation and layout.
    mounted_autofocus: Vec<ElementId>,
    updated_autofocus: Vec<focus::UpdatedAutofocus>,
    named_route_focus: focus::NamedRouteFocus,
    hosted_focus_chain: HostedFocusChain,
    raw_observer_elements: BTreeSet<ElementId>,
    raw_listener_order: std::cell::Cell<u64>,
    focus_debug: focus::FocusDebug,
    #[cfg(feature = "devtools")]
    deep_trace: Option<DeepTraceCapture>,
    /// Temporary DevTools property overrides, re-applied when the
    /// application's own rebuild replaces an element's descriptor.
    #[cfg(feature = "devtools")]
    dev_overrides: HashMap<DevWidgetId, Vec<(String, DebugValue)>>,
    /// Dropped after the actual arena, layers and rendering resources.
    #[cfg(debug_assertions)]
    _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

#[derive(Default)]
struct PainterSemanticsDemand {
    changed: incular_core::reactivity::DependencySource,
    owner_epoch: Cell<u64>,
}

impl WidgetTree {
    /// Re-files `id` in the per-frame refresh indexes after its widget or
    /// environment changed.
    fn retrack(&mut self, id: ElementId) {
        let previous_semantics_demand = self.painter_semantics_demand_before_change();
        if let Some(element) = self.elements.get(id.0)
            && let Some(render) = self.renders.get(element.render.0)
        {
            if painting::snapshot::configuration(element.widget.kind()).is_some() {
                self.snapshot_boundaries.insert(element.render);
            } else if !self.snapshot_boundaries.is_empty() {
                self.snapshot_boundaries.remove(&element.render);
            }
            let tracked = self.tracked.track(id, element, render.object.kind());
            if tracked != element.tracked
                && let Some(element) = self.elements.get_mut(id.0)
            {
                element.tracked = tracked;
            }
        }
        self.notify_painter_semantics_demand_change(previous_semantics_demand);
        self.sync_focus_node_binding(id);
    }

    /// Stable identity of this tree for scroll-attachment ownership:
    /// pairs with viewport elements to name owners across trees.
    #[must_use]
    pub fn tree_id(&self) -> u64 {
        self.tree_id
    }
}

#[derive(Default)]
struct HostedFocusChain {
    target: Option<ElementId>,
    entries: Vec<(incular_gestures::FocusNode, bool)>,
    editor_keep_alive_aliases: Vec<ElementId>,
    raw_observers: Vec<(u64, ElementId)>,
    dirty: bool,
}

struct FocusCandidate {
    id: ElementId,
    bounds: Rect,
    order: Option<incular_gestures::FocusOrder>,
    sequence: usize,
}

enum FocusTraversalMember {
    Candidate(FocusCandidate),
    Group(FocusTraversalGroupMembers),
}

struct FocusTraversalGroupMembers {
    owner: Option<ElementId>,
    policy: FocusTraversalPolicyKind,
    order: Option<incular_gestures::FocusOrder>,
    members: Vec<FocusTraversalMember>,
}

impl FocusTraversalMember {
    fn direction_owner(&self) -> Option<ElementId> {
        match self {
            Self::Candidate(candidate) => Some(candidate.id),
            Self::Group(group) => group.owner,
        }
    }

    fn first_candidate(&self) -> Option<&FocusCandidate> {
        match self {
            Self::Candidate(candidate) => Some(candidate),
            Self::Group(group) => group.members.iter().find_map(Self::first_candidate),
        }
    }

    fn representative_bounds(&self) -> Rect {
        self.first_candidate()
            .map_or(Rect::default(), |candidate| candidate.bounds)
    }

    fn representative_order(&self) -> Option<&incular_gestures::FocusOrder> {
        match self {
            Self::Candidate(candidate) => candidate.order.as_ref(),
            Self::Group(group) => group.order.as_ref(),
        }
    }

    fn representative_sequence(&self) -> usize {
        self.first_candidate()
            .map_or(usize::MAX, |candidate| candidate.sequence)
    }
}

fn sort_focus_members(
    tree: &WidgetTree,
    policy: FocusTraversalPolicyKind,
    members: &mut Vec<FocusTraversalMember>,
) {
    match policy {
        FocusTraversalPolicyKind::WidgetOrder => {}
        FocusTraversalPolicyKind::ReadingOrder => {
            // Flutter's band-based reading order, read from registration order
            // so that ties keep widget order.
            members.compact_sort_by_key(|member| member.representative_sequence());
            focus_reading_order::sort_members(tree, members);
        }
        FocusTraversalPolicyKind::Ordered | FocusTraversalPolicyKind::OrderedWithWidgetOrder => {
            // The secondary policy establishes the stable ordering of
            // members with equal or absent explicit orders.
            members.compact_sort_by_key(|member| member.representative_sequence());
            if policy == FocusTraversalPolicyKind::Ordered {
                focus_reading_order::sort_members(tree, members);
            }
            members.compact_sort_by(|left, right| {
                match (left.representative_order(), right.representative_order()) {
                    (Some(left), Some(right)) => left.compare(right),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                }
            });
        }
    }
}

fn flatten_focus_group(
    tree: &WidgetTree,
    group: FocusTraversalGroupMembers,
    anchor: Option<ElementId>,
    use_custom_policy: bool,
    out: &mut Vec<ElementId>,
) {
    let current = use_custom_policy
        .then(|| anchor.and_then(|id| tree.focus_node_at(id)))
        .flatten();
    let order_group = |mut group: FocusTraversalGroupMembers| {
        if use_custom_policy
            && let Some(custom) =
                group
                    .owner
                    .and_then(|id| tree.elements.get(id.0))
                    .and_then(|entry| {
                        entry
                            .widget
                            .semantic_properties()
                            .custom_focus_policy
                            .as_ref()
                    })
        {
            let candidates = group
                .members
                .iter()
                .map(|member| crate::FocusTraversalCandidate {
                    node: member
                        .direction_owner()
                        .and_then(|id| tree.focus_node_at(id)),
                    bounds: member.representative_bounds(),
                    is_group: matches!(member, FocusTraversalMember::Group(_)),
                })
                .collect::<Vec<_>>();
            let indices = custom.sort(&candidates, current.as_ref());
            let mut slots: Vec<_> = group.members.into_iter().map(Some).collect();
            return indices
                .into_iter()
                .filter_map(|index| slots.get_mut(index).and_then(Option::take))
                .collect();
        }
        sort_focus_members(tree, group.policy, &mut group.members);
        group.members
    };
    let mut work = order_group(group).into_iter().rev().collect::<Vec<_>>();
    while let Some(member) = work.pop() {
        match member {
            FocusTraversalMember::Candidate(candidate) => out.push(candidate.id),
            FocusTraversalMember::Group(group) => work.extend(order_group(group).into_iter().rev()),
        }
    }
}

/// How one element affects the tickers below it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct TickerGate {
    mutes: bool,
    forces_frames: bool,
}

/// Elements visited by per-frame refresh passes, so those passes cost the
/// number of such elements instead of the size of the tree. Ordered sets keep
/// arena order, which is the order the passes observe.
#[derive(Default)]
struct TrackedElements {
    /// Render kinds `update_compositor` acts on; keep in sync with its match.
    compositor_nodes: BTreeSet<ElementId>,
    /// `compositor_nodes` in render arena order, the order a frame visits
    /// them. Rebuilt when `compositor_order_stale`; an element keeps its
    /// render object for life, so only membership can change it.
    compositor_order: Vec<(RenderObjectId, ElementId)>,
    compositor_order_stale: bool,
    /// The `compositor_nodes` that can have an animation to tick before
    /// layout: usually a few among many transforms, clips and effects.
    animated_nodes: BTreeSet<ElementId>,
    /// Elements that mute the tickers below them or make them ask for
    /// frames. Usually none, so a ticker need not look through its ancestors.
    ticker_gates: BTreeSet<ElementId>,
    /// `CompositedTransformFollower` render objects, whose semantics follow
    /// a leader placed elsewhere in the tree.
    followers: BTreeSet<ElementId>,
    text_fields: BTreeSet<ElementId>,
    selectable_texts: BTreeSet<ElementId>,
    /// Elements whose render object owns scroll state (overlay scrollbars).
    scroll_views: BTreeSet<ElementId>,
    /// Explicit overlays also need to paint even without an automatic scrollbar.
    raw_scrollbars: BTreeSet<ElementId>,
    sliver_viewports: BTreeSet<ElementId>,
    advanced_scrollers: BTreeSet<ElementId>,
    stateful_layout_builders: BTreeSet<ElementId>,
    /// `stateful_layout_builders` with each revision cell and the value the
    /// last refresh found built, so a frame only looks closer at builders
    /// whose revision moved. Rebuilt when `stateful_revisions_stale`.
    stateful_revisions: Vec<StatefulRevision>,
    /// A stateful builder was mounted, removed or given a new descriptor, or
    /// some builder's recorded revision was reset.
    stateful_revisions_stale: bool,
    /// [`layout_builder_resets`] when `stateful_revisions` was rebuilt.
    stateful_revisions_resets: u64,
    /// Elements whose widget declares a semantic sort key, a route barrier
    /// or a preserved child order: the inputs of sibling reading order
    /// besides geometry.
    semantic_order_inputs: BTreeSet<ElementId>,
    /// Bumped when such an element is filed, re-filed or dropped.
    semantic_order_epoch: u64,
    /// Mounted transparent wrappers with a newer static child descriptor.
    /// Drain before layout so paint-only updates do not dirty constraints.
    pending_static_scope_updates: BTreeSet<ElementId>,
    /// Only declarative updates and their pre-layout drain may defer a
    /// static rebuild; children found inside layout still build in place.
    batch_static_scope_updates: bool,
    sensitive_content_scopes: BTreeSet<ElementId>,
    /// Elements installing a `PlatformMenuBar`, which desktop hosts look up
    /// on every event-loop turn. Ordered like the element arena.
    platform_menus: BTreeSet<ElementId>,
    selection_boundaries: BTreeSet<ElementId>,
    notification_listeners: BTreeSet<ElementId>,
    transient_portals: BTreeSet<ElementId>,
    /// The last placement pass found all shown popups in their host
    /// stacks. Refiling or removing an element can change a live popup
    /// before the next layout, so both invalidate this shortcut.
    all_popups_grafted: bool,
    semantics_debuggers: BTreeSet<ElementId>,
    semantic_traversal_links: BTreeSet<ElementId>,
    child_semantics_delegates: BTreeSet<ElementId>,
    /// Elements whose semantics hide the siblings before them. Nearly every
    /// tree has none, which spares the semantics pass a look at each child
    /// of every node it enters.
    sibling_blockers: BTreeSet<ElementId>,
    /// `PlatformViewSurface` markers, whose placement the runtime reports.
    platform_views: BTreeSet<ElementId>,
    /// Buttons with bound actions, visited when the runtime prunes callbacks.
    action_owners: BTreeSet<ElementId>,
    /// Tap surfaces observe semantic actions in their own render subtree.
    tap_region_surfaces: BTreeSet<ElementId>,
    /// Enabled tap regions, shared by the raw and semantic dispatch paths.
    tap_regions: BTreeSet<ElementId>,
    /// Elements currently holding scroll-notification subscriptions.
    notification_subscribers: BTreeSet<ElementId>,
    /// Listener callbacks, source controllers or retained ancestry changed
    /// since the last subscription pass. Geometry and scroll offsets alone
    /// leave the existing registrations valid.
    notification_subscriptions_dirty: bool,
}

impl TrackedElements {
    /// The `scroll_views`, `advanced_scrollers` and `notification_listeners`
    /// bits of `membership`: every source and every listener of scroll
    /// notifications.
    const NOTIFICATION_INPUTS: u32 = (1 << 3) | (1 << 5) | (1 << 8);
    /// The `compositor_nodes` bit of `membership`.
    const COMPOSITOR_NODE: u32 = 1;
    /// The `stateful_layout_builders` bit of `membership`.
    const STATEFUL_LAYOUT_BUILDER: u32 = 1 << 6;

    /// Files `id` in the indexes its widget and render object belong to and
    /// returns its membership, one bit per index. Only indexes whose
    /// membership differs from `element.tracked` are touched, so mounting or
    /// updating an ordinary element costs no index operation at all.
    fn track(&mut self, id: ElementId, element: &Element, render: &RenderKind) -> u32 {
        self.all_popups_grafted = false;
        if element
            .widget
            .environment_value::<incular_config::ContentSensitivity>()
            .is_some()
        {
            self.sensitive_content_scopes.insert(id);
        } else if !self.sensitive_content_scopes.is_empty() {
            self.sensitive_content_scopes.remove(&id);
        }
        if element
            .environment_override
            .as_deref()
            .is_some_and(|scope| {
                scope
                    .value
                    .is::<crate::platform_widgets::PlatformMenuRetainedMarker>()
            })
        {
            self.platform_menus.insert(id);
        } else if !self.platform_menus.is_empty() {
            self.platform_menus.remove(&id);
        }
        if matches!(render, RenderKind::RawScrollbar { .. }) {
            if self.raw_scrollbars.insert(id) && cfg!(debug_assertions) {
                self.notification_subscriptions_dirty = true;
            }
        } else if !self.raw_scrollbars.is_empty()
            && self.raw_scrollbars.remove(&id)
            && cfg!(debug_assertions)
        {
            self.notification_subscriptions_dirty = true;
        }
        let semantics = element.widget.semantic_properties();
        if semantics.navigation_barrier_after_content
            || semantics.preserves_semantic_child_order
            || semantics::widget_sort_key(&element.widget).is_some()
        {
            self.semantic_order_inputs.insert(id);
            self.semantic_order_epoch += 1;
        } else if !self.semantic_order_inputs.is_empty() && self.semantic_order_inputs.remove(&id) {
            self.semantic_order_epoch += 1;
        }
        if semantics.traversal_parent.is_some() || semantics.traversal_child.is_some() {
            self.semantic_traversal_links.insert(id);
        } else if !self.semantic_traversal_links.is_empty() {
            self.semantic_traversal_links.remove(&id);
        }
        if semantics.child_configurations_delegate.is_some() {
            self.child_semantics_delegates.insert(id);
        } else if !self.child_semantics_delegates.is_empty() {
            self.child_semantics_delegates.remove(&id);
        }
        let tracked = Self::membership(element, render);
        // Hardly any update changes one, so keep the sets out of the way.
        let mut changed = tracked ^ element.tracked;
        while changed != 0 {
            let bit = changed.trailing_zeros();
            changed &= changed - 1;
            let set = self.index_mut(bit);
            if tracked & (1 << bit) != 0 {
                set.insert(id);
            } else {
                set.remove(&id);
            }
        }
        // Reuse the membership already computed above instead of classifying
        // every ordinary descriptor again. Old membership catches callback
        // removal; retained membership catches changed callbacks/controllers.
        if (tracked | element.tracked) & Self::NOTIFICATION_INPUTS != 0 {
            self.notification_subscriptions_dirty = true;
        }
        if (tracked ^ element.tracked) & Self::COMPOSITOR_NODE != 0 {
            self.compositor_order_stale = true;
        }
        if tracked & Self::COMPOSITOR_NODE != 0 && Self::may_animate(render) {
            self.animated_nodes.insert(id);
        } else if (tracked | element.tracked) & Self::COMPOSITOR_NODE != 0 {
            self.animated_nodes.remove(&id);
        }
        // Re-filing a stateful builder may swap its revision cell.
        if (tracked | element.tracked) & Self::STATEFUL_LAYOUT_BUILDER != 0 {
            self.stateful_revisions_stale = true;
        }
        tracked
    }

    /// The index each membership bit stands for.
    fn index_mut(&mut self, bit: u32) -> &mut BTreeSet<ElementId> {
        match bit {
            0 => &mut self.compositor_nodes,
            1 => &mut self.followers,
            2 => &mut self.text_fields,
            3 => &mut self.scroll_views,
            4 => &mut self.sliver_viewports,
            5 => &mut self.advanced_scrollers,
            6 => &mut self.stateful_layout_builders,
            7 => &mut self.selection_boundaries,
            8 => &mut self.notification_listeners,
            9 => &mut self.semantics_debuggers,
            10 => &mut self.transient_portals,
            11 => &mut self.sibling_blockers,
            12 => &mut self.platform_views,
            13 => &mut self.action_owners,
            14 => &mut self.tap_region_surfaces,
            15 => &mut self.tap_regions,
            16 => &mut self.ticker_gates,
            17 => &mut self.selectable_texts,
            _ => unreachable!("membership has eighteen bits"),
        }
    }

    /// The indexes an element belongs to, one bit each as in
    /// [`Self::index_mut`].
    fn membership(element: &Element, render: &RenderKind) -> u32 {
        let by_render = match render {
            RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. } => {
                Self::COMPOSITOR_NODE | 1 << 3
            }
            RenderKind::PersistentHeader { .. }
            | RenderKind::AnimationTicker { .. }
            | RenderKind::Translate { .. }
            | RenderKind::Transform { .. }
            | RenderKind::Scale { .. }
            | RenderKind::Affine { .. }
            | RenderKind::Rotation { .. }
            | RenderKind::FittedBox { .. }
            | RenderKind::Opacity { .. }
            | RenderKind::Blur { .. }
            | RenderKind::DropShadow { .. }
            | RenderKind::ColorFiltered { .. }
            | RenderKind::Blend { .. }
            | RenderKind::ShaderMask { .. }
            | RenderKind::BackdropFilter { .. } => Self::COMPOSITOR_NODE,
            RenderKind::TwoDimensionalScrollView { config } => {
                let mut styles = config.overscroll_styles.iter();
                let stretches =
                    styles.any(|style| *style != crate::scroll_behavior::OverscrollStyle::None);
                if stretches {
                    Self::COMPOSITOR_NODE | 1 << 3
                } else {
                    1 << 3
                }
            }
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Flow(delegate),
            } if !delegate.controllers().is_empty() => Self::COMPOSITOR_NODE,
            RenderKind::Follower { .. } => 1 << 1,
            _ => 0,
        };
        let by_widget = match element.widget.kind() {
            WidgetKind::TextField(_) => 1 << 2,
            WidgetKind::SelectableText { .. } => 1 << 17,
            WidgetKind::SliverViewport { .. } => 1 << 4,
            WidgetKind::ListWheelScrollView { .. }
            | WidgetKind::ListWheelViewport { .. }
            | WidgetKind::DraggableScrollableSheet { .. }
            | WidgetKind::TwoDimensionalScrollView { .. }
            | WidgetKind::TwoDimensionalViewport { .. } => 1 << 5,
            WidgetKind::LayoutBuilder {
                revision: Some(_), ..
            } => Self::STATEFUL_LAYOUT_BUILDER,
            WidgetKind::SelectionArea { .. }
            | WidgetKind::SelectionContainer { .. }
            | WidgetKind::SelectionListener { .. } => 1 << 7,
            WidgetKind::NotificationListener {
                callback: Some(_), ..
            } => 1 << 8,
            WidgetKind::SemanticsDebugger { .. } => 1 << 9,
            WidgetKind::RawInput { kind, .. } => match &**kind {
                RawInputKind::MetaData { data, .. }
                    if data.is::<crate::platform_view::PlatformViewMarker>() =>
                {
                    1 << 12
                }
                RawInputKind::TapRegionSurface => 1 << 14,
                RawInputKind::TapRegion { enabled: true, .. }
                | RawInputKind::TextFieldTapRegion { enabled: true, .. } => 1 << 15,
                _ => 0,
            },
            WidgetKind::Button(spec)
                if spec.action.0 != 0 || spec.hover_action.0 != 0 || spec.exit_action.0 != 0 =>
            {
                1 << 13
            }
            _ => 0,
        };
        let scope = element.environment_override.as_deref();
        let portal =
            scope.is_some_and(|scope| scope.value.is::<crate::transient::TransientPortalMarker>());
        let blocks = element.widget.semantic_properties().block_previous_siblings;
        let gates = Self::ticker_gate(element.widget.kind()) != TickerGate::default();
        by_render
            | by_widget
            | u32::from(portal) << 10
            | u32::from(blocks) << 11
            | u32::from(gates) << 16
    }

    /// What a widget of this kind does to the tickers below it: a hidden
    /// subtree that keeps no animations, or an explicit `TickerMode`.
    fn ticker_gate(kind: &WidgetKind) -> TickerGate {
        match kind {
            WidgetKind::Visibility {
                visible: false,
                hidden,
                ..
            } => TickerGate {
                mutes: !hidden.animation,
                forces_frames: false,
            },
            WidgetKind::LayoutBuilder {
                environment: Some(scope),
                ..
            } => scope
                .value
                .downcast_ref::<crate::environment::TickerModeScope>()
                .map_or_else(TickerGate::default, |mode| TickerGate {
                    mutes: !mode.enabled,
                    forces_frames: mode.force_frames,
                }),
            _ => TickerGate::default(),
        }
    }

    /// Whether a compositor node can tick an animation of its own. The kinds
    /// that only place or paint what they are given never do.
    fn may_animate(render: &RenderKind) -> bool {
        !matches!(
            render,
            RenderKind::Translate { .. }
                | RenderKind::Transform { .. }
                | RenderKind::Scale { .. }
                | RenderKind::Affine { .. }
                | RenderKind::Rotation { .. }
                | RenderKind::FittedBox { .. }
                | RenderKind::Opacity { .. }
                | RenderKind::Blur { .. }
                | RenderKind::DropShadow { .. }
                | RenderKind::ColorFiltered { .. }
                | RenderKind::Blend { .. }
                | RenderKind::ShaderMask { .. }
                | RenderKind::BackdropFilter { .. }
        )
    }

    /// Drops `id` from every index; `tracked` is its recorded membership.
    /// An element filed nowhere, as most are, costs nothing.
    fn untrack(&mut self, id: ElementId, tracked: u32) {
        self.all_popups_grafted = false;
        if !self.semantic_order_inputs.is_empty() && self.semantic_order_inputs.remove(&id) {
            self.semantic_order_epoch += 1;
        }
        if !self.sensitive_content_scopes.is_empty() {
            self.sensitive_content_scopes.remove(&id);
        }
        if !self.platform_menus.is_empty() {
            self.platform_menus.remove(&id);
        }
        if !self.raw_scrollbars.is_empty()
            && self.raw_scrollbars.remove(&id)
            && cfg!(debug_assertions)
        {
            self.notification_subscriptions_dirty = true;
        }
        if !self.semantic_traversal_links.is_empty() {
            self.semantic_traversal_links.remove(&id);
        }
        if !self.child_semantics_delegates.is_empty() {
            self.child_semantics_delegates.remove(&id);
        }
        if tracked != 0 {
            if tracked & Self::STATEFUL_LAYOUT_BUILDER != 0 {
                self.stateful_revisions_stale = true;
            }
            if tracked & Self::COMPOSITOR_NODE != 0 {
                self.compositor_order_stale = true;
                self.animated_nodes.remove(&id);
            }
            if tracked & Self::NOTIFICATION_INPUTS != 0 {
                self.notification_subscriptions_dirty = true;
            }
            let mut left = tracked;
            while left != 0 {
                self.index_mut(left.trailing_zeros()).remove(&id);
                left &= left - 1;
            }
        }
        self.pending_static_scope_updates.remove(&id);
        // Filed by the subscription pass, not by `track`.
        if !self.notification_subscribers.is_empty() {
            self.notification_subscribers.remove(&id);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InheritedDependencyKind {
    Build,
    Render,
    Effect,
}

/// Reused work lists of one transient placement pass.
#[derive(Default)]
struct TransientScratch {
    /// Portals still to resolve, sorted so the next one pops off the end.
    pending: Vec<(std::cmp::Reverse<usize>, std::cmp::Reverse<ElementId>)>,
    queued: FastHashSet<ElementId>,
    active: FastHashSet<crate::transient::TransientSurfaceId>,
}

/// One stateful layout builder as `refresh_stateful_layout_builders` last
/// saw it.
struct StatefulRevision {
    id: ElementId,
    revision: Rc<Cell<u64>>,
    /// The revision value the element had built when last checked.
    seen: u64,
}

impl StatefulRevision {
    /// Never a real revision, so the entry is checked in full.
    const UNSEEN: u64 = u64::MAX;
}

thread_local! {
    /// Counts `reset_layout_builder_state` calls that cleared a recorded
    /// revision. A reset changes what a builder must rebuild for without
    /// touching its revision cell, so every tree rescans its builders.
    static LAYOUT_BUILDER_RESETS: Cell<u64> = const { Cell::new(0) };
}

fn layout_builder_resets() -> u64 {
    LAYOUT_BUILDER_RESETS.get()
}
