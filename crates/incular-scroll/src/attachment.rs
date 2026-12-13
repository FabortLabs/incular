use std::{cell::Cell, rc::Rc};

use crate::{
    controller::{InitialOffset, ScrollController},
    physics::{ExtentPublication, ScrollPhysics},
};

use incular_config::Axis;
use incular_core::IdGenerator;

/// Process-wide sequence minting attachment identities. Allocation is
/// checked: exhaustion panics explicitly rather than wrapping, so an
/// identity is never reused and a handle kept past its release can never
/// alias a later attachment — including one created by another tree.
/// The 64-bit space makes exhaustion unreachable in practice; the panic
/// exists so wraparound can never silently break that guarantee.
static ATTACHMENT_SEQUENCE: IdGenerator = IdGenerator::new();

/// Diagnostic owner identity for an attachment request: names the widget
/// tree asking to drive the controller's metrics. A tree id alone cannot
/// distinguish two viewports in one tree, so this value carries no
/// authority — authority lives only in the [`MetricAttachment`] returned
/// on success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetricOwner {
    tree: u64,
}

impl MetricOwner {
    /// Names the requesting widget tree. Framework-internal.
    #[doc(hidden)]
    #[must_use]
    pub fn of_tree(tree: u64) -> Self {
        Self { tree }
    }

    /// The requesting tree, for diagnostics and conflict reporting.
    #[must_use]
    pub fn tree(self) -> u64 {
        self.tree
    }
}

/// Rejection from a metric-publication attempt: either the publishing
/// handle is not the live attachment, or — on the unattached path — a
/// live attachment owns the controller. Rejections happen before any
/// mutation, so extents, offset, revision, ownership, and notifications
/// are all preserved. The owning tree travels for diagnostics only; it
/// grants no power to mutate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MetricWriteError {
    /// The publishing handle is not the controller's live attachment:
    /// stale, released, or never attached. Nothing was written.
    #[error("metric attachment is not the live owner: refusing extent publication")]
    StaleAttachment,
    /// A live attachment owns the controller, so unattached publication
    /// is refused. Nothing was written.
    #[error(
        "scroll controller is owned by tree-{owner_tree}: refusing unattached extent publication"
    )]
    AttachedOwner {
        /// The owning tree, for diagnostics only.
        owner_tree: u64,
    },
    /// Both paired axes name the same controller, which cannot drive two
    /// positions. Rejected before borrowing or mutating either state, so
    /// nothing was written and nothing was claimed.
    #[error("paired axes name the same scroll controller, which cannot drive two positions")]
    AliasedController,
}

impl MetricWriteError {
    /// Reports the owning tree on a refused unattached write.
    /// Framework-internal: publishers report the live owner they found.
    #[doc(hidden)]
    pub fn attached(owner_tree: u64) -> Self {
        Self::AttachedOwner { owner_tree }
    }

    /// The owning tree on the unattached path, if any. Diagnostic only.
    #[must_use]
    pub fn owner_tree(&self) -> Option<u64> {
        match *self {
            Self::StaleAttachment | Self::AliasedController => None,
            Self::AttachedOwner { owner_tree } => Some(owner_tree),
        }
    }
}

/// Rejection from [`ScrollController::try_attach`]: the controller
/// already has a live owner. Both fields are diagnostics for reporting
/// the conflict; neither grants any power to release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentConflict {
    owner_tree: u64,
    attachment: u64,
}

impl AttachmentConflict {
    pub(crate) fn for_owner(live: StoredAttachment) -> Self {
        Self {
            owner_tree: live.tree,
            attachment: live.id,
        }
    }

    /// The tree holding the live attachment, for diagnostics.
    #[must_use]
    pub fn owner_tree(&self) -> u64 {
        self.owner_tree
    }

    /// The live attachment's identity, for diagnostics. A tree holding
    /// leases resolves its owning viewport by matching this value.
    #[must_use]
    pub fn attachment_id(&self) -> u64 {
        self.attachment
    }
}

/// Non-cloneable proof that one viewport drives a controller's metrics.
///
/// The handle is created only by a successful
/// [`ScrollController::try_attach`] on a free controller. Cloning the
/// controller never creates one: read-only clones and coordination
/// handles observe without owning. Only the live attachment releases;
/// a stale handle reports `false` and changes nothing, so an older
/// generation can never release a newer attachment.
///
/// Cleanup is scoped: explicit [`detach`](Self::detach) may notify,
/// while dropping a handle follows the silent teardown policy
/// ([`teardown`](Self::teardown)) and affects only its own live claim.
/// Explicit release followed by drop is therefore harmless, and a stale
/// drop can never touch a new owner.
pub struct MetricAttachment {
    controller: ScrollController,
    id: u64,
    tree: u64,
    announced: Cell<bool>,
    page_view: Cell<bool>,
}

impl Drop for MetricAttachment {
    /// Implicit silent teardown: releases the claim only if this handle
    /// is still the live attachment, then clears any open activity
    /// without notifying. Stale drops change nothing. This runs during
    /// unwinding too, so abandoned leases release deterministically
    /// instead of bricking the controller behind a dead owner.
    fn drop(&mut self) {
        self.teardown();
    }
}

impl std::fmt::Debug for MetricAttachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetricAttachment")
            .field("id", &self.id)
            .field("tree", &self.tree)
            .finish()
    }
}

impl MetricAttachment {
    pub(crate) fn new(controller: ScrollController, stored: StoredAttachment) -> Self {
        Self {
            controller,
            id: stored.id,
            tree: stored.tree,
            announced: Cell::new(false),
            page_view: Cell::new(stored.page_view),
        }
    }

    /// This attachment's unique identity, for diagnostics and
    /// lease bookkeeping. Never reused, even across trees.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The tree that created this attachment, for diagnostics.
    #[must_use]
    pub fn tree(&self) -> u64 {
        self.tree
    }

    /// The attached controller. The returned clone observes and drives
    /// values like any handle, but claims nothing by itself.
    #[must_use]
    pub fn controller(&self) -> &ScrollController {
        &self.controller
    }

    /// Updates the kind of a reused viewport. The ordinary same-kind
    /// path needs no controller borrow.
    #[doc(hidden)]
    pub fn set_page_viewport(&self, page_position: Option<bool>) {
        if self.page_view.get() == page_position.is_some() {
            return;
        }
        let mut state = self.controller.state.borrow_mut();
        if let Some(live) = state.metric_attachment.as_mut()
            && live.id == self.id
        {
            live.page_view = page_position.is_some();
            live.pending_page_dimensions = page_position.unwrap_or(false);
            live.viewport_published = false;
            self.page_view.set(live.page_view);
        }
    }

    /// Refreshes physical tolerances without inventing a layout change or
    /// sending a scroll notification. Stale leases cannot change them.
    #[doc(hidden)]
    pub fn set_device_pixel_ratio(&self, ratio: f32) {
        let mut state = self.controller.state.borrow_mut();
        if state
            .metric_attachment
            .is_some_and(|live| live.id == self.id)
            && let Some(physics) = &mut state.last_physics
        {
            *physics = physics.with_device_pixel_ratio(ratio);
        }
    }

    /// Publishes one viewport's complete metrics through this
    /// attachment: geometry and axis context commit together. Succeeds
    /// only while this handle is still the live owner; a stale handle
    /// fails without mutating anything — no extent, context, offset,
    /// revision, or notification changes. Success runs the single shared
    /// extent algorithm, identical to every other publication path.
    /// Framework-internal: attached viewports publish through the lease
    /// their tree holds.
    #[doc(hidden)]
    pub fn update_extents(&self, update: ViewportMetricsUpdate) -> Result<(), MetricWriteError> {
        self.publish_extents(update, None)
    }

    /// Publishes exact logical endpoints for a viewport whose items may
    /// occupy only negative indices or extend indefinitely in both directions.
    #[doc(hidden)]
    pub fn update_extents_with_bounds(
        &self,
        update: ViewportMetricsUpdate,
        bounds: ScrollBounds,
    ) -> Result<(), MetricWriteError> {
        self.publish_extents(update, Some(bounds))
    }

    fn publish_extents(
        &self,
        update: ViewportMetricsUpdate,
        bounds: Option<ScrollBounds>,
    ) -> Result<(), MetricWriteError> {
        let publication = {
            let mut state = self.controller.state.borrow_mut();
            if !state
                .metric_attachment
                .is_some_and(|live| live.id == self.id)
            {
                return Err(MetricWriteError::StaleAttachment);
            }
            ScrollController::commit_extent_state_with_bounds(&mut state, update, bounds)
        };
        self.controller.finish_extent_publication(publication);
        Ok(())
    }

    /// Makes the already measured box position visible to the incoming
    /// handle's attach callback. Unlike layout publication this is not a
    /// dimensions change: it sends no event and never touches page geometry.
    /// The caller still publishes the current layout after the callback.
    #[doc(hidden)]
    pub fn inherit_measured_box_position(&self, previous: &Self) -> bool {
        if self.controller == previous.controller || self.tree != previous.tree {
            return false;
        }
        let old = previous.controller.state.borrow();
        let mut new = self.controller.state.borrow_mut();
        if !old.metric_attachment.is_some_and(|live| {
            live.id == previous.id && live.viewport_published && !live.page_view
        }) || !new
            .metric_attachment
            .is_some_and(|live| live.id == self.id && !live.viewport_published && !live.page_view)
            || old.open_leading_extent
            || old.open_trailing_extent
            || new.pending_restored_offset.is_some()
            || old.fixed_viewport_offset
            || new.fixed_viewport_offset
        {
            return false;
        }
        if old.offset != new.offset {
            new.offset = old.offset;
            new.revision += 1;
        }
        new.content_extent = old.content_extent;
        new.viewport_extent = old.viewport_extent;
        new.min_offset = old.min_offset;
        new.max_offset = old.max_offset;
        new.open_leading_extent = false;
        new.open_trailing_extent = false;
        new.notification_context = old.notification_context;
        new.last_physics = old.last_physics;
        // Initial pixels belong to a newly created position, not this one.
        new.pending_initial_offset = None;
        new.pending_jump_offset = None;
        new.metric_attachment
            .as_mut()
            .expect("checked live lease")
            .viewport_published = true;
        true
    }

    /// Continues a retained PageView position while its route skips layout.
    /// A cold position carries a startup page without exposing dimensions.
    /// A measured position can keep its dimensions when the fraction matches.
    #[doc(hidden)]
    pub fn inherit_covered_page(&self, previous: &ScrollController, fraction: f32) {
        if self.controller.attachment_id() != Some(self.id) {
            return;
        }
        let measured_page = previous.page_for_handoff();
        let (startup, measured) = {
            let state = previous.state.borrow();
            let startup = match state.pending_initial_offset {
                Some(InitialOffset::Page { page, .. }) => Some(page),
                _ => state.cached_zero_page.or(measured_page),
            };
            let measured = measured_page.and_then(|page| {
                let live = state.metric_attachment?;
                let physics = state.last_physics?;
                if !live.viewport_published
                    || live.pending_page_dimensions
                    || physics.page_geometry_fraction() != Some(fraction)
                {
                    return None;
                }
                Some(ViewportMetricsUpdate {
                    content: state.content_extent,
                    leading: (-state.min_offset).max(0.),
                    trailing: None,
                    viewport: state.viewport_extent,
                    physics,
                    context: state.notification_context,
                    fixed_item_extent: None,
                    open_leading_extent: false,
                    open_trailing_extent: false,
                    correct_on_box_resize: false,
                    position_handoff: Some(ViewportPositionHandoff::Page(page)),
                })
            });
            (startup, measured)
        };
        if let Some(measured) = measured {
            // The new controller already owns this lease. No layout is
            // performed; publish the position's previous valid geometry.
            if self.update_extents(measured).is_ok() {
                self.finish_initial_page_layout();
            }
        } else if let Some(page) = startup {
            self.controller.defer_page(page, fraction);
        }
    }

    /// Notifies the controller only after the widget tree owns this lease.
    #[doc(hidden)]
    pub fn announce_attached(&self) {
        if self.controller.attachment_id() == Some(self.id) && !self.announced.replace(true) {
            self.controller.notify_viewport_lifecycle(true);
        }
    }

    /// Makes page reads available after this viewport successfully laid out its content.
    #[doc(hidden)]
    pub fn finish_initial_page_layout(&self) {
        let mut state = self.controller.state.borrow_mut();
        if let Some(live) = state.metric_attachment.as_mut()
            && live.id == self.id
        {
            live.pending_page_dimensions = false;
        }
    }

    /// Releases ownership when this attachment is still the live owner.
    /// Returns whether the release happened; a stale handle returns
    /// `false` without touching the current owner, its activity, or its
    /// metrics. State commits before this returns, so callers can notify
    /// afterwards without racing a half-released owner.
    pub fn release(&self) -> bool {
        let canceled = {
            let mut state = self.controller.state.borrow_mut();
            match state.metric_attachment {
                Some(live) if live.id == self.id => {
                    state.retire_startup_pixels(self.id);
                    state.metric_attachment = None;
                    if let Some(scope) = state.nested_body.take()
                        && state
                            .drive_delegate
                            .as_ref()
                            .and_then(|delegate| delegate.nested_coordinator())
                            .is_some_and(|coordinator| coordinator == scope)
                    {
                        state.drive_delegate = None;
                    }
                    state.pending_idle_snap = false;
                    state.cached_zero_page = None;
                    // Do not leave an awaitable request stranded in the
                    // detached position. Legacy untracked requests keep
                    // their existing pre-attach behavior.
                    state
                        .pending_animation
                        .take_if(|request| request.completion.is_some())
                }
                _ => return false,
            }
        };
        drop(canceled);
        true
    }

    /// Normal detach: releases ownership, then ends any open activity
    /// with its documented `End` notification. Ownership commits before
    /// the callback runs, so a listener reattaching during `End` finds
    /// the controller free; nothing after the callback can cancel an
    /// activity it starts. A stale handle ends nothing — it can never
    /// close another owner's activity. Framework-internal.
    #[doc(hidden)]
    pub fn detach(&self) {
        self.announce_detach();
        if self.release() {
            self.controller.end_activity();
        }
    }

    /// Delivers the old handle's lifecycle callback while it can still
    /// inspect the live position. A retained viewport can then transfer
    /// its activity before calling `detach` to complete the release.
    #[doc(hidden)]
    pub fn announce_detach(&self) {
        if self.announced.replace(false) && self.controller.attachment_id() == Some(self.id) {
            self.controller.notify_viewport_lifecycle(false);
        }
    }

    /// Teardown/unwind: releases ownership, then silently clears any
    /// open activity without notifying. Listeners belong to torn-down
    /// context by then — notifying from `Drop` could panic during
    /// unwinding — so the next `begin_activity` starts fresh instead of
    /// bricking on a stuck flag. A stale handle aborts nothing, so it
    /// can never cancel a new owner's activity. Repeated calls are
    /// harmless. Framework-internal.
    #[doc(hidden)]
    pub fn teardown(&self) {
        if self.release() {
            self.controller.abort_activity();
        }
    }
}

/// The retained position to continue when a viewport changes controllers.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub enum ViewportPositionHandoff {
    /// Ordinary scrolling retains a pixel offset.
    Pixels(f32),
    /// A page position retains a logical page even at zero viewport extent.
    Page(f32),
}

/// One viewport's complete metric publication: geometry plus the
/// axis/reversal context consumers use to interpret it. Authority and
/// content commit together — validate authority, commit context and
/// extents, release borrows, then notify — so context can never describe
/// a different publication than the geometry it accompanies. A missing
/// context leaves the stored one untouched (single-axis publishers that
/// carry no axis information).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportMetricsUpdate {
    /// Measured content extent, including any [`leading`](Self::leading)
    /// extent.
    pub content: f32,
    /// Scroll extent before offset zero: the position can scroll back to
    /// `-leading` (Flutter `minScrollExtent`). Zero for a viewport whose
    /// content starts at its leading edge.
    pub leading: f32,
    /// Measures the forward run independently of the reverse estimate.
    #[doc(hidden)]
    pub trailing: Option<f32>,
    /// Viewport extent.
    pub viewport: f32,
    /// Range policy applied to the axis.
    pub physics: ScrollPhysics,
    /// Axis context to commit with the geometry, if the publisher names
    /// one. `None` preserves whatever context is stored.
    pub context: Option<(Axis, bool)>,
    /// The fixed size of one item, for a fixed-extent position.
    pub fixed_item_extent: Option<f32>,
    /// Whether the leading end is not yet known.
    #[doc(hidden)]
    pub open_leading_extent: bool,
    /// Whether the trailing end is not yet known. The finite content value
    /// still governs indexable geometry and physical controller limits.
    #[doc(hidden)]
    pub open_trailing_extent: bool,
    /// The box viewport corrects its pixels before dimension policy on resize.
    #[doc(hidden)]
    pub correct_on_box_resize: bool,
    /// Existing position of a retained viewport that is changing controller.
    pub position_handoff: Option<ViewportPositionHandoff>,
}

/// Checked logical scroll endpoints, including ranges that do not contain
/// zero. Infinity is allowed at either open end, not as the only position.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollBounds {
    pub(crate) min: f32,
    pub(crate) max: f32,
}

impl ScrollBounds {
    #[must_use]
    pub fn new(min: f32, max: f32) -> Option<Self> {
        (min <= max && min != f32::INFINITY && max != f32::NEG_INFINITY)
            .then_some(Self { min, max })
    }
}

impl ViewportMetricsUpdate {
    /// Bundles a context-free publication (context preserved).
    /// Framework-internal alongside the publication paths below.
    #[doc(hidden)]
    #[must_use]
    pub fn new(content: f32, viewport: f32, physics: ScrollPhysics) -> Self {
        Self {
            content,
            leading: 0.,
            trailing: None,
            viewport,
            physics,
            context: None,
            fixed_item_extent: None,
            open_leading_extent: false,
            open_trailing_extent: false,
            correct_on_box_resize: false,
            position_handoff: None,
        }
    }

    /// Bundles a publication carrying its axis context.
    /// Framework-internal alongside the publication paths below.
    #[doc(hidden)]
    #[must_use]
    pub fn with_axis(
        content: f32,
        viewport: f32,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
    ) -> Self {
        Self {
            content,
            leading: 0.,
            trailing: None,
            viewport,
            physics,
            context: Some((axis, reverse)),
            fixed_item_extent: None,
            open_leading_extent: false,
            open_trailing_extent: false,
            correct_on_box_resize: false,
            position_handoff: None,
        }
    }

    /// Supplies the attached wheel's actual item extent.
    #[doc(hidden)]
    #[must_use]
    pub fn with_fixed_item_extent(mut self, item_extent: f32) -> Self {
        self.fixed_item_extent =
            (item_extent.is_finite() && item_extent > 0.).then_some(item_extent);
        self
    }

    /// Publishes an open leading end through metrics without changing
    /// the finite physical seek bounds.
    #[doc(hidden)]
    #[must_use]
    pub fn with_open_leading_extent(mut self, open: bool) -> Self {
        self.open_leading_extent = open;
        self
    }

    /// Publishes an open trailing end through metrics without treating
    /// infinity as a finite index or paint extent.
    #[doc(hidden)]
    #[must_use]
    pub fn with_open_trailing_extent(mut self, open: bool) -> Self {
        self.open_trailing_extent = open;
        self
    }

    /// Distinguishes the single-child box layout correction from sliver range adjustment.
    #[doc(hidden)]
    #[must_use]
    pub fn with_box_resize_correction(mut self, owns_box_position: bool) -> Self {
        self.correct_on_box_resize = owns_box_position;
        self
    }

    /// Continues a retained position in pixels or pages through a controller replacement.
    #[doc(hidden)]
    #[must_use]
    pub fn with_position_handoff(mut self, handoff: Option<ViewportPositionHandoff>) -> Self {
        self.position_handoff = handoff;
        self
    }

    /// Supplies the forward extent without losing precision when a much
    /// larger reverse estimate already contributes to total content.
    #[doc(hidden)]
    #[must_use]
    pub fn with_trailing(mut self, trailing: f32) -> Self {
        self.trailing = Some(trailing);
        self
    }

    /// The same publication with `leading` scroll extent before offset zero.
    /// Framework-internal alongside the publication paths below.
    #[doc(hidden)]
    #[must_use]
    pub fn with_leading(mut self, leading: f32) -> Self {
        self.leading = leading;
        self
    }
}

impl ScrollController {
    /// Paired unattached publication: validates both controllers before
    /// committing either, so a rejection leaves the pair exactly as it
    /// was. Both states commit under their locks with no callbacks in
    /// between; borrows release before either axis dispatches.
    /// Framework-internal: two-dimensional models publish here while
    /// free; attached viewports use
    /// [`publish_attached_pair`](Self::publish_attached_pair).
    #[doc(hidden)]
    pub fn update_extent_pair(
        horizontal: &ScrollController,
        horizontal_extents: ViewportMetricsUpdate,
        vertical: &ScrollController,
        vertical_extents: ViewportMetricsUpdate,
    ) -> Result<(), MetricWriteError> {
        let (horizontal_effects, vertical_effects) = commit_extent_pair(
            horizontal,
            horizontal_extents,
            vertical,
            vertical_extents,
            PairAuthority::Unattached,
        )?;
        horizontal.finish_extent_publication(horizontal_effects);
        vertical.finish_extent_publication(vertical_effects);
        Ok(())
    }

    /// Paired attached publication: both handles must be their
    /// controllers' live attachments (each verified against its own
    /// controller), or nothing commits. Framework-internal: the retained
    /// tree lends its axis pair for the call.
    #[doc(hidden)]
    pub fn publish_attached_pair(
        horizontal: &ScrollController,
        horizontal_lease: &MetricAttachment,
        horizontal_extents: ViewportMetricsUpdate,
        vertical: &ScrollController,
        vertical_lease: &MetricAttachment,
        vertical_extents: ViewportMetricsUpdate,
    ) -> Result<(), MetricWriteError> {
        let (horizontal_effects, vertical_effects) = commit_extent_pair(
            horizontal,
            horizontal_extents,
            vertical,
            vertical_extents,
            PairAuthority::Attached(horizontal_lease, vertical_lease),
        )?;
        horizontal.finish_extent_publication(horizontal_effects);
        vertical.finish_extent_publication(vertical_effects);
        Ok(())
    }
}

/// Which authority a paired commit validates. Unattached pairs require
/// both controllers free; attached pairs require each handle live on
/// its own controller.
#[derive(Clone, Copy)]
enum PairAuthority<'a> {
    Unattached,
    Attached(&'a MetricAttachment, &'a MetricAttachment),
}

/// Validates controller identities and both authorities, then commits
/// both states with no application callbacks or restoration effects in
/// between. Returns the per-axis publications for the caller to finish
/// after all state borrows release.
///
/// Notification ordering versus atomic commitment: both states are final
/// before either axis dispatches, so a listener observing the first
/// axis's notification already sees the committed pair. Dispatch order
/// is horizontal-then-vertical, and reentrant listeners may change
/// either controller before its turn — historical notifications then
/// describe superseded states, which is expected: the commit was
/// atomic, the callbacks never are.
fn commit_extent_pair(
    horizontal: &ScrollController,
    horizontal_extents: ViewportMetricsUpdate,
    vertical: &ScrollController,
    vertical_extents: ViewportMetricsUpdate,
    authority: PairAuthority<'_>,
) -> Result<(ExtentPublication, ExtentPublication), MetricWriteError> {
    // Identity first: one controller cannot drive two positions. This
    // runs before borrowing or mutating, so aliasing never deadlocks
    // the two state borrows below and never mutates.
    if Rc::ptr_eq(&horizontal.state, &vertical.state) {
        return Err(MetricWriteError::AliasedController);
    }
    // Fixed borrow order on distinct states; both guards drop before any
    // callback below can reenter either controller.
    let mut horizontal_state = horizontal.state.borrow_mut();
    let mut vertical_state = vertical.state.borrow_mut();
    match authority {
        PairAuthority::Unattached => {
            if let Some(live) = horizontal_state.metric_attachment {
                return Err(MetricWriteError::attached(live.tree));
            }
            if let Some(live) = vertical_state.metric_attachment {
                return Err(MetricWriteError::attached(live.tree));
            }
        }
        PairAuthority::Attached(horizontal_lease, vertical_lease) => {
            // Each handle must name its own controller as well as the
            // live attachment: a crossed pair refuses instead of
            // publishing to the wrong record.
            if !Rc::ptr_eq(&horizontal_lease.controller.state, &horizontal.state)
                || !Rc::ptr_eq(&vertical_lease.controller.state, &vertical.state)
            {
                return Err(MetricWriteError::StaleAttachment);
            }
            match horizontal_state.metric_attachment {
                Some(live) if live.id == horizontal_lease.id => {}
                _ => return Err(MetricWriteError::StaleAttachment),
            }
            match vertical_state.metric_attachment {
                Some(live) if live.id == vertical_lease.id => {}
                _ => return Err(MetricWriteError::StaleAttachment),
            }
        }
    }
    let horizontal_effects =
        ScrollController::commit_extent_state(&mut horizontal_state, horizontal_extents);
    let vertical_effects =
        ScrollController::commit_extent_state(&mut vertical_state, vertical_extents);
    Ok((horizontal_effects, vertical_effects))
}

/// The controller's current owner record: attachment identity plus the
/// owning tree as a diagnostic. The identity decides release; the tree
/// id only names the owner in conflict reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StoredAttachment {
    pub(crate) id: u64,
    /// The mounted position's identity. It starts as the attachment id and
    /// is renewed when replacement physics recreate the position, while the
    /// lease, and every gesture keyed by it, carries on.
    pub(crate) position: u64,
    pub(crate) tree: u64,
    pub(crate) page_view: bool,
    pub(crate) viewport_published: bool,
    pub(crate) pending_page_dimensions: bool,
}

impl StoredAttachment {
    pub(crate) fn mint(tree: u64, page_position: Option<bool>) -> Self {
        let id = ATTACHMENT_SEQUENCE.next();
        Self {
            id,
            position: id,
            tree,
            page_view: page_position.is_some(),
            viewport_published: false,
            pending_page_dimensions: page_position.unwrap_or(false),
        }
    }

    /// Flutter's `Scrollable._updatePosition`: a new position that absorbs
    /// the old one's pixels, dimensions and activity.
    pub(crate) fn recreate_position(&mut self) {
        self.position = ATTACHMENT_SEQUENCE.next();
    }
}
