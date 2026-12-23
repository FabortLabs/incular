//! Declarative navigation, restoration scopes, application roots, and multi-view widgets.

use crate::{
    Positioned, TransientDismissPolicy, TransientDismissReason, TransientPlacement,
    TransientPresentation, TransientRole, Widget,
    transient::{TransientPlacementOverride, TransientPortalMarker},
    tree::{ElementId, RetainedState},
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

thread_local! {
    static NEXT_PORTAL_SHOW: Cell<u64> = const { Cell::new(1) };
}

#[derive(Default)]
struct OverlayPortalVisibility {
    pending_order: Cell<Option<u64>>,
    target: RefCell<Option<PortalAttachment>>,
}

struct PortalAttachment {
    owner: PortalOwner,
    state: Weak<MountedOverlayPortal>,
}

struct MountedOverlayPortal {
    order: Cell<Option<u64>>,
    revision: RefCell<Rc<Cell<u64>>>,
}

impl RetainedState for MountedOverlayPortal {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        self.revision.replace(revision);
    }
}

impl MountedOverlayPortal {
    fn invalidate(&self) {
        let revision = self.revision.borrow();
        revision.set(revision.get().wrapping_add(1));
        incular_animation::scheduler::schedule_frame();
    }
}

/// Controller declaration and the mount-scoped visibility it will drive.
#[derive(Clone)]
pub(crate) struct PortalBinding {
    pub(crate) controller: OverlayPortalController,
    state: Rc<MountedOverlayPortal>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PortalOwner {
    pub(crate) tree: u64,
    pub(crate) element: ElementId,
}

/// Owned only by the live retained tree, never by a cloned declaration.
pub(crate) struct PortalControllerLease {
    controller: OverlayPortalController,
    owner: PortalOwner,
}

impl PortalControllerLease {
    pub(crate) fn matches(&self, controller: &OverlayPortalController) -> bool {
        Rc::ptr_eq(&self.controller.0, &controller.0)
    }
}

impl Drop for PortalControllerLease {
    fn drop(&mut self) {
        let attachment = self.controller.0.target.borrow_mut().take();
        debug_assert!(attachment.is_some_and(|attachment| attachment.owner == self.owner));
        // An attached show belongs to the mounted portal. Detaching does
        // not copy it back as a pending show on the controller.
    }
}

/// Opens or hides one retained OverlayPortal without rebuilding its parent.
/// A show can be queued before mounting; showing again raises the existing
/// overlay among controller-managed siblings without replacing its child.
#[derive(Clone, Default)]
pub struct OverlayPortalController(Rc<OverlayPortalVisibility>);

impl OverlayPortalController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn show(&self) {
        let order = NEXT_PORTAL_SHOW.with(|next| {
            let order = next.get();
            next.set(order.wrapping_add(1));
            order
        });
        if let Some(state) = self.mounted() {
            state.order.set(Some(order));
            state.invalidate();
        } else {
            self.0.pending_order.set(Some(order));
            incular_animation::scheduler::schedule_frame();
        }
    }

    pub fn hide(&self) {
        if let Some(state) = self.mounted() {
            if state.order.take().is_some() {
                state.invalidate();
            }
        } else if self.0.pending_order.take().is_some() {
            incular_animation::scheduler::schedule_frame();
        }
    }

    #[must_use]
    pub fn is_showing(&self) -> bool {
        self.mounted().map_or_else(
            || self.0.pending_order.get().is_some(),
            |state| state.order.get().is_some(),
        )
    }

    fn mounted(&self) -> Option<Rc<MountedOverlayPortal>> {
        self.0.target.borrow().as_ref()?.state.upgrade()
    }
}

impl PortalBinding {
    pub(crate) fn try_attach(
        &self,
        owner: PortalOwner,
    ) -> Result<PortalControllerLease, PortalOwner> {
        let mut target = self.controller.0.target.borrow_mut();
        if let Some(existing) = target.as_ref() {
            return Err(existing.owner);
        }
        self.state.order.set(
            self.state
                .order
                .get()
                .max(self.controller.0.pending_order.take()),
        );
        *target = Some(PortalAttachment {
            owner,
            state: Rc::downgrade(&self.state),
        });
        Ok(PortalControllerLease {
            controller: self.controller.clone(),
            owner,
        })
    }
}

#[derive(Clone, Copy)]
struct OverlayInsets {
    padding: incular_config::EdgeInsets,
    view_insets: incular_config::EdgeInsets,
    view_padding: incular_config::EdgeInsets,
}

#[derive(Clone, Copy)]
pub(crate) struct OverlayHosts {
    view: Option<crate::ViewId>,
    nearest: OverlayInsets,
    root: OverlayInsets,
    pub(crate) uses_rendered_bounds: bool,
    has_measured_overlay: bool,
}

fn overlay_view(context: &crate::BuildContext<'_>) -> Option<crate::ViewId> {
    crate::View::maybe_of(context).map(|view| view.id)
}

fn overlay_hosts(
    context: &crate::BuildContext<'_>,
    view: Option<crate::ViewId>,
) -> Option<OverlayHosts> {
    crate::LookupBoundary::depend_on::<OverlayHosts>(context).filter(|hosts| hosts.view == view)
}

/// An explicit manual Overlay presents menus in the view instead of
/// asking the desktop backend to create a separate popup surface.
pub(crate) fn has_measured_overlay(context: &crate::BuildContext<'_>) -> bool {
    overlay_hosts(context, overlay_view(context)).is_some_and(|hosts| hosts.has_measured_overlay)
}

/// Declares a contextual overlay host for descendant portals.
///
/// Portal content receives this host's safe-area and occlusion insets
/// while retaining its declaration-site direction, locale and text scale.
/// Root selection does not reach through a view or lookup boundary.
/// Context-only hosts share the view's transient surface; a manual Overlay
/// can bind its own retained bounds within that surface.
#[derive(Clone)]
pub struct OverlayHost {
    child: Widget,
    uses_rendered_bounds: bool,
}

impl OverlayHost {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            uses_rendered_bounds: false,
        }
    }

    /// Bridges a manual Overlay's measured render bounds to its in-view portals.
    #[doc(hidden)]
    #[must_use]
    pub fn with_rendered_bounds(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            uses_rendered_bounds: true,
        }
    }
}

impl From<OverlayHost> for Widget {
    fn from(value: OverlayHost) -> Self {
        crate::Builder::new(move |context| {
            let padding = context.media_query_padding();
            let view_insets = context.media_query_view_insets();
            let view_padding = context.media_query_view_padding();
            let nearest = match (padding, view_insets, view_padding) {
                (Some(padding), Some(view_insets), Some(view_padding)) => OverlayInsets {
                    padding,
                    view_insets,
                    view_padding,
                },
                _ => {
                    // A separate host view may publish its metrics directly,
                    // without a declarative MediaQuery around the overlay.
                    let metrics = context.effective_media_query();
                    OverlayInsets {
                        padding: padding.unwrap_or(metrics.safe_insets),
                        view_insets: view_insets.unwrap_or(metrics.view_insets),
                        view_padding: view_padding.unwrap_or(metrics.view_padding),
                    }
                }
            };
            let view = overlay_view(context);
            let parent = overlay_hosts(context, view);
            let root = parent.map_or(nearest, |hosts| hosts.root);
            Widget::environment_scope(
                OverlayHosts {
                    view,
                    nearest,
                    root,
                    uses_rendered_bounds: value.uses_rendered_bounds,
                    has_measured_overlay: value.uses_rendered_bounds
                        || parent.is_some_and(|hosts| hosts.has_measured_overlay),
                },
                value.child.clone(),
            )
        })
        .into()
    }
}

fn overlay_media_child(child: Widget, root_overlay: bool) -> Widget {
    crate::Builder::new(move |context| {
        let Some(hosts) = overlay_hosts(context, overlay_view(context)) else {
            return child.clone();
        };
        let insets = if root_overlay {
            hosts.root
        } else {
            hosts.nearest
        };
        let mut data = context.effective_media_query();
        data.safe_insets = insets.padding;
        data.view_insets = insets.view_insets;
        data.view_padding = insets.view_padding;
        crate::MediaQuery::with_text_scaler(
            data,
            crate::MediaQuery::text_scaler_of(context),
            child.clone(),
        )
    })
    .into()
}

/// A semantic portal for transient content.
///
/// The retained portal keeps its anchor and transient content associated even
/// when a desktop backend lifts the transient into a separate native popup
/// surface. The current stable desktop backend can preserve the same contract
/// with an in-view overlay until native popup roles are available.
#[derive(Clone)]
pub struct OverlayPortal {
    show_overlay: bool,
    controller: Option<OverlayPortalController>,
    overlay_child: Option<Widget>,
    barrier_child: Option<Widget>,
    presentation: TransientPresentation,
    role: TransientRole,
    placement: Option<TransientPlacement>,
    anchor_override: Option<incular_core::Rect>,
    dismiss_policy: Option<TransientDismissPolicy>,
    on_dismiss: Option<Rc<dyn Fn(TransientDismissReason) + 'static>>,
    root_overlay: bool,
    tooltip_timer: Option<crate::RawTooltipController>,
    layout_slot: Option<crate::transient::OverlayLayoutSlot>,
    child: Widget,
}

impl OverlayPortal {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            show_overlay: false,
            controller: None,
            overlay_child: None,
            barrier_child: None,
            presentation: TransientPresentation::Auto,
            role: TransientRole::Popover,
            placement: None,
            anchor_override: None,
            dismiss_policy: None,
            on_dismiss: None,
            root_overlay: false,
            tooltip_timer: None,
            layout_slot: None,
            child: child.into(),
        }
    }

    /// Uses this controller for visibility and show ordering instead of the
    /// declarative `show` flag. Replacing it keeps the mounted popup and
    /// its stacking order unless the replacement queued a more recent show.
    /// Use one controller per mounted portal.
    #[must_use]
    pub fn controller(mut self, controller: OverlayPortalController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Builds overlay content only while visible, in the declaration's
    /// inherited context with insets from its target [`OverlayHost`].
    /// Content that returns a [`Positioned`] to place itself needs
    /// [`Self::overlay_child_layout_builder`].
    #[must_use]
    pub fn overlay_child_builder(
        self,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>) -> Widget + 'static,
    ) -> Self {
        self.overlay_child(crate::Builder::new(builder))
    }

    /// Builds after anchor layout in the target overlay's coordinates.
    ///
    /// The callback receives the anchor's local size, its full paint matrix,
    /// and the overlay size. A top-level [`Positioned`] uses the overlay's
    /// coordinates directly. Only the resulting content takes pointer hits.
    #[must_use]
    pub fn overlay_child_layout_builder(
        self,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, crate::OverlayChildLayoutInfo) -> Widget
        + 'static,
    ) -> Self {
        let mut portal =
            self.overlay_child_geometry_builder(move |context, geometry| match geometry {
                Some(geometry) => builder(context, geometry.info),
                None => crate::SizedBox::shrink().into(),
            });
        if let Some(slot) = &mut portal.layout_slot {
            slot.public_layout_info_only = true;
        }
        portal
    }

    // Built-in overlays that use only their own children or the projected
    // anchor bounds don't have to walk the full paint matrix chain.
    pub(crate) fn overlay_child_bounds_builder(
        self,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, crate::OverlayChildLayoutInfo) -> Widget
        + 'static,
    ) -> Self {
        self.overlay_child_geometry_builder(move |context, geometry| {
            builder(context, geometry.unwrap_or_default().info)
        })
    }

    pub(crate) fn overlay_child_geometry_builder(
        mut self,
        builder: impl for<'a> Fn(
            &crate::BuildContext<'a>,
            Option<crate::transient::OverlayLayoutGeometry>,
        ) -> Widget
        + 'static,
    ) -> Self {
        let slot = crate::transient::OverlayLayoutSlot::default();
        let info = slot.info.clone();
        let child = Widget::stateful_builder(slot.revision.clone(), move |context| {
            builder(context, info.get())
        });
        // The layout builder's output is a direct child of Flutter's
        // overlay theater. Give its parent data the same interpretation,
        // including Positioned returned through a transparent builder.
        self.overlay_child = Some(
            crate::Stack::new([child])
                .fit(incular_config::StackFit::Passthrough)
                .clip_behavior(incular_config::Clip::None)
                .into(),
        );
        self.layout_slot = Some(slot);
        self
    }

    /// Precludes detached paint and hits without losing the requested
    /// visibility or focus. The geometry pass keeps tracking the anchor.
    pub(crate) fn suspend_layout_overlay_outside_viewport(mut self) -> Self {
        if let Some(slot) = self.layout_slot.as_mut() {
            slot.suspend_outside_viewport = true;
        }
        self
    }

    /// Sets the overlay content. A [`Positioned`] places itself in the
    /// overlay, as in Flutter; anything else goes where the placement puts it.
    #[must_use]
    pub fn overlay_child(mut self, overlay: impl Into<Widget>) -> Self {
        let overlay = overlay.into();
        if matches!(overlay.kind(), crate::WidgetKind::Positioned { .. }) {
            return self.overlay_child_layout_builder(move |_, _| overlay.clone());
        }
        self.overlay_child = Some(overlay);
        self
    }

    /// Adds an owning-view barrier used by overlay presentation for outside
    /// activation/dismissal. It is deliberately separate from popup content so
    /// a native surface backend never mistakes the full-window barrier for the
    /// popup's geometry.
    #[must_use]
    pub fn barrier_child(mut self, barrier: impl Into<Widget>) -> Self {
        self.barrier_child = Some(barrier.into());
        self
    }

    #[must_use]
    pub fn presentation(mut self, presentation: TransientPresentation) -> Self {
        self.presentation = presentation;
        self
    }

    #[must_use]
    pub fn role(mut self, role: TransientRole) -> Self {
        self.role = role;
        self
    }

    #[must_use]
    pub fn placement(mut self, placement: TransientPlacement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// Overrides the retained anchor geometry with a view-local logical rect.
    /// Context menus use a zero-size rect at the pointer position.
    #[must_use]
    pub fn anchor_rect(mut self, anchor: incular_core::Rect) -> Self {
        self.anchor_override = Some(anchor);
        self
    }

    #[must_use]
    pub fn anchor_point(mut self, point: incular_core::Offset) -> Self {
        self.anchor_override = Some(incular_core::Rect::from_origin_size(
            point,
            incular_core::Size::ZERO,
        ));
        self
    }

    #[must_use]
    pub fn dismiss_policy(mut self, policy: TransientDismissPolicy) -> Self {
        self.dismiss_policy = Some(policy);
        self
    }

    #[must_use]
    pub fn on_dismiss(mut self, callback: impl Fn(TransientDismissReason) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(callback));
        self
    }

    pub(crate) fn tooltip_timer(mut self, controller: crate::RawTooltipController) -> Self {
        self.tooltip_timer = Some(controller);
        self
    }

    /// Forces this transient to ignore any enclosing transient portal when
    /// determining its retained overlay parent. This is the neutral owner for
    /// Material's `use_root_overlay` policy.
    #[must_use]
    pub fn root_overlay(mut self, root: bool) -> Self {
        self.root_overlay = root;
        self
    }

    #[must_use]
    pub fn show(mut self, show: bool) -> Self {
        self.show_overlay = show;
        self
    }

    /// This portal as a zero-sized stack child, or nothing while it shows
    /// nothing. For portals without an anchor child to keep mounted.
    pub(crate) fn zero_sized_while_shown(self) -> Option<Widget> {
        debug_assert!(self.controller.is_none(), "a controller needs its portal");
        self.show_overlay.then(|| {
            crate::Positioned::new(self)
                .left(0.)
                .top(0.)
                .width(0.)
                .height(0.)
                .into()
        })
    }
}

/// The key of an `OverlayPortal`'s anchor inside its stack, which keeps the
/// anchor's element while the barrier and popup come and go.
const OVERLAY_PORTAL_ANCHOR_KEY: u64 = 0x6f76_6572_6c61_7900;

/// Wraps the caller child in the anchor element. The wrapper, not
/// the child, carries [`OVERLAY_PORTAL_ANCHOR_KEY`], so the caller's own key
/// survives (Flutter passes `widget.child` through unchanged).
fn anchor_wrapper(child: Widget) -> Widget {
    let wrapper: Widget = crate::Stack::new([child])
        .fit(incular_config::StackFit::Passthrough)
        .clip_behavior(incular_config::Clip::None)
        .into();
    wrapper.with_key(OVERLAY_PORTAL_ANCHOR_KEY)
}

impl From<OverlayPortal> for Widget {
    fn from(mut value: OverlayPortal) -> Self {
        let Some(controller) = value.controller.take() else {
            return OverlayPortal::build(value, None, None);
        };
        Widget::mount_scoped_builder(
            |revision| MountedOverlayPortal {
                order: Cell::new(None),
                revision: RefCell::new(revision),
            },
            move |state, _| {
                // Preview the attachment's result before reconciliation so
                // the visible child's element is never temporarily removed.
                let order = state.order.get().max(controller.0.pending_order.get());
                let mut value = value.clone();
                value.show_overlay = order.is_some();
                OverlayPortal::build(
                    value,
                    order,
                    Some(PortalBinding {
                        controller: controller.clone(),
                        state: state.clone(),
                    }),
                )
            },
        )
    }
}

impl OverlayPortal {
    fn build(value: Self, show_order: Option<u64>, controller: Option<PortalBinding>) -> Widget {
        let popup = value
            .overlay_child
            .clone()
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        let positioner = popup
            .environment_value::<TransientPlacementOverride>()
            .copied();
        let placement = value
            .placement
            .or_else(|| positioner.map(|override_| override_.placement))
            .unwrap_or_default();
        let anchor_override = value
            .anchor_override
            .or_else(|| positioner.and_then(|override_| override_.anchor_override));
        let dismiss_policy = value
            .dismiss_policy
            .unwrap_or_else(|| TransientDismissPolicy::for_role(value.role));
        let on_dismiss = value.on_dismiss.clone();
        let marker;
        let child = if value.show_overlay {
            // A transient never participates in the owning stack's intrinsic
            // size. The retained placement pass measures this positioned child
            // independently and assigns its final offset after root layout.
            // An all-null Positioned is non-positioned (like Flutter's
            // StackParentData), so give the placeholder an explicit corner.
            let popup: Widget = Positioned::new(overlay_media_child(popup, value.root_overlay))
                .left(0.)
                .top(0.)
                .into();
            let mut children = Vec::with_capacity(3);
            if let Some(barrier) = value.barrier_child {
                children.push(barrier);
            }
            // The barrier belongs behind the anchor. Besides matching paint
            // order, this lets an open menu's own anchor remain interactive so
            // clicking it can toggle the menu closed instead of being consumed
            // by the full-view dismissal layer.
            let anchor_child_index = children.len();
            children.push(anchor_wrapper(value.child));
            let popup_child_index = children.len();
            children.push(popup);
            marker = TransientPortalMarker {
                role: value.role,
                presentation: value.presentation,
                placement,
                anchor_override,
                dismiss_policy,
                on_dismiss: on_dismiss.clone(),
                root_overlay: value.root_overlay,
                tooltip_timer: value.tooltip_timer,
                show: true,
                show_order,
                controller,
                anchor_child_index,
                popup_child_index,
                layout_slot: value.layout_slot,
            };
            let stack: Widget = crate::Stack::new(children)
                .fit(incular_config::StackFit::Passthrough)
                .clip_behavior(incular_config::Clip::None)
                .into();
            stack.semantics(
                crate::internal::ExplicitSemantics::new(
                    incular_semantics::SemanticRole::GenericContainer,
                )
                .state(incular_semantics::SemanticState {
                    // The Stack sizes to the anchor, but the overlay is
                    // placed in the owning view and can extend beyond it.
                    hit_test_children_outside_bounds: true,
                    ..Default::default()
                }),
            )
        } else {
            marker = TransientPortalMarker {
                role: value.role,
                presentation: value.presentation,
                placement,
                anchor_override,
                dismiss_policy,
                on_dismiss,
                root_overlay: value.root_overlay,
                tooltip_timer: value.tooltip_timer,
                show: false,
                show_order: None,
                controller,
                anchor_child_index: 0,
                popup_child_index: 0,
                layout_slot: None,
            };
            // The same keyed stack as when shown, so toggling the overlay
            // keeps the anchor's element and state, as Flutter's
            // `OverlayPortal` keeps its child.
            crate::Stack::new([anchor_wrapper(value.child)])
                .fit(incular_config::StackFit::Passthrough)
                .clip_behavior(incular_config::Clip::None)
                .into()
        };
        Widget::environment_scope(marker, child)
    }
}
