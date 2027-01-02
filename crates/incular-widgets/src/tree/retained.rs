//! Retained-tree construction, identity, inspection, and public overlay hooks.

use super::*;

#[cfg(feature = "devtools")]
mod picture_owners;

use crate::environment::{ContentSensitivity, ContentSensitivityDelivery, SensitiveContentHost};
use crate::platform_widgets::PlatformMenuRetainedMarker;
use crate::transient::{
    RetainedTransientPlacement, TransientPlacementInput, TransientPortalMarker, TransientSurfaceId,
    TransientSurfaceSnapshot, place_transient,
};

type SemanticsEventHandler = Rc<dyn Fn(Option<SemanticNodeId>, incular_platform::SemanticsEvent)>;

pub(super) type TransientPortalEntry = (
    TransientSurfaceId,
    TransientPortalMarker,
    Option<TransientSurfaceId>,
    ElementId,
    ElementId,
    ElementId,
);

impl Default for WidgetTree {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) struct DetachedOverlayCompositor {
    pub(super) root: incular_rendering::LayerId,
    pub(super) popup_layers: FastHashMap<ElementId, (ElementId, incular_rendering::LayerId)>,
}

#[derive(Default, PartialEq, Eq)]
pub(super) struct TransientPaintOrder {
    pub(super) sequence: HashMap<incular_rendering::SurfacePartitionId, u64>,
    pub(super) hoisted: HashSet<incular_rendering::SurfacePartitionId>,
}

pub(super) struct DetachedOverlayRoot {
    pub(super) stack: ElementId,
    pub(super) popup: ElementId,
    pub(super) parent_world: CoreTransform,
    pub(super) parked: bool,
}

impl WidgetTree {
    #[must_use]
    pub fn new() -> Self {
        Self::with_text_engine(TextEngine::new())
    }

    /// Builds an empty retained tree with a caller-supplied text engine.
    /// The default constructor continues to discover system fonts.
    #[must_use]
    pub fn with_text_engine(text_engine: TextEngine) -> Self {
        let dependency_root = DependencyContext::new();
        let target_platform = incular_config::TargetPlatform::current();
        dependency_root.insert(super::context::RuntimeTargetPlatform(target_platform));
        #[cfg(debug_assertions)]
        {
            dependency_root.insert(crate::painting_effects::DebugDisableBoxShadowBlur::default());
            dependency_root.insert(crate::painting_effects::DebugDisablePhysicalShadows::default());
        }
        let haptic_feedback = HapticFeedbackSink::default();
        dependency_root.insert(haptic_feedback.clone());
        dependency_root.insert(SelectionFocusActivity::default());
        let semantic_events = SemanticEventSink::default();
        dependency_root.insert(semantic_events.clone());
        let automatic_keep_alives = crate::advanced_slivers::AutomaticKeepAliveQueue::default();
        dependency_root.insert(automatic_keep_alives.clone());
        let environment = RuntimeEnvironment::default();
        super::context::install_runtime_environment(&dependency_root, &environment);
        Self {
            tree_id: super::TREE_SEQUENCE.next(),
            #[cfg(debug_assertions)]
            build_invalidation: Rc::default(),
            elements: Arena::new(),
            renders: Arena::new(),
            precise_sliver_placements: FastHashMap::default(),
            paragraphs_with_omitted_children: FastHashSet::default(),
            root: None,
            diagnostics: Diagnostics::default(),
            #[cfg(debug_assertions)]
            flex_overflow_diagnostics: None,
            #[cfg(debug_assertions)]
            debug_focus_boxes: None,
            #[cfg(debug_assertions)]
            debug_paint_clip_shapes: false,
            #[cfg(debug_assertions)]
            debug_paint_padding: false,
            #[cfg(debug_assertions)]
            debug_paint_baselines: false,
            #[cfg(debug_assertions)]
            debug_check_intrinsic_sizes: false,
            #[cfg(debug_assertions)]
            debug_paint_size: false,
            #[cfg(debug_assertions)]
            debug_profile_layouts: false,
            #[cfg(debug_assertions)]
            debug_profile_spans: Default::default(),
            #[cfg(debug_assertions)]
            image_paint_diagnostics: None,
            #[cfg(debug_assertions)]
            debug_oversized_images: None,
            unmounted: Vec::new(),
            retiring_image_streams: Vec::new(),
            preview_layout_active: false,
            pending_preview_error_cards: Vec::new(),
            preview_layout_reports: Vec::new(),
            text_editing_callback_errors: Rc::new(RefCell::new(Vec::new())),
            autofill_registry: None,
            autofill_context_completions: Vec::new(),
            content_sensitivity_host: SensitiveContentHost::new(),
            content_sensitivity_delivery: ContentSensitivityDelivery::Unmanaged,
            global_keys: super::global_keys::GlobalKeyRegistry::default(),
            grid_tile_reflow: None,
            departures: super::departing::Departures::default(),
            view_transitions: Vec::new(),
            snapshot_boundaries: FastHashSet::default(),
            frozen_snapshots: FastHashMap::default(),
            snapshot_platform_errors: FastHashSet::default(),
            snapshot_live_pictures: FastHashMap::default(),
            snapshot_live_fallbacks: FastHashMap::default(),
            default_spell_check_provider: None,
            text_engine: RefCell::new(text_engine),
            editable_target_platform: target_platform,
            text_keyboard_platform: incular_platform::autofill::AutofillKeyboardPlatform::current(),
            dry_shape_refreshed_fonts: Cell::new(false),
            render_measurements: RefCell::default(),
            pending_layout_boundaries: FastHashSet::default(),
            flushing_layout_boundary: None,
            builder_layouts: Vec::new(),
            marked_paths: Cell::new(1),
            layout_checks: FastHashMap::default(),
            compositor: LayerTree::new(),
            compositor_initialized: false,
            custom_painter_repaints: None,
            sliver_reclips: None,
            animation_time_scale: 1.,
            animation_clock: None,
            next_action: 1,
            pending_handlers: Vec::new(),
            scroll_attachments: FastHashMap::default(),
            pending_editable_scroll_reveals: Vec::new(),
            scroll_storage: FastHashMap::default(),
            input: InputState::default(),
            haptic_feedback,
            semantic_events,
            feedback_targets: Default::default(),
            semantics: SemanticsTree::new(),
            #[cfg(debug_assertions)]
            semantic_role_issues: Vec::new(),
            semantic_ids: FastHashMap::default(),
            absorbed_semantics: Default::default(),
            parked_mounted_semantic_ids: FastHashMap::default(),
            semantic_parking_candidates: FastHashMap::default(),
            semantic_reveal_bounds: FastHashMap::default(),
            semantic_point_order: FastHashMap::default(),
            semantic_bounds_insets: FastHashMap::default(),
            table_semantic_wrappers: FastHashMap::default(),
            paragraph_semantic_nodes: FastHashMap::default(),
            paragraph_semantic_targets: FastHashMap::default(),
            viewport_semantic_panes: FastHashMap::default(),
            semantics_block_reach: FastHashSet::default(),
            semantics_full_pass: true,
            semantics_geometry_stamp: (0, 0, 0),
            follower_link_geometry_stamp: None,
            semantics_scratch: Default::default(),
            child_configuration_routes: Default::default(),
            semantics_enabled: true,
            semantic_geometry_epoch: 0,
            paint_marks: 0,
            painter_semantics_demand: OnceCell::new(),
            semantic_pasteable_editor: None,
            paint_scratch: DisplayList::new(),
            flex_scratch: Vec::new(),
            layout_child_lists: Vec::new(),
            dynamic_child_scratch: Vec::new(),
            element_id_lists: Vec::new(),
            spare_sliver_child_ids: Vec::new(),
            spare_hit_index: Cell::new(None),
            spare_child_layers: Vec::new(),
            mount_scratch: Default::default(),
            proxy_repaint_regions: FastHashSet::default(),
            composited_layer_updates: FastHashSet::default(),
            compositor_scratch: Vec::new(),
            ticker_scratch: Vec::new(),
            lifted_scene: None,
            static_selections: FastHashMap::default(),
            pending_pointer_selection_edges: FastHashMap::default(),
            paragraph_word_origins: FastHashMap::default(),
            selection_keep_alives: FastHashMap::default(),
            keyboard_selection_carets: FastHashMap::default(),
            selection_paint_order: FastHashMap::default(),
            selection_registrations: FastHashMap::default(),
            dependency_root,
            media_query_aspects: Default::default(),
            semantics_pass: 0,
            child_list_scratch: Default::default(),
            automatic_keep_alives,
            inherited_consumers: FastHashMap::default(),
            environment,
            overlay_portal_leases: FastHashMap::default(),
            transient_placements: FastHashMap::default(),
            native_transient_bounds: None,
            native_transient_presentations: FastHashSet::default(),
            layout_overlay_popups: FastHashSet::default(),
            projected_view_overlay_roots: FastHashSet::default(),
            view_space_overlay_roots: FastHashSet::default(),
            rendered_overlay_spaces: FastHashMap::default(),
            measured_overlay_declarations: FastHashMap::default(),
            measured_overlay_slots: FastHashMap::default(),
            transient_scratch: TransientScratch::default(),
            detached_overlay_compositor: None,
            raised: Vec::new(),
            recursion_diagnostics: RecursionDiagnostics::new(),
            tracked: TrackedElements::default(),
            hosted_focus_nodes: None,
            standalone_focus_geometry: None,
            focus_geometry_stamp: None,
            pending_focus_attachment_revision: 0,
            hosted_scope_membership_dirty: false,
            requested_focus_parents: BTreeMap::new(),
            resolved_focus_parents: BTreeMap::new(),
            resolved_focus_children: BTreeMap::new(),
            focus_change_bindings: BTreeMap::new(),
            focus_semantics_bindings: None,
            focus_semantic_actions_enabled: target_platform != incular_config::TargetPlatform::Ios,
            mounted_autofocus: Vec::new(),
            updated_autofocus: Vec::new(),
            named_route_focus: focus::NamedRouteFocus::default(),
            hosted_focus_chain: HostedFocusChain::default(),
            raw_observer_elements: BTreeSet::new(),
            raw_listener_order: std::cell::Cell::new(0),
            focus_debug: focus::FocusDebug::default(),
            #[cfg(feature = "devtools")]
            deep_trace: None,
            #[cfg(feature = "devtools")]
            dev_overrides: HashMap::new(),
            #[cfg(debug_assertions)]
            _allocation: {
                use incular_core::memory::allocations::{MemoryAllocations, ObjectLifetime};
                MemoryAllocations::current()
                    .has_listeners()
                    .then(|| ObjectLifetime::new("rendering", "WidgetTree"))
            },
        }
    }

    /// Updates the native window inherited values and their independent aspects.
    #[doc(hidden)]
    pub fn install_window_scope(&self, state: Option<crate::WindowScopeData>) {
        crate::app_shell::window_scope::publish(&self.dependency_root, state);
    }

    /// Supplies the host view without inserting a layout widget or changing
    /// the retained root element's identity.
    #[doc(hidden)]
    pub fn install_host_view(&self, view: Option<(crate::ViewId, crate::ViewLifecycle)>) -> bool {
        let has_view = view.is_some();
        if has_view != self.dependency_root.contains::<RuntimeEnvironment>() {
            super::context::publish_host_media_query(
                &self.dependency_root,
                has_view.then_some(&self.environment),
            );
        }
        self.dependency_root
            .set(crate::app_shell::HostViewScope(view))
    }

    /// Installs the auxiliary window host available to ViewAnchor.
    #[doc(hidden)]
    pub fn install_auxiliary_view_host(
        &self,
        host: Option<Rc<dyn crate::AuxiliaryViewHost>>,
    ) -> bool {
        self.dependency_root
            .set(crate::app_shell::HostAuxiliaryViews(host))
    }

    /// Installs the application windows available to `WindowRegistry`.
    #[doc(hidden)]
    pub fn install_window_registry(&self, registry: Option<crate::WindowRegistry>) -> bool {
        self.dependency_root
            .set(crate::app_shell::HostWindows(registry))
    }

    /// Publishes whether selection should clear on a focus transfer.
    /// The runtime updates this before focus observers hear a loss.
    #[doc(hidden)]
    pub fn set_selection_focus_active(&self, active: bool) {
        if let Some(activity) = self.dependency_root.read::<SelectionFocusActivity>() {
            activity.0.set(active);
        }
    }

    /// Installs a window's platform sound service before mounting widgets.
    #[doc(hidden)]
    pub fn install_system_sound(&mut self, system_sound: incular_platform::SystemSound) {
        self.dependency_root.insert(system_sound);
    }

    /// Installs the host's window-scoped image decoder before mounting.
    #[doc(hidden)]
    pub fn install_image_playback_loader(&mut self, loader: crate::internal::ImagePlaybackLoader) {
        self.dependency_root.insert(loader);
    }

    /// Supplies the host's counted first-frame delivery gate to mounted builders.
    #[doc(hidden)]
    pub fn install_first_frame_deferral(&self, deferral: crate::internal::FirstFrameDeferral) {
        self.dependency_root.insert(deferral);
    }

    /// Installs the owning host's effective-locale publication channel.
    #[doc(hidden)]
    pub fn install_application_locale(&self, state: incular_platform::ApplicationLocale) {
        self.dependency_root.insert(state);
    }

    /// Supplies this view's live application performance overlay factory.
    #[doc(hidden)]
    pub fn install_host_performance_overlay(
        &self,
        service: crate::internal::HostPerformanceOverlay,
    ) {
        self.dependency_root.insert(service);
    }

    /// Bridges this retained root's dependency queue into its host's frame
    /// scheduler. Standalone trees can still drain changes explicitly.
    #[doc(hidden)]
    pub fn install_visual_update_notifier(&self, notify: impl Fn() + 'static) {
        self.dependency_root.install_dirty_notifier(notify);
    }

    /// Installs what `incular_core::active_build` reports for the
    /// builds of this retained root.
    #[doc(hidden)]
    pub fn install_build_host(&self, host: Rc<dyn std::any::Any>) {
        self.dependency_root.install_host(host);
    }

    /// Whether the build of `consumer` is already due, so that it reads
    /// everything it depends on again.
    #[doc(hidden)]
    #[must_use]
    pub fn is_consumer_dirty(&self, consumer: incular_core::ConsumerId) -> bool {
        self.dependency_root.is_consumer_dirty(consumer)
    }

    /// Whether a value a build read (an inherited value or another tracked
    /// dependency such as a `UiFuture`) changed since the last layout, a
    /// paint subscription has pending work, a local layout boundary is
    /// dirty, or automatic keep-alive parent data
    /// needs to be applied.
    #[must_use]
    pub fn has_dirty_dependencies(&self) -> bool {
        self.dependency_root.has_dirty_consumers()
            // Another window can consume the thread-wide frame request first.
            || self.custom_painter_repaints.as_ref().is_some_and(|state| state.has_pending())
            || !self.automatic_keep_alives.is_empty()
            || !self.pending_layout_boundaries.is_empty()
            || self.tracked.advanced_scrollers.iter().any(|id| {
                self.elements
                    .get(id.0)
                    .and_then(|element| self.renders.get(element.render.0))
                    .is_some_and(Self::two_dimensional_scroll_dirty)
            })
    }

    /// Whether a mounted sliver's external controller changed after its last
    /// layout. Static controller mutations may need a frame without a ticker.
    #[doc(hidden)]
    #[must_use]
    pub fn has_pending_sliver_updates(&self) -> bool {
        self.tracked.sliver_viewports.iter().any(|id| {
            let Some(element) = self.elements.get(id.0) else {
                return false;
            };
            let Some(render) = self.renders.get(element.render.0) else {
                return false;
            };
            matches!(render.object.kind(), RenderKind::SliverViewport { config }
                if element.sliver_delegate_revision() != config.delegate.revision())
        })
    }

    /// Overrides the framework's target OS for this retained tree. The
    /// production default is the native or browser-reported platform;
    /// this override does not change editor shortcut preferences.
    #[doc(hidden)]
    pub fn set_runtime_target_platform(&self, platform: incular_config::TargetPlatform) {
        self.dependency_root
            .set(super::context::RuntimeTargetPlatform(platform));
    }

    /// Sets the ambient runtime environment (safe insets, scaling, etc.) and invalidates layout if needed.
    pub fn set_environment(&mut self, environment: RuntimeEnvironment) -> bool {
        super::context::update_runtime_environment(
            &self.dependency_root,
            &self.environment,
            &environment,
        );
        let pixel_ratio_changed = self.environment.scale_factor != environment.scale_factor;
        if pixel_ratio_changed {
            for lease in self.scroll_attachments.values().flatten() {
                lease.set_device_pixel_ratio(environment.scale_factor as f32);
            }
        }
        let caret_pixel_ratio_changed =
            self.editable_target_platform.is_apple() && pixel_ratio_changed;
        self.environment = environment;
        let repainted = caret_pixel_ratio_changed && self.repaint_editable_carets();
        repainted || self.dependency_root.has_dirty_consumers()
    }

    /// Returns a reference to the ambient runtime environment.
    #[must_use]
    pub fn environment(&self) -> &RuntimeEnvironment {
        &self.environment
    }

    /// Installs the host's focus-intent route before mounting native menus.
    #[doc(hidden)]
    pub fn install_platform_menu_intent_sink(
        &self,
        callback: impl Fn(incular_gestures::ErasedIntent) + 'static,
    ) {
        self.dependency_root
            .insert(crate::platform_widgets::PlatformMenuIntentSink(
                std::rc::Rc::new(callback),
            ));
    }

    /// Returns default platform-menu bridges retained by the current tree.
    /// Desktop adapters bind these to their application-scoped native delegate
    /// after the owning native window has been created.
    #[doc(hidden)]
    #[must_use]
    pub fn platform_menu_bindings(&self) -> Vec<crate::platform_widgets::PlatformMenuBinding> {
        self.tracked
            .platform_menus
            .iter()
            .filter_map(|id| {
                self.elements
                    .get(id.0)?
                    .environment_override
                    .as_deref()?
                    .value
                    .downcast_ref::<PlatformMenuRetainedMarker>()
                    .filter(|marker| marker.binding.auto_connect_native_delegate())
                    .map(|marker| marker.binding.clone())
            })
            .collect()
    }

    /// Updates the window-wide capture policy at element mount, update, or
    /// unmount. Reparenting a retained element adds no second request.
    pub(super) fn update_content_sensitivity_registration(
        &mut self,
        before: Option<&InheritedScopeValue>,
        after: Option<&InheritedScopeValue>,
    ) {
        let value = |scope: Option<&InheritedScopeValue>| {
            scope.and_then(|value| value.value.downcast_ref::<ContentSensitivity>().copied())
        };
        let (before, after) = (value(before), value(after));
        if before == after {
            return;
        }
        if let Some(before) = before {
            let existed = self.content_sensitivity_host.unregister(before);
            debug_assert!(existed, "mounted sensitive policy must have a registration");
        }
        if let Some(after) = after {
            self.content_sensitivity_host.register(after);
        }
    }

    /// Publishes an updated native capture policy only to the builders that
    /// own sensitive content. This value is window-wide, including across
    /// inherited environment boundaries.
    #[doc(hidden)]
    pub fn set_content_sensitivity_delivery(
        &mut self,
        delivery: ContentSensitivityDelivery,
    ) -> bool {
        if self.content_sensitivity_delivery == delivery {
            return false;
        }
        self.content_sensitivity_delivery = delivery;
        let scopes = std::mem::take(&mut self.tracked.sensitive_content_scopes);
        for &id in &scopes {
            if let Some(element) = self.elements.get_mut(id.0) {
                element.reset_layout_builder_state();
                let render = element.render;
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
        }
        let changed = !scopes.is_empty();
        self.tracked.sensitive_content_scopes = scopes;
        changed
    }

    pub(super) fn sensitive_child_ready(
        &self,
        element: &Element,
        desired: ContentSensitivity,
    ) -> bool {
        match self.content_sensitivity_delivery {
            ContentSensitivityDelivery::Unmanaged => true,
            ContentSensitivityDelivery::Managed { applied: None, .. } => false,
            ContentSensitivityDelivery::Managed {
                applied: Some(applied),
                pending,
            } => {
                let winner = self.content_sensitivity();
                let remained_visible = element
                    .auxiliary_state
                    .as_ref()
                    .is_some_and(|state| state.last_visible_content_sensitivity == Some(desired));
                // An in-flight downgrade might already be active even before
                // its reply. It provides a lower safety bound, not an ack.
                let confirmed_floor = pending.map_or(applied, |pending| applied.min(pending));
                confirmed_floor >= desired
                    && (applied == winner || desired < winner || remained_visible)
            }
        }
    }

    /// Highest-priority capture policy from all mounted sensitivity scopes.
    /// This is a constant-time window lookup, not an arena scan on each frame.
    #[must_use]
    pub fn calculated_content_sensitivity(&self) -> Option<ContentSensitivity> {
        self.content_sensitivity_host
            .calculated_content_sensitivity()
    }

    /// Returns the normalized policy emitted at the platform window boundary.
    /// An empty tree restores the neutral `NotSensitive` fallback.
    #[must_use]
    pub fn content_sensitivity(&self) -> ContentSensitivity {
        self.calculated_content_sensitivity()
            .unwrap_or(ContentSensitivity::NotSensitive)
    }

    /// Layout size of the retained root before paint-only overflow is applied.
    ///
    /// This is the framework's content-sizing boundary. Transforms, shadows,
    /// filters, and positioned/overlay paint overflow must not silently become
    /// native-window layout. Call [`Self::scene_bounds`] when visual bounds are
    /// actually required.
    #[must_use]
    pub fn root_layout_size(&self) -> Option<Size> {
        let root = self.root?;
        let render = self.render_id(root)?;
        self.renders.get(render.0).map(|node| node.size)
    }

    /// The identity of the retained root used by compositor diagnostics.
    #[doc(hidden)]
    #[must_use]
    pub fn retained_root_layer(&self) -> Option<incular_rendering::LayerId> {
        self.compositor.root()
    }

    /// World-space visual bounds of the retained scene produced by this tree.
    ///
    /// The compositor is the authority for transforms and viewport clips, so
    /// callers do not need to reconstruct geometry from widget descriptors.
    #[must_use]
    pub fn scene_bounds(&self) -> Option<Rect> {
        self.compositor.scene_bounds()
    }

    /// Visible semantic transient portals after the latest retained layout.
    ///
    /// The first stack child is the anchor. Barrier children remain owned by
    /// the parent view; `popup_child_index` identifies only the transient
    /// content so native presentation never inherits full-window barrier
    /// bounds.
    #[must_use]
    pub fn transient_surfaces(&self) -> Vec<TransientSurfaceSnapshot> {
        self.transient_surface_entries()
            .into_iter()
            .map(|(snapshot, _, _)| snapshot)
            .collect()
    }

    /// Publishes the desktop work-area/full-display bounds available to native
    /// transient hosts, expressed in this view's logical coordinate space.
    /// `None` means the backend cannot provide a reliable native placement
    /// rectangle and retained transients stay viewport-constrained.
    #[doc(hidden)]
    pub fn set_native_transient_bounds(&mut self, bounds: Option<Rect>) -> bool {
        if self.native_transient_bounds == bounds {
            return false;
        }
        self.native_transient_bounds = bounds;
        true
    }

    /// Selects which retained transients have completed native-host negotiation.
    /// Until a host is confirmed, the popup remains at its overlay placement so
    /// native fallback never flashes/crops a work-area-positioned subtree in the
    /// owning view.
    #[doc(hidden)]
    pub fn set_native_transient_presentations(
        &mut self,
        ids: impl IntoIterator<Item = TransientSurfaceId>,
    ) -> bool {
        let next = ids.into_iter().collect::<FastHashSet<_>>();
        if self.native_transient_presentations == next {
            return false;
        }
        self.native_transient_presentations = next;
        true
    }

    fn attach_overlay_portal_controllers(&mut self) -> Result<(), TreeError> {
        use crate::navigation_scopes::PortalOwner;
        use std::collections::hash_map::Entry;

        fn controller(element: &Element) -> Option<&crate::navigation_scopes::PortalBinding> {
            element
                .environment_override
                .as_deref()?
                .value
                .downcast_ref::<TransientPortalMarker>()?
                .controller
                .as_ref()
        }

        // A rebuilt marker can switch controllers without unmounting. Release
        // it before claiming any new markers, independent of iteration order.
        self.overlay_portal_leases.retain(|id, lease| {
            self.elements
                .get(id.0)
                .and_then(controller)
                .is_some_and(|binding| lease.matches(&binding.controller))
        });
        for &id in &self.tracked.transient_portals {
            let Some(controller) = self.elements.get(id.0).and_then(controller) else {
                continue;
            };
            if let Entry::Vacant(slot) = self.overlay_portal_leases.entry(id) {
                let lease = controller
                    .try_attach(PortalOwner {
                        tree: self.tree_id,
                        element: id,
                    })
                    .map_err(|owner| TreeError::DuplicateOverlayPortalController {
                        owner_tree: owner.tree,
                        owner: owner.element,
                        attempted: id,
                    })?;
                slot.insert(lease);
            }
        }
        Ok(())
    }

    pub(super) fn resolve_transient_placements(
        &mut self,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        self.tracked.all_popups_grafted = false;
        self.attach_overlay_portal_controllers()?;
        self.view_space_overlay_roots.clear();
        self.layout_overlay_popups.clear();
        self.projected_view_overlay_roots.clear();
        let viewport_size =
            if self.environment.viewport.width > 0.0 && self.environment.viewport.height > 0.0 {
                self.environment.viewport
            } else if constraints.max_width().is_finite() && constraints.max_height().is_finite() {
                Size::new(constraints.max_width(), constraints.max_height())
            } else {
                self.root_layout_size().unwrap_or(Size::ZERO)
            };
        let viewport = Rect::from_origin_size(Offset::ZERO, viewport_size);
        // An error return drops the scratch; the next pass starts empty.
        let mut scratch = std::mem::take(&mut self.transient_scratch);
        let TransientScratch {
            pending,
            queued,
            active,
        } = &mut scratch;
        pending.clear();
        queued.clear();
        active.clear();
        // Physical parents precede their overlay descendants, including a
        // root-targeted child declared inside another popup. Ids are unique,
        // so the unstable sort is deterministic.
        let key = |tree: &Self, id: ElementId| {
            (
                std::cmp::Reverse(tree.element_depth(id)),
                std::cmp::Reverse(id),
            )
        };
        // Closed portals place nothing. Every tooltip, menu and text field
        // keeps some mounted, so leave them out of the depth walks and sort.
        for &id in &self.tracked.transient_portals {
            if self
                .transient_portal_marker(id)
                .is_some_and(|marker| marker.show)
            {
                queued.insert(id);
                pending.push(key(self, id));
            }
        }
        pending.sort_unstable();
        let mut changed = false;
        while let Some((_, std::cmp::Reverse(element))) = pending.pop() {
            let Some((id, marker, _parent, stack, anchor, popup)) =
                self.transient_portal_entry(element)
            else {
                continue;
            };
            let shape_before = self.transient_layout_tree_revision();
            self.resolve_one_transient(id, marker, stack, anchor, popup, viewport)?;
            active.insert(id);
            if shape_before != self.transient_layout_tree_revision() {
                changed = true;
                let count = pending.len();
                // A popup's LayoutBuilder can mount another portal in this
                // very pass, or open one. Do not measure its ancestor again.
                for &id in &self.tracked.transient_portals {
                    if self
                        .transient_portal_marker(id)
                        .is_some_and(|marker| marker.show)
                        && queued.insert(id)
                    {
                        pending.push(key(self, id));
                    }
                }
                if pending.len() != count {
                    pending.sort_unstable();
                }
            }
        }
        if changed {
            self.attach_overlay_portal_controllers()?;
            active.retain(|surface| {
                let id = ElementId(ArenaId::from_parts(surface.index(), surface.generation()));
                self.transient_portal_entry(id).is_some()
            });
        }
        self.rendered_overlay_spaces
            .retain(|render, _| self.view_space_overlay_roots.contains(render));
        self.refresh_measured_overlay_slots();
        self.transient_placements
            .retain(|id, _| active.contains(id));
        self.native_transient_presentations
            .retain(|id| active.contains(id));
        self.transient_scratch = scratch;
        Ok(())
    }

    fn refresh_measured_overlay_slots(&mut self) {
        let mut slots = std::mem::take(&mut self.measured_overlay_slots);
        slots.clear();
        for (&popup, space) in &self.rendered_overlay_spaces {
            if let Some(graft) = space.graft {
                slots
                    .entry(graft.stack)
                    .or_default()
                    .push((graft.entry, popup));
            }
        }
        if slots.values().any(|ordered| ordered.len() > 1) {
            let ranks: HashMap<_, _> = self
                .ordered_transient_portal_entries()
                .into_iter()
                .enumerate()
                .filter_map(|(rank, entry)| Some((self.render_id(entry.5)?, rank)))
                .collect();
            for ordered in slots.values_mut() {
                ordered.sort_by_key(|&(entry, popup)| (entry, ranks.get(&popup).copied(), popup.0));
            }
        }
        // Check live children once for this layout, before pointer events.
        self.tracked.all_popups_grafted = !slots.is_empty()
            && self.tracked.transient_portals.iter().all(|&id| {
                self.shown_portal(id).is_none_or(|(_, _, _, popup)| {
                    self.render_id(popup)
                        .is_none_or(|render| self.popup_is_grafted(render))
                })
            });
        self.measured_overlay_slots = slots;
    }

    pub(super) fn popup_is_grafted(&self, popup: RenderObjectId) -> bool {
        self.rendered_overlay_spaces
            .get(&popup)
            .is_some_and(|space| space.graft.is_some())
    }

    fn transient_layout_tree_revision(&self) -> (u64, u64, u64) {
        (
            self.diagnostics.mounts,
            self.diagnostics.unmounts,
            self.diagnostics.rebuilds,
        )
    }

    fn resolve_one_transient(
        &mut self,
        id: TransientSurfaceId,
        marker: TransientPortalMarker,
        stack: ElementId,
        anchor: ElementId,
        popup: ElementId,
        viewport: Rect,
    ) -> Result<(), TreeError> {
        let scope = ElementId(ArenaId::from_parts(id.index(), id.generation()));
        let measured_host = (marker.presentation == incular_config::TransientPresentation::Overlay)
            .then(|| self.rendered_overlay_host(scope, marker.root_overlay))
            .flatten()
            .and_then(|render| {
                let node = self.renders.get(render.0)?;
                node.constraints?;
                Some((render, node.size, self.render_world_transform(render)))
            });
        let viewport_size = measured_host.map_or(viewport.size, |(_, size, _)| size);
        let overlay_world = measured_host.map_or(CoreTransform::IDENTITY, |(_, _, world)| world);
        let overlay_inverse = measured_host
            .map_or(Some(CoreTransform::IDENTITY), |(_, _, world)| {
                world.inverse()
            });
        let viewport_in_view = measured_host.map_or(viewport, |(_, size, world)| {
            world.transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, size))
        });
        let text_direction = self.text_direction_at(scope);
        let Some(popup_render) = self.render_id(popup) else {
            return Ok(());
        };
        if let Some(slot) = &marker.layout_slot {
            let local_center = |size: Size| Offset::new(size.width / 2.0, size.height / 2.0);
            let (
                anchor_rect,
                anchor_center,
                anchor_size,
                anchor_transform,
                anchor_paint_matrix,
                anchor_projectable,
                anchor_in_paint_viewport,
            ) = if let Some(rect) = marker.anchor_override {
                (
                    overlay_inverse.map_or(rect, |inverse| inverse.transform_rect_bbox(rect)),
                    overlay_inverse.map_or(rect.origin + local_center(rect.size), |inverse| {
                        inverse.transform_point(rect.origin + local_center(rect.size))
                    }),
                    rect.size,
                    overlay_inverse.map_or(CoreTransform::translation(rect.origin), |inverse| {
                        inverse.then(CoreTransform::translation(rect.origin))
                    }),
                    slot.public_layout_info_only.then(|| {
                        incular_core::Matrix4::from_affine(
                            overlay_inverse
                                .unwrap_or(CoreTransform::IDENTITY)
                                .then(CoreTransform::translation(rect.origin)),
                        )
                    }),
                    overlay_inverse.is_some(),
                    !slot.suspend_outside_viewport
                        || (rect.size.width > 0.
                            && rect.size.height > 0.
                            && rect.intersects(viewport_in_view)),
                )
            } else {
                let Some(render) = self.render_id(anchor) else {
                    return Ok(());
                };
                let Some(node) = self.renders.get(render.0) else {
                    return Ok(());
                };
                let size = node.size;
                #[cfg(debug_assertions)]
                if slot.public_layout_info_only {
                    self.debug_check_layout_paint_transform(
                        render,
                        measured_host.map(|(host, _, _)| host),
                    )?;
                }
                let world = self.render_world_transform(render);
                let local_paint_matrix = if slot.public_layout_info_only {
                    measured_host.and_then(|(host, _, _)| {
                        self.render_paint_matrix_relative_to_ancestor(render, host)
                    })
                } else {
                    None
                };
                // The direct child-to-host chain needs no inverse in
                // view space. A zero-scale host still has local layout.
                let relative = local_paint_matrix
                    .and_then(incular_core::Matrix4::affine_xy_plane)
                    .unwrap_or_else(|| {
                        overlay_inverse
                            .map_or(CoreTransform::scale(0.), |inverse| inverse.then(world))
                    });
                let determinant = relative.to_kurbo().determinant();
                let anchor = Rect::from_origin_size(Offset::ZERO, size);
                (
                    relative.transform_rect_bbox(anchor),
                    relative.transform_point(local_center(size)),
                    size,
                    relative,
                    slot.public_layout_info_only.then(|| {
                        if measured_host.is_none() {
                            return self.render_world_paint_matrix(render);
                        }
                        local_paint_matrix.unwrap_or_else(|| {
                            incular_core::Matrix4::from_affine(
                                overlay_inverse.unwrap_or(CoreTransform::IDENTITY),
                            )
                            .multiply(self.render_world_paint_matrix(render))
                        })
                    }),
                    determinant.is_finite() && determinant != 0.0,
                    !slot.suspend_outside_viewport
                        || self.transient_anchor_in_paint_viewport(
                            render,
                            world.transform_rect_bbox(anchor),
                            viewport_in_view,
                        ),
                )
            };
            if slot.publish(crate::transient::OverlayLayoutGeometry {
                info: crate::OverlayChildLayoutInfo {
                    anchor_rect,
                    child_size: anchor_size,
                    child_paint_transform: anchor_paint_matrix.unwrap_or_default(),
                    overlay_size: viewport_size,
                },
                anchor_center,
                anchor_transform,
                view_to_overlay: overlay_inverse,
                anchor_projectable,
                anchor_in_paint_viewport,
            }) {
                self.refresh_stateful_layout_builders(false)?;
            }
        }
        if marker.layout_slot.is_some() || measured_host.is_some() {
            self.layout_overlay_popups.insert(popup_render);
            let stack_world = self.render_id(stack).map(|render| {
                self.render_world_transform(render)
                    .then(self.child_content_transform(render))
            });
            let previous_space = self.rendered_overlay_spaces.remove(&popup_render);
            let (local_offset, layer_transform) =
                if let Some((host, _, paint_to_view)) = measured_host {
                    self.view_space_overlay_roots.insert(popup_render);
                    let graft = self
                        .render_id(stack)
                        .and_then(|declaration| self.manual_overlay_graft(host, declaration));
                    self.rendered_overlay_spaces.insert(
                        popup_render,
                        RenderedOverlaySpace {
                            host,
                            paint_to_view,
                            graft,
                        },
                    );
                    let layer = if graft.is_some() {
                        CoreTransform::IDENTITY
                    } else {
                        stack_world
                            .and_then(CoreTransform::inverse)
                            .map_or(overlay_world, |inverse| inverse.then(overlay_world))
                    };
                    (Offset::ZERO, layer)
                } else if self
                    .render_id(stack)
                    .is_some_and(|render| self.has_projective_paint_ancestor(render, true))
                {
                    // The implicit overlay is in view space, not inside the
                    // declaring widget's projected texture. Adopt its layer at
                    // the view root instead of trying to cancel perspective
                    // with the affine compensation used below.
                    self.view_space_overlay_roots.insert(popup_render);
                    self.projected_view_overlay_roots.insert(popup_render);
                    (viewport.origin, CoreTransform::translation(viewport.origin))
                } else if let Some(inverse) = stack_world
                    .filter(|world| !world.is_translation())
                    .and_then(CoreTransform::inverse)
                {
                    // The builder positions controls in overlay coordinates.
                    // Paint keeps the retained ancestor transforms while
                    // lifting partitions, so neutralize them at this boundary.
                    self.view_space_overlay_roots.insert(popup_render);
                    (Offset::ZERO, inverse)
                } else {
                    let stack_origin = self
                        .element_bounds(stack)
                        .map_or(Offset::ZERO, |bounds| bounds.origin);
                    let offset = viewport.origin - stack_origin;
                    (offset, CoreTransform::translation(offset))
                };
            self.layout_render(popup_render, Constraints::tight(viewport_size))?;
            let (layer, moved) = self.place_render(
                popup_render,
                local_offset,
                "transient popup render must remain live during placement",
            );
            if moved || previous_space != self.rendered_overlay_spaces.get(&popup_render).copied() {
                self.mark_render_semantics(popup_render, SemanticsDirty::Bounds);
            }
            self.compositor.update_transform(layer, layer_transform);
            self.transient_placements.insert(
                id,
                RetainedTransientPlacement {
                    desired_size: viewport_size,
                    measured: None,
                    result: crate::TransientPlacementResult {
                        rect: viewport_in_view,
                        side: crate::TransientSide::Bottom,
                        alignment: crate::TransientAlignment::Start,
                        flipped: false,
                        shifted: false,
                        constrained: false,
                    },
                },
            );
            return Ok(());
        }
        let Some(anchor_rect) = marker
            .anchor_override
            .or_else(|| self.element_bounds(anchor))
        else {
            return Ok(());
        };
        let available_rect = if marker.presentation == incular_config::TransientPresentation::Auto
            && self.native_transient_presentations.contains(&id)
        {
            self.native_transient_bounds.unwrap_or(viewport)
        } else {
            viewport
        };
        // A positioned transient does not size its owning Stack. Measure it
        // independently against the space it may occupy (Flutter's
        // `_MenuLayout` loosens the overlay constraints), so a compact
        // toolbar can host a much larger native popup without growing the
        // top-level window, and a scrolling menu body still has a bounded
        // cross axis.
        // An unchanged popup keeps its measurement: laying it out for the
        // space and then for its own size again would do both every frame.
        let known = self
            .transient_placements
            .get(&id)
            .filter(|placement| {
                self.pending_layout_boundaries.is_empty()
                    && self.renders.get(popup_render.0).is_some_and(|node| {
                        !node.dirty.contains(DirtyFlags::LAYOUT)
                            && node.constraints.is_some_and(|constraints| {
                                placement.measured == Some((available_rect.size, constraints))
                            })
                    })
            })
            .map(|placement| placement.desired_size);
        let desired_size = if let Some(size) = known {
            size
        } else {
            self.layout_render(
                popup_render,
                Constraints::new(
                    0.0,
                    available_rect.size.width.max(0.0),
                    0.0,
                    available_rect.size.height.max(0.0),
                ),
            )?;
            self.renders
                .get(popup_render.0)
                .map_or(Size::ZERO, |node| node.size)
        };
        let input = TransientPlacementInput {
            anchor_rect,
            desired_size,
            available_rect,
            role: marker.role,
            text_direction,
            placement: marker.placement,
        };
        let first = place_transient(input);
        let fitted = Constraints::new(0.0, first.rect.size.width, 0.0, first.rect.size.height);
        self.layout_render(popup_render, fitted)?;
        let actual_size = self
            .renders
            .get(popup_render.0)
            .map_or(Size::ZERO, |node| node.size);
        let mut result = if actual_size == first.rect.size {
            first
        } else {
            place_transient(TransientPlacementInput {
                desired_size: actual_size,
                ..input
            })
        };
        result.constrained |= first.constrained;

        let stack_origin = self
            .element_bounds(stack)
            .map_or(Offset::ZERO, |bounds| bounds.origin);
        let local_offset = result.rect.origin - stack_origin;
        let (layer, moved) = self.place_render(
            popup_render,
            local_offset,
            "transient popup render must remain live during placement",
        );
        if moved {
            self.mark_render_semantics(popup_render, SemanticsDirty::Bounds);
        }
        self.compositor
            .update_transform(layer, CoreTransform::translation(local_offset));
        self.transient_placements.insert(
            id,
            RetainedTransientPlacement {
                desired_size,
                measured: Some((available_rect.size, fitted)),
                result,
            },
        );
        Ok(())
    }

    pub(super) fn transient_hit_geometry(
        &self,
        stack: ElementId,
        popup: RenderObjectId,
        point: Offset,
    ) -> Option<(Offset, Offset)> {
        if self.view_space_overlay_roots.contains(&popup) {
            let local = self
                .rendered_overlay_spaces
                .get(&popup)
                .map_or(Some(point), |space| {
                    self.hit_point_in_measured_overlay(space.host, point)
                })?;
            Some((local, Offset::ZERO))
        } else {
            Some((
                point,
                self.element_bounds(stack)
                    .map_or(Offset::ZERO, |bounds| bounds.origin),
            ))
        }
    }

    /// Applies a semantic dismissal cause to the visible transients whose
    /// policy accepts it. Escape and Back close one level at a time, so they
    /// reach only the topmost; any other cause reaches all. Callbacks are
    /// collected before invocation so closing a controller cannot mutate
    /// retained traversal in the middle of a scan.
    #[doc(hidden)]
    pub fn dismiss_transients(&self, reason: crate::TransientDismissReason) -> usize {
        let topmost_only = matches!(
            reason,
            crate::TransientDismissReason::Escape | crate::TransientDismissReason::Back
        );
        let limit = if topmost_only { 1 } else { usize::MAX };
        self.dismiss_transients_matching(reason, limit, |_| true)
    }

    /// Whether a committed, visible transient would consume this dismissal.
    #[doc(hidden)]
    #[must_use]
    pub fn has_dismissible_transient(&self, reason: crate::TransientDismissReason) -> bool {
        self.ordered_transient_portal_entries()
            .into_iter()
            .any(|(_, marker, _, _, _, _)| {
                marker.dismiss_policy.allows(reason) && marker.on_dismiss.is_some()
            })
    }

    fn for_each_tooltip_controller(
        &self,
        mut visit: impl FnMut(ElementId, &TransientPortalMarker, &crate::RawTooltipController),
    ) {
        for id in &self.tracked.transient_portals {
            let marker = self
                .elements
                .get(id.0)
                .and_then(|node| node.environment_override.as_deref())
                .and_then(|scope| scope.value.downcast_ref::<TransientPortalMarker>());
            if let Some(marker) = marker
                && let Some(controller) = &marker.tooltip_timer
            {
                visit(*id, marker, controller);
            }
        }
    }

    /// Advance deadlines and presentation on the frame's event clock.
    #[doc(hidden)]
    pub fn pump_tooltip_timers(&self, now: Instant) -> bool {
        let mut pending = false;
        self.for_each_tooltip_controller(|portal, marker, controller| {
            controller.tick(now);
            pending |=
                controller.pending_deadline().is_some() || controller.presentation_is_active();
            for event in controller.take_semantics_events() {
                let node = match event {
                    incular_platform::SemanticsEvent::Tap
                    | incular_platform::SemanticsEvent::LongPress => {
                        self.tooltip_anchor_semantic_node(portal, marker.anchor_child_index)
                    }
                    _ => None,
                };
                self.semantic_events.emit(node, event);
            }
        });
        pending
    }

    /// A borrowed builder can name its own semantic node or a concrete
    /// gesture child behind layout-only wrappers.
    pub(super) fn feedback_semantic_nodes(&self, start: ElementId) -> [Option<SemanticNodeId>; 2] {
        use incular_semantics::SemanticActionKind::{Activate, LongPress};

        let target = |action| {
            let mut children = vec![start];
            let mut fallback = None;
            while let Some(id) = children.pop() {
                let Some(entry) = self.elements.get(id.0) else {
                    continue;
                };
                if self.semantics_hidden(entry) {
                    continue;
                }
                if let Some(semantic) = self.semantic_node_for_element(id)
                    && let Some(node) = self.semantics.node(semantic)
                    && !node.state.hidden
                {
                    if node.supports_action(action) {
                        return Some(semantic);
                    }
                    fallback = fallback.or(Some(semantic));
                }
                children.extend(entry.children.iter().rev().copied());
            }
            let mut parent = self
                .elements
                .get(start.0)
                .and_then(|element| element.parent);
            while let Some(id) = parent {
                if let Some(node) = self.semantic_node_for_element(id) {
                    return Some(node);
                }
                parent = self.elements.get(id.0)?.parent;
            }
            fallback
        };
        [target(Activate), target(LongPress)]
    }

    fn tooltip_anchor_semantic_node(
        &self,
        portal: ElementId,
        anchor_index: usize,
    ) -> Option<SemanticNodeId> {
        let scope = self.elements.get(portal.0)?;
        let stack = scope
            .children
            .first()
            .and_then(|id| self.elements.get(id.0))?;
        let anchor = *stack.children.get(anchor_index)?;
        let mut pending = vec![anchor];
        while let Some(element) = pending.pop() {
            if let Some(node) = self.semantic_node_for_element(element) {
                return Some(node);
            }
            if let Some(node) = self.elements.get(element.0) {
                pending.extend(node.children.iter().rev().copied());
            }
        }
        let mut parent = scope.parent;
        while let Some(element) = parent {
            if let Some(node) = self.semantic_node_for_element(element) {
                return Some(node);
            }
            parent = self.elements.get(element.0)?.parent;
        }
        None
    }

    #[doc(hidden)]
    pub fn set_semantics_event_handler(&mut self, handler: Option<SemanticsEventHandler>) {
        *self.semantic_events.0.borrow_mut() = handler;
    }

    #[doc(hidden)]
    pub fn emit_semantics_event(
        &self,
        node: Option<SemanticNodeId>,
        event: incular_platform::SemanticsEvent,
    ) {
        self.semantic_events.emit(node, event);
    }

    /// Deliver a window-global down after hit listeners have marked their
    /// own anchor downs, without consuming a target's ordinary input.
    pub(super) fn notify_tooltips_of_pointer_down(&self, event: incular_gestures::RawPointerEvent) {
        self.for_each_tooltip_controller(|_, _, controller| {
            controller.handle_window_pointer_down(event)
        });
    }

    /// Tooltips get the first Escape before a focused dismiss shortcut or
    /// another transient. Return zero so ordinary routing continues when
    /// there is no open, dismissible tooltip.
    #[doc(hidden)]
    pub fn dismiss_tooltips_on_escape(&self) -> usize {
        self.dismiss_transients_matching(
            crate::TransientDismissReason::Escape,
            usize::MAX,
            |role| role == crate::TransientRole::Tooltip,
        )
    }

    fn dismiss_transients_matching(
        &self,
        reason: crate::TransientDismissReason,
        limit: usize,
        accepts: impl Fn(crate::TransientRole) -> bool,
    ) -> usize {
        let callbacks = self
            .ordered_transient_portal_entries()
            .into_iter()
            .rev()
            .filter_map(|(_, marker, _, _, _, _)| {
                (accepts(marker.role) && marker.dismiss_policy.allows(reason))
                    .then_some(marker.on_dismiss)
                    .flatten()
            })
            .take(limit)
            .collect::<Vec<_>>();
        let count = callbacks.len();
        for callback in callbacks {
            callback(reason);
        }
        count
    }

    /// Dismisses visible transient chains for which `point` is an outside
    /// activation. A popup containing the point and all of its retained parent
    /// transients are protected; unrelated sibling chains close.
    #[doc(hidden)]
    pub fn dismiss_transients_for_pointer(&self, point: Offset) -> usize {
        let entries = self.ordered_transient_portal_entries();
        let snapshots = self
            .transient_surface_entries()
            .into_iter()
            .map(|(snapshot, _, _)| snapshot)
            .collect::<Vec<_>>();
        // A view-filling overlay built from its layout info covers only the
        // content it hits, not its whole rect.
        let precise_content = entries
            .iter()
            .filter_map(|(id, _, _, stack, _, popup)| {
                let render = self.render_id(*popup)?;
                if !self.layout_overlay_popups.contains(&render) {
                    return None;
                }
                let Some((point, origin)) = self.transient_hit_geometry(*stack, render, point)
                else {
                    return Some((*id, false));
                };
                let hit = self
                    .collect_pointer_hit_render(render, point, origin, false, true)
                    .0
                    .content_hit;
                Some((*id, hit))
            })
            .collect::<Vec<_>>();
        let mut protected = snapshots
            .iter()
            .filter(|snapshot| {
                precise_content
                    .iter()
                    .find(|(id, _)| *id == snapshot.id)
                    .map_or_else(|| snapshot.content_rect.contains(point), |(_, hit)| *hit)
                    || snapshot.anchor_rect.contains(point)
            })
            .map(|snapshot| snapshot.id)
            .collect::<HashSet<_>>();
        let mut frontier = protected.iter().copied().collect::<Vec<_>>();
        while let Some(id) = frontier.pop() {
            if let Some(parent) = snapshots
                .iter()
                .find(|snapshot| snapshot.id == id)
                .and_then(|snapshot| snapshot.parent)
                && protected.insert(parent)
            {
                frontier.push(parent);
            }
        }
        let reason = crate::TransientDismissReason::OutsidePointer;
        let callbacks = entries
            .into_iter()
            .rev()
            .filter_map(|(id, marker, _, _, _, _)| {
                (!protected.contains(&id) && marker.dismiss_policy.outside_pointer)
                    .then_some(marker.on_dismiss)
                    .flatten()
            })
            .collect::<Vec<_>>();
        let count = callbacks.len();
        for callback in callbacks {
            callback(reason);
        }
        count
    }

    /// Dismisses interactive transient chains after logical focus moves. The
    /// chain containing the newly focused element (either its anchor or popup
    /// subtree) and all retained transient ancestors is preserved.
    #[doc(hidden)]
    pub fn dismiss_transients_for_focus(&self, focused: ElementId) -> usize {
        let entries = self.ordered_transient_portal_entries();
        // A popup of the page a dialog covers is in the dialog's anchor. It
        // does not belong to the dialog.
        let owners = entries
            .iter()
            .filter_map(|entry| Some((entry.0, self.transient_content_owner(entry.0)?)))
            .collect::<HashMap<_, _>>();
        let mut protected = entries
            .iter()
            .filter(|(_, _, _, _, anchor, popup)| {
                self.is_descendant_or_self(focused, *anchor)
                    || self.is_descendant_or_self(focused, *popup)
            })
            .map(|(id, _, _, _, _, _)| *id)
            .collect::<HashSet<_>>();
        let mut frontier = protected.iter().copied().collect::<Vec<_>>();
        while let Some(id) = frontier.pop() {
            if let Some(&parent) = owners.get(&id)
                && protected.insert(parent)
            {
                frontier.push(parent);
            }
        }
        // Focus on a menu-chain ancestor must not collapse a still-owned
        // submenu beneath it while Tab/arrow traversal is moving through the
        // chain. Once an ancestor is protected, protect all currently visible
        // retained transient descendants as part of the same ownership chain.
        loop {
            let mut changed = false;
            for (&child, parent) in &owners {
                if protected.contains(parent) && protected.insert(child) {
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let reason = crate::TransientDismissReason::FocusLost;
        let callbacks = entries
            .into_iter()
            .rev()
            .filter_map(|(id, marker, _, _, _, _)| {
                (!protected.contains(&id) && marker.dismiss_policy.focus_loss)
                    .then_some(marker.on_dismiss)
                    .flatten()
            })
            .collect::<Vec<_>>();
        let count = callbacks.len();
        for callback in callbacks {
            callback(reason);
        }
        count
    }

    /// Returns open popup roots that cannot be reached by walking the
    /// visible sliver's render children, plus implicit view-space popups
    /// whose declarations are inside a projected scene. Their anchors remain
    /// logically mounted. A nested popup only needs independent promotion
    /// when it is itself parked or inside another projection.
    pub(super) fn detached_overlay_roots(&self) -> Vec<DetachedOverlayRoot> {
        if self.tracked.transient_portals.is_empty()
            || (self.tracked.sliver_viewports.is_empty()
                && self.projected_view_overlay_roots.is_empty())
        {
            return Vec::new();
        }
        let entries = self.ordered_transient_portal_entries();
        let popup_roots: HashSet<_> = entries.iter().map(|entry| entry.5).collect();
        let mut detached = Vec::new();
        for (_, _, _, stack, _, popup) in &entries {
            let Some(render) = self.render_id(*stack) else {
                continue;
            };
            let projected = self
                .render_id(*popup)
                .is_some_and(|render| self.projected_view_overlay_roots.contains(&render));
            let mut ancestor = Some(*stack);
            let mut parked = false;
            let mut cache_only = false;
            while let Some(id) = ancestor {
                let Some(element) = self.elements.get(id.0) else {
                    break;
                };
                if id != *stack && popup_roots.contains(&id) {
                    // An enclosing popup owns the compositor traversal
                    // above this point. A parked inner sliver below it
                    // can still strand this popup independently.
                    break;
                }
                if let Some(node) = self.renders.get(element.render.0) {
                    parked |= node.parked;
                    cache_only |= node.sliver_cache_only;
                }
                ancestor = element.parent;
            }
            if parked || cache_only || projected {
                if self.render_id(*popup).is_some_and(|render| {
                    self.rendered_overlay_spaces
                        .get(&render)
                        .is_some_and(|space| space.graft.is_some())
                }) {
                    continue;
                }
                detached.push(DetachedOverlayRoot {
                    stack: *stack,
                    popup: *popup,
                    parent_world: if projected {
                        CoreTransform::IDENTITY
                    } else {
                        self.render_world_transform(render)
                            .then(self.child_content_transform(render))
                    },
                    parked,
                });
            }
        }
        detached
    }

    pub(super) fn sync_transient_surface_partitions(&mut self) -> Option<TransientPaintOrder> {
        let entries = self.transient_surface_entries();
        self.compositor.clear_surface_partitions();
        let mut order = None;
        let grafted: FastHashSet<_> = self
            .measured_overlay_declarations
            .keys()
            .filter_map(|popup| {
                self.renders
                    .get(popup.0)
                    .map(|node| node.object.layers.root)
            })
            .collect();
        for (snapshot, layer, show_order) in entries {
            // Lifting a popup that already belongs to its target Overlay
            // would strip its clip and put it above later entries.
            if grafted.contains(&layer) {
                continue;
            }
            let partition = snapshot.id.surface_partition();
            self.compositor
                .set_surface_partition(layer, Some(partition));
            if let Some(show_order) = show_order {
                let order = order.get_or_insert_with(TransientPaintOrder::default);
                order.sequence.insert(partition, show_order);
                if snapshot
                    .parent
                    .is_some_and(|parent| self.shares_overlay_paint_scope(snapshot.id, parent))
                {
                    order.hoisted.insert(partition);
                }
            }
        }
        self.mark_raised_partitions();
        order
    }

    /// Lifts the subtrees of raised tickers like open popups, and forgets
    /// the ones that came to rest or were unmounted.
    fn mark_raised_partitions(&mut self) {
        let mut raised = std::mem::take(&mut self.raised);
        raised.retain(|&id| {
            let Some(node) = self
                .render_id(id)
                .and_then(|render| self.renders.get(render.0))
            else {
                return false;
            };
            let up = matches!(
                node.object.kind(),
                RenderKind::AnimationTicker { frame: Some(frame), .. } if frame.is_raised()
            );
            if up {
                let layer = node.object.layers.root;
                let partition = incular_rendering::SurfacePartitionId::from_parts(
                    id.0.index(),
                    id.0.generation(),
                );
                self.compositor
                    .set_surface_partition(layer, Some(partition));
            }
            up
        });
        self.raised = raised;
    }

    fn ordered_in_view_portal(&self, id: ElementId) -> Option<&TransientPortalMarker> {
        self.elements
            .get(id.0)?
            .environment_override
            .as_deref()?
            .value
            .downcast_ref::<TransientPortalMarker>()
            .filter(|marker| {
                marker.presentation == crate::TransientPresentation::Overlay
                    && marker.show
                    && marker.show_order.is_some()
            })
    }

    /// During the ordinary tree walk, skip a popup only when it was
    /// lifted to the same stacking scope as its parent. The separate
    /// overlay hit pass visits it in that scope's paint order.
    pub(super) fn independent_overlay_popup_child(
        &self,
        stack: RenderObjectId,
    ) -> Option<RenderObjectId> {
        let stack = self.elements.get(self.element_for_render(stack)?.0)?;
        let scope = stack.parent?;
        let marker = self.ordered_in_view_portal(scope)?;
        if marker.root_overlay {
            return None;
        }
        let mut ancestor = self.elements.get(scope.0)?.parent;
        while let Some(id) = ancestor {
            let entry = self.elements.get(id.0)?;
            if entry
                .environment_override
                .as_deref()
                .and_then(|scope| scope.value.downcast_ref::<TransientPortalMarker>())
                .is_some_and(|marker| marker.show)
            {
                let to_surface = |element: ElementId| {
                    TransientSurfaceId::from_parts(element.0.index(), element.0.generation())
                };
                if !self.shares_overlay_paint_scope(to_surface(scope), to_surface(id)) {
                    return None;
                }
                return self.render_id(*stack.children.get(marker.popup_child_index)?);
            }
            ancestor = entry.parent;
        }
        None
    }

    fn overlay_paint_scope(
        &self,
        id: ElementId,
        root: bool,
    ) -> (Option<ElementId>, Option<ElementId>) {
        let mut owner = None;
        let mut parent = self.elements.get(id.0).and_then(|element| element.parent);
        while let Some(id) = parent {
            let Some(ancestor) = self.elements.get(id.0) else {
                break;
            };
            if ancestor
                .widget
                .environment_value::<crate::ViewData>()
                .is_some()
                || ancestor
                    .widget
                    .environment_value::<crate::environment::LookupBoundaryScope>()
                    .is_some()
            {
                return (Some(id), owner);
            }
            if (owner.is_none() || root)
                && ancestor
                    .widget
                    .environment_value::<crate::navigation_scopes::OverlayHosts>()
                    .is_some()
            {
                owner = Some(id);
            }
            parent = ancestor.parent;
        }
        (None, owner)
    }

    fn manual_overlay_graft(
        &self,
        host: RenderObjectId,
        declaration: RenderObjectId,
    ) -> Option<MeasuredOverlayGraft> {
        // The measured inherited scope has exactly the manual Overlay's
        // paint Stack beneath it, inside the host's own ClipRect.
        let [stack] = self.renders.get(host.0)?.children.as_slice() else {
            return None;
        };
        if !matches!(
            self.renders.get(stack.0)?.object.kind(),
            RenderKind::Stack { .. }
        ) {
            return None;
        }
        let mut entry = declaration;
        loop {
            let parent = self.renders.get(entry.0)?.parent?;
            if parent == *stack {
                return Some(MeasuredOverlayGraft {
                    declaration,
                    stack: *stack,
                    entry,
                });
            }
            entry = parent;
        }
    }

    /// The closest (or root-selected) measured Overlay in this view and
    /// lookup boundary. Context-only hosts can share the view surface.
    fn rendered_overlay_host(&self, marker: ElementId, root: bool) -> Option<RenderObjectId> {
        let mut host = None;
        let mut parent = self.elements.get(marker.0)?.parent;
        while let Some(id) = parent {
            let ancestor = self.elements.get(id.0)?;
            if ancestor
                .widget
                .environment_value::<crate::ViewData>()
                .is_some()
                || ancestor
                    .widget
                    .environment_value::<crate::environment::LookupBoundaryScope>()
                    .is_some()
            {
                break;
            }
            if ancestor
                .widget
                .environment_value::<crate::navigation_scopes::OverlayHosts>()
                .is_some_and(|host| host.uses_rendered_bounds)
            {
                host = Some(ancestor.render);
                if !root {
                    break;
                }
            }
            parent = ancestor.parent;
        }
        host
    }

    fn shares_overlay_paint_scope(
        &self,
        child: TransientSurfaceId,
        parent: TransientSurfaceId,
    ) -> bool {
        let element = |surface: TransientSurfaceId| {
            ElementId(ArenaId::from_parts(surface.index(), surface.generation()))
        };
        let (child, parent) = (element(child), element(parent));
        let Some(a) = self.ordered_in_view_portal(child) else {
            return false;
        };
        let Some(b) = self.ordered_in_view_portal(parent) else {
            return false;
        };
        self.overlay_paint_scope(child, a.root_overlay)
            == self.overlay_paint_scope(parent, b.root_overlay)
    }

    fn transient_surface_entries(
        &self,
    ) -> Vec<(
        TransientSurfaceSnapshot,
        incular_rendering::LayerId,
        Option<u64>,
    )> {
        self.transient_portal_entries()
            .into_iter()
            .filter_map(|(id, marker, parent, stack, anchor, popup)| {
                if marker.suspended_outside_viewport() {
                    return None;
                }
                let popup_render = self.render_id(popup)?;
                let popup_layer = self.renders.get(popup_render.0)?.object.layers.root;
                let content_rect = self.element_bounds(popup)?;
                let anchor_rect = marker
                    .anchor_override
                    .or_else(|| self.element_bounds(anchor))?;
                let placement = self
                    .transient_placements
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| RetainedTransientPlacement {
                        desired_size: content_rect.size,
                        measured: None,
                        result: place_transient(TransientPlacementInput {
                            anchor_rect,
                            desired_size: content_rect.size,
                            available_rect: Rect::from_origin_size(
                                Offset::ZERO,
                                self.root_layout_size().unwrap_or(Size::ZERO),
                            ),
                            role: marker.role,
                            text_direction: self.text_direction_at(stack),
                            placement: marker.placement,
                        }),
                    });
                let snapshot = TransientSurfaceSnapshot {
                    id,
                    parent,
                    role: marker.role,
                    presentation: marker.presentation,
                    anchor_rect,
                    desired_size: placement.desired_size,
                    placement: marker.placement,
                    text_direction: self.text_direction_at(stack),
                    placement_result: placement.result,
                    content_rect,
                };
                Some((snapshot, popup_layer, marker.show_order))
            })
            .collect()
    }

    /// Returns the portal's layout mode for a positioned popup.
    /// Layout-built popups run exclusively in the overlay placement pass;
    /// anchored popups can still be measured against their stack first.
    pub(super) fn transient_popup_marker(
        &self,
        render: RenderObjectId,
    ) -> Option<(ElementId, &TransientPortalMarker)> {
        let element = self.element_for_render(render)?;
        let stack = self.elements.get(element.0)?.parent?;
        let stack_element = self.elements.get(stack.0)?;
        let scope_id = stack_element.parent?;
        let scope = self.elements.get(scope_id.0)?;
        let marker = scope
            .environment_override
            .as_deref()?
            .value
            .downcast_ref::<TransientPortalMarker>()?;
        (marker.show && stack_element.children.get(marker.popup_child_index) == Some(&element))
            .then_some((scope_id, marker))
    }

    pub(super) fn popup_uses_deferred_layout(
        &self,
        scope: ElementId,
        marker: &TransientPortalMarker,
    ) -> bool {
        marker.layout_slot.is_some()
            || (marker.presentation == incular_config::TransientPresentation::Overlay
                && self
                    .rendered_overlay_host(scope, marker.root_overlay)
                    .is_some())
    }

    pub(super) fn transient_portal_entries(&self) -> Vec<TransientPortalEntry> {
        self.tracked
            .transient_portals
            .iter()
            .filter_map(|&id| self.transient_portal_entry(id))
            .collect()
    }

    fn transient_portal_marker(&self, id: ElementId) -> Option<&TransientPortalMarker> {
        self.elements
            .get(id.0)?
            .environment_override
            .as_deref()?
            .value
            .downcast_ref()
    }

    /// A measured popup is already in its host stack's hit order.
    #[inline]
    pub(super) fn hit_test_portal_entries(&self) -> Vec<TransientPortalEntry> {
        if self.tracked.transient_portals.is_empty() || self.tracked.all_popups_grafted {
            return Vec::new();
        }
        // Preserve the shared show order when the overlay also has
        // independent popups.
        self.ordered_transient_portal_entries()
    }

    fn shown_portal(
        &self,
        id: ElementId,
    ) -> Option<(&TransientPortalMarker, ElementId, ElementId, ElementId)> {
        let marker = self
            .transient_portal_marker(id)
            .filter(|marker| marker.show)?;
        let element = self.elements.get(id.0)?;
        // Environment scopes materialize one transparent child. The
        // open OverlayPortal materializes a Stack beneath that scope.
        let stack = *element.children.first()?;
        let stack_element = self.elements.get(stack.0)?;
        let anchor = *stack_element.children.get(marker.anchor_child_index)?;
        let popup = *stack_element.children.get(marker.popup_child_index)?;
        Some((marker, stack, anchor, popup))
    }

    fn transient_portal_entry(&self, id: ElementId) -> Option<TransientPortalEntry> {
        let (marker, stack, anchor, popup) = self.shown_portal(id)?;
        let element = self.elements.get(id.0)?;
        let mut parent = element.parent;
        let mut transient_parent = None;
        while let Some(ancestor) = parent {
            let ancestor_element = self.elements.get(ancestor.0)?;
            if matches!(
                ancestor_element.widget.kind(),
                WidgetKind::Visibility { visible: false, .. }
            ) {
                return None;
            }
            if !marker.root_overlay
                && transient_parent.is_none()
                && ancestor_element
                    .environment_override
                    .as_deref()
                    .and_then(|scope| scope.value.downcast_ref::<TransientPortalMarker>())
                    .is_some_and(|ancestor_marker| ancestor_marker.show)
            {
                transient_parent = Some(TransientSurfaceId::from_parts(
                    ancestor.0.index(),
                    ancestor.0.generation(),
                ));
            }
            parent = ancestor_element.parent;
        }
        Some((
            TransientSurfaceId::from_parts(id.0.index(), id.0.generation()),
            marker.clone(),
            transient_parent,
            stack,
            anchor,
            popup,
        ))
    }

    /// The shown popups from the bottom to the top, as they are painted. A
    /// popup is above those in its anchor and below those in its own content;
    /// siblings with a show order take each other's places by it, each with
    /// everything it contains.
    pub(super) fn ordered_transient_portal_entries(&self) -> Vec<TransientPortalEntry> {
        let mut entries = self.transient_portal_entries();
        entries.retain(|(_, marker, _, _, _, _)| !marker.suspended_outside_viewport());
        if entries.len() < 2 {
            return entries;
        }
        // Element ids say nothing about order, because slots are reused.
        let mut entries: Vec<_> = entries
            .into_iter()
            .map(|entry| {
                let mut path: Vec<_> =
                    std::iter::successors(Some(entry.5), |&id| self.parent(id)).collect();
                path.reverse();
                (path, entry)
            })
            .collect();
        entries.sort_by(|(left, _), (right, _)| self.compare_document_paths(left, right));
        // A popup comes after the one whose content holds it, so each
        // container's own container is known first.
        let popups: HashMap<ElementId, usize> = entries
            .iter()
            .enumerate()
            .map(|(index, (_, entry))| (entry.5, index))
            .collect();
        let mut containers: Vec<Option<usize>> = Vec::with_capacity(entries.len());
        let mut contents = vec![Vec::new(); entries.len()];
        let mut top = Vec::new();
        for (index, (path, entry)) in entries.iter().enumerate() {
            let mut container = path[..path.len() - 1]
                .iter()
                .rev()
                .find_map(|id| popups.get(id).copied());
            while let Some(outer) = container
                && self.shares_overlay_paint_scope(entry.0, entries[outer].1.0)
            {
                container = containers[outer];
            }
            containers.push(container);
            container
                .map_or(&mut top, |outer| &mut contents[outer])
                .push(index);
        }
        for siblings in contents.iter_mut().chain([&mut top]) {
            let order = |index: usize| entries[index].1.1.show_order;
            let mut raised: Vec<_> = siblings
                .iter()
                .copied()
                .filter(|&index| order(index).is_some())
                .collect();
            raised.sort_by_key(|&index| order(index));
            let mut raised = raised.into_iter();
            for slot in siblings.iter_mut() {
                if order(*slot).is_some() {
                    *slot = raised.next().expect("one popup per ordered place");
                }
            }
        }
        let mut entries: Vec<_> = entries.into_iter().map(|(_, entry)| Some(entry)).collect();
        let mut pending: Vec<_> = top.into_iter().rev().collect();
        let mut ordered = Vec::with_capacity(entries.len());
        while let Some(index) = pending.pop() {
            ordered.extend(entries[index].take());
            pending.extend(contents[index].iter().rev());
        }
        ordered
    }

    /// Compares two paths from the root in the order the tree is walked.
    fn compare_document_paths(
        &self,
        left: &[ElementId],
        right: &[ElementId],
    ) -> std::cmp::Ordering {
        let shared = left
            .iter()
            .zip(right)
            .take_while(|(left, right)| left == right)
            .count();
        match (left.get(shared), right.get(shared)) {
            (Some(left_child), Some(right_child)) => {
                let position = |child| {
                    let parent = self.elements.get(left[shared.checked_sub(1)?].0)?;
                    parent.children.iter().position(|id| id == child)
                };
                position(left_child).cmp(&position(right_child))
            }
            _ => left.len().cmp(&right.len()),
        }
    }

    /// The closest shown popup whose content, not its anchor, holds `id`.
    fn transient_content_owner(&self, id: TransientSurfaceId) -> Option<TransientSurfaceId> {
        let mut child = ElementId(ArenaId::from_parts(id.index(), id.generation()));
        let mut inside = None;
        while let Some(parent) = self.parent(child) {
            if let Some((_, stack, _, popup)) = self.shown_portal(parent)
                && inside == Some((stack, popup))
            {
                return Some(TransientSurfaceId::from_parts(
                    parent.0.index(),
                    parent.0.generation(),
                ));
            }
            inside = Some((parent, child));
            child = parent;
        }
        None
    }

    /// Records the input or command responsible for subsequent frame work.
    /// The value is retained until another trigger replaces it so an input
    /// callback that merely schedules a frame remains attributable later.
    pub fn set_diagnostic_trigger(&self, trigger: impl Into<String>) {
        self.recursion_diagnostics.set_trigger(trigger);
    }

    /// Like [`Self::set_diagnostic_trigger`] for an input event, but defers
    /// formatting until a recursion report is produced. Only the report
    /// metadata is retained, not the event or its text payload.
    pub fn set_diagnostic_input_trigger(
        &self,
        prefix: Option<&'static str>,
        event: &incular_core::input::InputEvent,
    ) {
        self.recursion_diagnostics.set_input_trigger(prefix, event);
    }

    /// Returns the most recent recursion report. Reports are also persisted to
    /// the platform crash-report directory before the guard panics.
    #[must_use]
    pub fn last_recursion_report(&self) -> Option<RecursionReport> {
        self.recursion_diagnostics.last_report()
    }

    /// Overrides the recursion crash-log directory, primarily for embedders
    /// and deterministic tests.
    pub fn set_recursion_report_directory(&self, path: impl Into<std::path::PathBuf>) {
        self.recursion_diagnostics.set_report_directory(path);
    }

    /// Sets the maximum nested pipeline depth. Debug and DevTools builds also
    /// detect exact retained-node re-entry before this fallback is reached.
    pub fn set_recursion_limit(&self, limit: usize) {
        self.recursion_diagnostics.set_limit(limit);
    }

    pub(super) fn guard_phase_root(&self, phase: FramePhase) -> crate::recursion::ActivePhaseGuard {
        self.recursion_diagnostics
            .enter(DiagnosticNode::phase_root(phase))
    }

    pub(super) fn guard_element(
        &self,
        phase: FramePhase,
        id: ElementId,
    ) -> crate::recursion::ActivePhaseGuard {
        let kind = if self.recursion_diagnostics.describes_next_node() {
            self.elements
                .get(id.0)
                .map_or("UnmountedElement", |element| element.widget.type_().name())
        } else {
            ""
        };
        self.recursion_diagnostics.enter(DiagnosticNode {
            phase,
            id: Some(DiagnosticNodeId::Element(id)),
            kind,
            constraints: None,
        })
    }

    pub(super) fn guard_render(
        &self,
        phase: FramePhase,
        id: RenderObjectId,
        constraints: Option<Constraints>,
    ) -> crate::recursion::ActivePhaseGuard {
        let kind = if self.recursion_diagnostics.describes_next_node() {
            self.element_for_render(id)
                .and_then(|element| self.elements.get(element.0))
                .map_or("DetachedRenderObject", |element| {
                    element.widget.type_().name()
                })
        } else {
            ""
        };
        self.recursion_diagnostics.enter(DiagnosticNode {
            phase,
            id: Some(DiagnosticNodeId::Render(id)),
            kind,
            constraints,
        })
    }

    /// Starts one bounded Deep-profiler frame. Calling this again discards an
    /// unfinished capture, which keeps stale target sessions from retaining
    /// trace data indefinitely.
    #[cfg(feature = "devtools")]
    pub fn begin_deep_trace(&mut self, max_events: usize) {
        self.deep_trace = Some(DeepTraceCapture::new(max_events));
    }

    /// Finishes a Deep-profiler frame and transfers its bounded storage.
    #[cfg(feature = "devtools")]
    pub fn take_deep_trace(&mut self) -> Option<(Vec<TraceEvent>, u32)> {
        self.deep_trace
            .take()
            .map(|capture| (capture.events, capture.dropped_events))
    }

    #[cfg(feature = "devtools")]
    pub fn devtools_trace_begin_element(
        &mut self,
        id: ElementId,
        phase: TracePhase,
    ) -> Option<u32> {
        self.deep_trace.as_ref()?;
        let target = crate::devtools::dev_id(self.tree_id(), id);
        self.deep_trace.as_mut()?.begin(target, phase)
    }

    #[cfg(feature = "devtools")]
    pub fn devtools_trace_end(&mut self, token: Option<u32>) {
        if let Some(capture) = &mut self.deep_trace {
            capture.end(token);
        }
    }
    pub fn mount(&mut self, widget: Widget) -> Result<ElementId, TreeError> {
        let _phase_guard = self.guard_phase_root(FramePhase::Build);
        if let Some(root) = self.root {
            self.unmount(root)?;
        }
        self.finalize_parked_global_elements();
        let root = match self.mount_element(None, widget) {
            Ok(root) => root,
            Err(error) => {
                self.retiring_image_streams.clear();
                return Err(error);
            }
        };
        self.root = Some(root);
        self.refresh_hosted_scope_membership();
        self.refresh_notification_listeners();
        Ok(root)
    }
    #[must_use]
    pub fn root(&self) -> Option<ElementId> {
        self.root
    }
    /// Gives an inspector a borrowed context for a currently mounted
    /// element, including completed child and ancestor relationships.
    #[doc(hidden)]
    pub fn with_element_context<R>(
        &self,
        id: ElementId,
        inspect: impl FnOnce(&BuildContext<'_>) -> R,
    ) -> Option<R> {
        let context = BuildContext::for_element(self, id)?;
        Some(inspect(&context))
    }

    /// Finds the first mounted element whose widget carries exactly `key`.
    #[must_use]
    pub fn element_with_key(&self, key: &Key) -> Option<ElementId> {
        self.elements.iter().find_map(|(raw, element)| {
            (element.widget.key() == Some(key)).then_some(ElementId(raw))
        })
    }
    #[must_use]
    pub fn element_count(&self) -> usize {
        self.elements.len()
    }
    #[must_use]
    pub fn render_object_count(&self) -> usize {
        self.renders.len()
    }
    /// The first mounted sliver viewport's retained materialization state.
    #[must_use]
    pub fn sliver_viewport_diagnostics(&self) -> Option<SliverViewportDiagnostics> {
        self.tracked
            .sliver_viewports
            .iter()
            .find_map(|id| self.viewport_diagnostics(*id))
    }
    fn viewport_diagnostics(&self, id: ElementId) -> Option<SliverViewportDiagnostics> {
        let element = self.elements.get(id.0)?;
        let WidgetKind::SliverViewport { config } = element.widget.kind() else {
            return None;
        };
        let render = self.renders.get(element.render.0)?;
        let mut indices = element
            .sliver_child_ids()
            .iter()
            .filter_map(|id| id.item_index());
        let first = indices.next();
        let (start, end) = first.map_or((0, 0), |first| {
            indices.fold((first, first + 1), |(min, max), index| {
                (min.min(index), max.max(index + 1))
            })
        });
        let mut laid_out_item_indices = Vec::new();
        let mut kept_alive_item_indices = Vec::new();
        for (&child, id) in element.children.iter().zip(element.sliver_child_ids()) {
            let Some(index) = id.item_index() else {
                continue;
            };
            let Some(render) = self.render_id(child).and_then(|id| self.renders.get(id.0)) else {
                continue;
            };
            if render.parked {
                kept_alive_item_indices.push(index);
            } else {
                laid_out_item_indices.push(index);
            }
        }
        laid_out_item_indices.sort_unstable();
        kept_alive_item_indices.sort_unstable();
        Some(SliverViewportDiagnostics {
            logical_item_count: config
                .delegate
                .child_count()
                .unwrap_or(element.sliver_child_ids().len()),
            materialized_item_count: element.sliver_child_ids().len(),
            materialized_range: start..end,
            laid_out_item_indices,
            kept_alive_item_indices,
            scroll_offset: config.controller.offset(),
            viewport_extent: config.axis.main_extent(render.size),
            cache_extent: config
                .cache_extent
                .resolve(config.axis.main_extent(render.size)),
            element_count: self.elements.len(),
            render_object_count: self.renders.len(),
            picture_layer_count: self.compositor.diagnostics().layers as usize,
        })
    }
    #[must_use]
    pub fn diagnostics(&self) -> Diagnostics {
        self.diagnostics
    }
    /// Associates mounted plain text with the overlapping semantic labels used
    /// for captured-frame contrast checks. It never substitutes widget names
    /// for actual shaping or paint geometry.
    #[must_use]
    pub fn text_contrast_candidates(&self) -> Vec<incular_semantics::TextContrastCandidate> {
        use incular_semantics::TextContrastCandidate;
        use incular_text::{FontWeight, TextStyle};
        struct TextRun {
            bounds: Rect,
            sample: Rect,
            font_size: Option<f32>,
            bold: bool,
        }
        let mut by_text = std::collections::HashMap::<&str, Vec<TextRun>>::new();
        let mut pending: Vec<_> = self.root.into_iter().collect();
        while let Some(id) = pending.pop() {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            pending.extend(element.children.iter().rev().copied());
            let WidgetKind::Text {
                text,
                style,
                spans: None,
                inline: None,
                ..
            } = element.widget.kind()
            else {
                continue;
            };
            let Some((transform, size)) = self.element_geometry(id) else {
                continue;
            };
            if text.is_empty() || size.width <= 0. || size.height <= 0. {
                continue;
            }
            let Some(bounds) =
                transform.try_transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, size))
            else {
                continue;
            };
            let local = Rect::from_origin_size(
                Offset::new(-4., -4.),
                Size::new(size.width + 8., size.height + 8.),
            );
            let Some(sample) = transform.try_transform_rect_bbox(local) else {
                continue;
            };
            let base = element.render_context.get::<TextStyle>();
            let effective = base.as_ref().map(|base| base.merge(style));
            let effective = effective.as_ref().unwrap_or(style);
            by_text.entry(text.as_str()).or_default().push(TextRun {
                bounds,
                sample,
                font_size: effective.has_explicit_size.then_some(effective.size),
                bold: effective.weight == FontWeight::BOLD,
            });
        }
        let mut output = Vec::new();
        for (id, semantic) in self.semantics.iter() {
            let Some(text) = semantic
                .label
                .as_deref()
                .filter(|text| !text.is_empty())
                .or(semantic.value.as_deref())
            else {
                continue;
            };
            if let Some(candidates) = by_text.get(text) {
                output.extend(
                    candidates
                        .iter()
                        .filter(|run| run.bounds.intersects(semantic.bounds))
                        .map(|run| TextContrastCandidate {
                            node: id,
                            sample_bounds: run.sample,
                            font_size: run.font_size,
                            bold: run.bold,
                        }),
                );
            }
        }
        output
    }

    /// Reports a missing mounted Title, regardless of where it is nested.
    /// An empty tree has nothing to evaluate.
    #[must_use]
    pub fn evaluate_application_title(&self) -> Option<crate::MissingApplicationTitle> {
        let mut pending = vec![self.root?];
        while let Some(id) = pending.pop() {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            if element.widget.type_() == crate::tree::widget::WidgetType::Title {
                return None;
            }
            pending.extend(element.children.iter().rev().copied());
        }
        Some(crate::MissingApplicationTitle {
            semantic_root: self.semantics.root(),
        })
    }

    /// Retained, renderer-independent semantic tree. It reflects meaningful
    /// controls, rather than paint commands or compositor pictures.
    #[must_use]
    pub fn semantics(&self) -> &SemanticsTree {
        &self.semantics
    }
    /// Role issues from the most recent semantics update in a debug build.
    #[must_use]
    pub fn debug_semantic_role_issues(&self) -> &[incular_semantics::SemanticRoleIssue] {
        #[cfg(debug_assertions)]
        return &self.semantic_role_issues;
        #[cfg(not(debug_assertions))]
        return &[];
    }
    #[must_use]
    pub fn semantics_diagnostics(&self) -> SemanticsDiagnostics {
        self.semantics.diagnostics()
    }
    /// The node that has the semantics of `element`, its own or one that
    /// absorbed them.
    #[must_use]
    pub fn semantic_node_for_element(&self, element: ElementId) -> Option<SemanticNodeId> {
        let element = self.absorbed_semantics.owner(element).unwrap_or(element);
        self.viewport_semantic_panes
            .get(&element)
            .or_else(|| self.semantic_ids.get(&element))
            .copied()
    }
    #[must_use]
    pub fn element_for_semantic_node(&self, node: SemanticNodeId) -> Option<ElementId> {
        self.semantic_ids
            .iter()
            .find_map(|(element, current)| {
                (*current == node
                    && (!self.viewport_semantic_panes.contains_key(element)
                        || self
                            .semantics
                            .node(node)
                            .is_some_and(|node| node.role == SemanticRole::ScrollView)))
                .then_some(*element)
            })
            .or_else(|| {
                self.viewport_semantic_panes
                    .iter()
                    .find_map(|(element, current)| (*current == node).then_some(*element))
            })
    }
    #[must_use]
    pub fn semantics_debug_dump(&self) -> String {
        self.semantics.debug_dump()
    }
    /// Reports the retained semantics in traversal or inverse hit-test order.
    #[must_use]
    pub fn semantics_debug_dump_in_order(
        &self,
        order: incular_semantics::DebugSemanticsDumpOrder,
    ) -> String {
        use incular_semantics::DebugSemanticsDumpOrder;
        match order {
            DebugSemanticsDumpOrder::Traversal => self.semantics.debug_dump(),
            DebugSemanticsDumpOrder::InverseHitTest => self.semantics.debug_dump_limited_ordered(
                usize::MAX,
                usize::MAX,
                usize::MAX,
                |parent| {
                    self.semantic_point_order
                        .get(&parent)
                        .map(|order| order.iter().map(|&(_, child)| child).collect())
                },
            ),
        }
    }

    /// Bounded semantic diagnostics for in-app debuggers. The limit is
    /// applied before formatting labels or traversing descendants.
    #[must_use]
    pub fn semantics_debug_dump_bounded(&self, max_nodes: usize) -> String {
        self.semantics.debug_dump_bounded(max_nodes)
    }
    pub fn note_semantic_action(&mut self) {
        self.semantics.note_action();
    }
    pub fn take_unmounted(&mut self) -> Vec<ElementId> {
        let removed = std::mem::take(&mut self.unmounted);
        self.named_route_focus
            .prune_unmounted(&removed, |id| self.elements.contains(id.0));
        removed
    }
    /// Takes back the list [`Self::take_unmounted`] returned, so the next
    /// page that leaves does not have to grow one again.
    pub fn recycle_unmounted(&mut self, mut removed: Vec<ElementId>) {
        const MAX_KEPT: usize = 1024;
        if self.unmounted.is_empty()
            && removed.capacity() > self.unmounted.capacity()
            && removed.capacity() <= MAX_KEPT
        {
            removed.clear();
            self.unmounted = removed;
        }
    }
    #[must_use]
    pub fn element_exists(&self, id: ElementId) -> bool {
        self.elements.contains(id.0)
    }

    /// The last materialized layout of a mounted two-dimensional viewport.
    /// Returns no value before the first layout or for a different render kind.
    #[must_use]
    pub fn two_dimensional_layout(
        &self,
        element: ElementId,
    ) -> Option<&crate::TwoDimensionalViewportLayout<Widget>> {
        self.renders
            .get(self.render_id(element)?.0)?
            .two_dimensional_state()?
            .layout
            .as_ref()
    }

    /// Describes the viewport's materialized render children in the last
    /// layout's main-axis order. Does not build cells, change the scroll
    /// position, or include parked keep-alives outside that layout window.
    #[must_use]
    pub fn debug_describe_two_dimensional_children(
        &self,
        viewport: ElementId,
    ) -> Option<Vec<String>> {
        let layout = self.two_dimensional_layout(viewport)?;
        let parent = self.elements.get(viewport.0)?;
        let by_vicinity = parent
            .advanced_child_keys()
            .iter()
            .zip(&parent.children)
            .filter_map(|(key, &element)| match key {
                AdvancedChildKey::TwoDimensional(vicinity) => Some((*vicinity, element)),
                _ => None,
            })
            .collect::<std::collections::HashMap<_, _>>();
        Some(
            layout
                .children
                .iter()
                .filter_map(|cell| {
                    let &id = by_vicinity.get(&cell.vicinity)?;
                    let kind = self.elements.get(id.0)?.widget.debug_type_name();
                    let render = self.render_id(id)?;
                    Some(format!("{}: {kind} {render:?}", cell.vicinity))
                })
                .collect(),
        )
    }

    /// Finds an already materialized grid cell without building it or
    /// moving either viewport position. A parked keep-alive cell remains
    /// materialized until its request is released.
    #[must_use]
    pub fn two_dimensional_child(
        &self,
        viewport: ElementId,
        vicinity: ChildVicinity,
    ) -> Option<ElementId> {
        self.two_dimensional_layout(viewport)?;
        let parent = self.elements.get(viewport.0)?;
        let index = parent
            .advanced_child_keys()
            .iter()
            .position(|key| *key == AdvancedChildKey::TwoDimensional(vicinity))?;
        parent.children.get(index).copied()
    }

    /// Read the current direct parent data without materializing a cell.
    /// A cell that is retained offscreen still has its data and keep-alive
    /// request, but no offsets in the current layout.
    #[must_use]
    pub fn two_dimensional_cell_parent_data<T: 'static>(
        &self,
        viewport: ElementId,
        vicinity: ChildVicinity,
    ) -> Option<crate::TwoDimensionalCellParentData<'_, T>> {
        use crate::advanced_scrolling::TwoDimensionalCellDataEntry;

        let root = self.two_dimensional_child(viewport, vicinity)?;
        let state = self
            .renders
            .get(self.render_id(viewport)?.0)?
            .two_dimensional_state()?;
        let layout = state.layout.as_ref()?.child(vicinity).map_or(
            crate::TwoDimensionalViewportParentData {
                vicinity: Some(vicinity),
                visible: Some(false),
                ..Default::default()
            },
            |child| child.parent_data(),
        );
        let mut mounted = self.elements.get(root.0)?;
        if state
            .viewport
            .as_ref()?
            .delegate()
            .adds_repaint_boundaries()
            && matches!(mounted.widget.kind(), WidgetKind::RepaintBoundary { .. })
        {
            // Only the delegate's own intervening boundary is transparent
            // here. Do not find parent data on a nested layout's child.
            mounted = self.elements.get(mounted.children.first()?.0)?;
        }
        let mut data = None;
        while let Some(entry) = mounted
            .widget
            .environment_value::<TwoDimensionalCellDataEntry>()
        {
            if let Some(value) = entry.0.downcast_ref::<T>() {
                data = Some(value);
                break;
            }
            let Some(next) = mounted
                .children
                .first()
                .and_then(|id| self.elements.get(id.0))
            else {
                break;
            };
            mounted = next;
        }
        Some(crate::TwoDimensionalCellParentData {
            layout,
            keep_alive: state.keep_alive.contains_key(&root),
            data,
        })
    }

    #[must_use]
    pub fn children(&self, id: ElementId) -> Option<&[ElementId]> {
        self.elements.get(id.0).map(|e| e.children.as_slice())
    }

    pub(crate) fn preview_inspector_candidate(&self, point: Offset) -> Option<ElementId> {
        use crate::widget_previews::InspectorBoundary;

        let hit = self.element_for_render(self.hit_test(point)?)?;
        let mut candidate = Some(hit);
        while let Some(id) = candidate {
            let element = self.elements.get(id.0)?;
            if let Some(boundary) = element
                .environment_override
                .as_deref()
                .and_then(|scope| scope.value.downcast_ref::<InspectorBoundary>())
            {
                return match boundary {
                    InspectorBoundary::Preview => Some(hit),
                    InspectorBoundary::Diagnostic => None,
                };
            }
            candidate = element.parent;
        }
        None
    }

    /// Source provenance for this exact mounted preview inspector element.
    /// A child without source metadata does not inherit its preview's location.
    pub(crate) fn preview_inspector_source(
        &self,
        id: ElementId,
    ) -> Option<&crate::widget_previews::PreviewSourceLocation> {
        let element = self.elements.get(id.0)?;
        let scope = element.environment_override.as_deref()?;
        let source = scope
            .value
            .downcast_ref::<crate::widget_previews::InspectorSource>()?;
        Some(&source.0)
    }

    /// The tracked Rust creation site of the mounted descriptor, including
    /// framework code that explicitly tracks a generated widget. This does
    /// not borrow a location from an ancestor, descendant or preview.
    #[must_use]
    pub fn element_creation_site(
        &self,
        id: ElementId,
    ) -> Option<&'static std::panic::Location<'static>> {
        #[cfg(feature = "devtools")]
        {
            self.elements.get(id.0)?.widget.inspector_source()
        }
        #[cfg(not(feature = "devtools"))]
        {
            let _ = id;
            None
        }
    }

    /// Whether this live element's own widget was created in the inspector
    /// project. The mounted-object probe is debug-only, and stale IDs have no
    /// source. Preview source metadata does not stand in for widget creation.
    #[must_use]
    pub fn is_element_local_creation(
        &self,
        id: ElementId,
        roots: &crate::FlutterInspectorProjectRoots,
    ) -> bool {
        cfg!(debug_assertions)
            && self
                .elements
                .get(id.0)
                .is_some_and(|element| roots.is_widget_local(&element.widget))
    }

    /// Returns only the value provided by this exact element, never by one
    /// of its ancestors. A stale element cannot supply a mounted value.
    pub(crate) fn own_environment_value<T: std::any::Any>(&self, id: ElementId) -> Option<&T> {
        self.elements
            .get(id.0)?
            .environment_override
            .as_deref()?
            .value
            .downcast_ref()
    }

    fn diagnostic_widget_type(&self, element: &Element) -> &'static str {
        if let Some(scope) = element.environment_override.as_deref() {
            if scope.value.is::<TextDirection>() {
                return "Directionality";
            }
            if scope.value.is::<crate::MediaQueryData>() {
                return "MediaQuery";
            }
            if scope.value.is::<incular_gestures::FocusOrder>() {
                return "FocusTraversalOrder";
            }
        }
        element.widget.ancestry_diagnostic_name()
    }

    fn diagnostic_widget_identity(&self, element: &Element) -> String {
        let name = self.diagnostic_widget_type(element);
        match element.widget.key() {
            Some(Key::Global(key)) => format!("{name}-[GlobalKey#{:05x}]", key.id()),
            Some(key) => format!("{name}-[{key:?}]"),
            None => name.to_owned(),
        }
    }

    fn diagnostic_inherited_dependencies(&self, element: &Element) -> Vec<String> {
        let mut dependencies = Vec::new();
        if element.environment_boundary
            || (element.build_context.dependency_count() == 0
                && element.render_context.dependency_count() == 0)
        {
            return dependencies;
        }
        let mut parent = element.parent;
        while let Some(ancestor) = parent.and_then(|id| self.elements.get(id.0)) {
            if let Some(scope) = &ancestor.environment_override {
                let observed = scope.values().any(|value| {
                    let kind = value.value_type();
                    element
                        .build_context
                        .observes_local_provider(&ancestor.build_context, kind)
                        || element
                            .render_context
                            .observes_local_provider(&ancestor.render_context, kind)
                });
                if observed {
                    dependencies.push(self.diagnostic_widget_identity(ancestor));
                }
            }
            if ancestor.environment_boundary {
                break;
            }
            parent = ancestor.parent;
        }
        dependencies.sort_unstable();
        dependencies
    }

    fn positioned_parent_data_diagnostics(
        &self,
        id: ElementId,
    ) -> Option<incular_core::DiagnosticsNode> {
        use incular_core::{DiagnosticsNode, DiagnosticsProperty};
        use std::fmt::Write as _;

        let data = self.stack_parent_data(id)?;
        let fields = data.positioning;
        if !fields.is_positioned() {
            return None;
        }
        let fields = [
            ("top", fields.top),
            ("right", fields.right),
            ("bottom", fields.bottom),
            ("left", fields.left),
            ("width", fields.width),
            ("height", fields.height),
        ];
        let mut summary = String::new();
        for (name, value) in fields {
            if let Some(value) = value {
                let _ = write!(summary, "{name}={value:?}; ");
            }
        }
        let _ = write!(
            summary,
            "offset=Offset({:?}, {:?})",
            data.offset.x, data.offset.y
        );
        let mut node = DiagnosticsNode::property(
            &DiagnosticsProperty::message_property("parentData", summary).show_name(true),
        )
        .with_runtime_type("StackParentData")
        .with_detail("offsetX", f64::from(data.offset.x))
        .with_detail("offsetY", f64::from(data.offset.y));
        for (name, value) in fields {
            if let Some(value) = value {
                node = node.with_detail(name, f64::from(value));
            }
        }
        Some(node)
    }

    /// Captures a mounted element's diagnostic identity and retained descendants.
    ///
    /// A stale element ID has no snapshot. The data is collected only on
    /// request, leaving the normal build/layout/paint paths untouched.
    #[must_use]
    pub fn element_diagnostics(&self, id: ElementId) -> Option<incular_core::DiagnosticsNode> {
        self.collect_element_diagnostics(id, true)
    }

    /// Like [`Self::element_diagnostics`], without the descendants.
    #[must_use]
    pub fn element_diagnostics_shallow(
        &self,
        id: ElementId,
    ) -> Option<incular_core::DiagnosticsNode> {
        self.collect_element_diagnostics(id, false)
    }

    fn collect_element_diagnostics(
        &self,
        id: ElementId,
        descend: bool,
    ) -> Option<incular_core::DiagnosticsNode> {
        use incular_core::{DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty};

        self.elements.get(id.0)?;
        let mut pending = vec![(None, id, None::<String>)];
        let mut visited: Vec<(Option<usize>, DiagnosticsNode, Vec<DiagnosticsNode>)> = Vec::new();
        while let Some((parent, id, name)) = pending.pop() {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let widget_type = self.diagnostic_widget_type(element);
            let stateful = matches!(
                element.widget.kind(),
                WidgetKind::LayoutBuilder {
                    retained: Some(_),
                    ..
                }
            );
            let mut node = DiagnosticsNode::new(
                self.diagnostic_widget_identity(element),
                "_ElementDiagnosticableTreeNode",
            )
            .with_detail("widgetRuntimeType", widget_type)
            .with_detail("stateful", stateful);
            if let Some(name) = name {
                node = node.named(name);
            }
            if let Some(render) = self.renders.get(element.render.0) {
                let describe = |name, value: String, level| {
                    DiagnosticsNode::property(
                        &DiagnosticsProperty::message_property(name, value)
                            .show_name(true)
                            .level(level),
                    )
                };
                let flag = |name, value, level| {
                    DiagnosticsNode::property(
                        &DiagnosticsProperty::new(name, Some(value)).level(level),
                    )
                };
                let mut properties = Vec::with_capacity(13);
                let render_type = match render.object.kind() {
                    RenderKind::Flex { flex, .. } => {
                        let enum_name = |mut text: String| {
                            if let Some(initial) = text.get_mut(..1) {
                                initial.make_ascii_lowercase();
                            }
                            text
                        };
                        properties.extend([
                            describe(
                                "direction",
                                enum_name(format!("{:?}", flex.direction)),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "mainAxisAlignment",
                                enum_name(format!("{:?}", flex.main_axis_alignment)),
                                DiagnosticLevel::Info,
                            )
                            .with_runtime_type("EnumProperty<MainAxisAlignment>"),
                            describe(
                                "crossAxisAlignment",
                                enum_name(format!("{:?}", flex.cross_axis_alignment)),
                                DiagnosticLevel::Info,
                            )
                            .with_runtime_type("EnumProperty<CrossAxisAlignment>"),
                        ]);
                        Some("RenderFlex")
                    }
                    RenderKind::Colored { color, .. } => {
                        let color = color.current();
                        properties.push(describe(
                            "color",
                            format!("Color(0x{:08x})", color.to_argb32()),
                            DiagnosticLevel::Info,
                        ));
                        Some("_RenderColoredBox")
                    }
                    RenderKind::Decorated {
                        background,
                        paint_position,
                        ..
                    } => {
                        let position = match paint_position {
                            crate::DecorationPosition::Background => "background",
                            crate::DecorationPosition::Foreground => "foreground",
                        };
                        properties.push(describe(
                            "decorationPosition",
                            position.into(),
                            DiagnosticLevel::Info,
                        ));
                        if let Some(Brush::Solid(color)) = background {
                            let argb = color.to_argb32();
                            properties.push(
                                describe(
                                    "decorationColor",
                                    format!("Color(0x{argb:08x})"),
                                    DiagnosticLevel::Info,
                                )
                                .with_detail("argb", argb),
                            );
                        }
                        Some("RenderDecoratedBox")
                    }
                    RenderKind::SliverViewport { config } => {
                        let (center, anchor) = config.delegate.diagnostic_center();
                        properties.extend([
                            describe(
                                "axisDirection",
                                format!("{:?}", config.effective_axis_direction())
                                    .to_ascii_lowercase(),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "crossAxisDirection",
                                format!("{:?}", config.effective_cross_axis_direction())
                                    .to_ascii_lowercase(),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "scrollOffset",
                                config.controller.diagnostic_pixels().to_string(),
                                DiagnosticLevel::Info,
                            ),
                            flag(
                                "fixedOffset",
                                config.controller.is_fixed_viewport_offset(),
                                DiagnosticLevel::Info,
                            ),
                        ]);
                        if !config.shrink_wrap {
                            properties.push(describe(
                                "anchor",
                                anchor.to_string(),
                                DiagnosticLevel::Info,
                            ));
                            if let Some(center) = center {
                                properties.push(describe(
                                    "centerSliver",
                                    center.to_string(),
                                    DiagnosticLevel::Info,
                                ));
                            }
                        }
                        Some(if config.shrink_wrap {
                            "RenderShrinkWrappingViewport"
                        } else {
                            "RenderViewport"
                        })
                    }
                    RenderKind::CustomLayout {
                        delegate: crate::custom_layout::CustomLayoutDelegate::Slotted(_),
                    } => Some("SlottedRenderBox"),
                    RenderKind::Table {
                        columns,
                        row_decoration_slots,
                        sparse_grid,
                        ..
                    } => {
                        let decorations =
                            row_decoration_slots.as_ref().map_or(0, |slots| slots.len());
                        let cells = render.children.len().saturating_sub(decorations);
                        let grid = crate::layout::table::TableSlots::new(
                            *columns,
                            cells,
                            sparse_grid.as_deref(),
                        );
                        properties.extend([
                            describe("columns", columns.to_string(), DiagnosticLevel::Info),
                            describe("rows", grid.row_count().to_string(), DiagnosticLevel::Info),
                        ]);
                        Some("RenderTable")
                    }
                    RenderKind::Text {
                        text,
                        style,
                        align,
                        text_direction,
                        width_policy,
                        max_lines,
                        overflow,
                        ..
                    } => {
                        // RenderKind's alignment is physical for shaping.
                        // Inspect the owning descriptor and retained defaults
                        // without subscribing or performing layout.
                        let logical_align = match element.widget.kind() {
                            WidgetKind::Text {
                                align: requested,
                                style_source,
                                ..
                            } => requested
                                .or_else(|| {
                                    if *style_source == super::specs::TextStyleSource::Inherited {
                                        element
                                            .render_context
                                            .read::<crate::DefaultTextParagraph>()
                                            .and_then(|defaults| defaults.align)
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(TextAlign::Start),
                            _ => *align,
                        };
                        let wrapping = if width_policy.soft_wrap() {
                            "wrapping at box width"
                        } else {
                            "no wrapping"
                        };
                        properties.extend([
                            describe("text", text.clone(), DiagnosticLevel::Info),
                            describe(
                                "textAlign",
                                format!("{logical_align:?}").to_ascii_lowercase(),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "resolvedTextAlign",
                                format!("{align:?}").to_ascii_lowercase(),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "textDirection",
                                format!("{text_direction:?}").to_ascii_lowercase(),
                                DiagnosticLevel::Info,
                            ),
                            describe("softWrap", wrapping.into(), DiagnosticLevel::Info),
                            describe(
                                "overflow",
                                format!("{overflow:?}").to_ascii_lowercase(),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "maxLines",
                                max_lines
                                    .map_or_else(|| "unlimited".into(), |limit| limit.to_string()),
                                DiagnosticLevel::Info,
                            ),
                        ]);
                        if let Some(locale) = &style.locale {
                            properties.push(describe(
                                "locale",
                                locale.clone(),
                                DiagnosticLevel::Info,
                            ));
                        }
                        Some("RenderParagraph")
                    }
                    RenderKind::TextField(field) => {
                        // Inspect the editor without subscribing the caller
                        // to caret, text, or scroll changes. The diagnostic
                        // contains layout/configuration metadata, not text.
                        let (selection, scroll) = {
                            let _untracked = incular_core::reactivity::TrackingGuard::untracked();
                            let selection = if field.obscure_text {
                                "redacted".into()
                            } else {
                                let selection = field.controller.flutter_selection();
                                if selection.base_offset < 0 || selection.extent_offset < 0 {
                                    "null".into()
                                } else {
                                    format!(
                                        "{} → {} (UTF-16)",
                                        selection.base_offset, selection.extent_offset,
                                    )
                                }
                            };
                            let scroll = self
                                .text_field_scroll_offset(id)
                                .unwrap_or_else(|| field.scroll_offset(0., 0.));
                            (selection, scroll)
                        };
                        let color = |color: Color| format!("Color(0x{:08x})", color.to_argb32());
                        let lines = |lines: Option<usize>, absent: &str| {
                            lines.map_or_else(|| absent.to_owned(), |lines| lines.to_string())
                        };
                        let height = match field.style.line_height {
                            None | Some(incular_text::LineHeight::Normal) => "normal".into(),
                            Some(incular_text::LineHeight::Multiplier(factor)) => {
                                format!("{factor:?}x")
                            }
                            Some(incular_text::LineHeight::Absolute(pixels)) => {
                                format!("{pixels:?}px")
                            }
                        };
                        properties.extend([
                            describe(
                                "cursorColor",
                                color(field.cursor_color),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "showCursor",
                                field.show_cursor.to_string(),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "maxLines",
                                lines(field.max_lines, "unlimited"),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "minLines",
                                lines(field.min_lines, "null"),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "selectionColor",
                                field.selection_color.map_or_else(|| "null".into(), color),
                                DiagnosticLevel::Info,
                            ),
                            describe("selection", selection, DiagnosticLevel::Info),
                            describe(
                                "scrollOffset",
                                format!("({:?}, {:?})", scroll.x, scroll.y),
                                DiagnosticLevel::Info,
                            ),
                            describe(
                                "fontSize",
                                format!("{:?}", field.style.size),
                                DiagnosticLevel::Info,
                            ),
                            describe("lineHeight", height, DiagnosticLevel::Info),
                        ]);
                        if let Some(locale) = &field.style.locale {
                            properties.push(describe(
                                "locale",
                                locale.clone(),
                                DiagnosticLevel::Info,
                            ));
                        }
                        Some("RenderEditable")
                    }
                    RenderKind::Limited {
                        max_width,
                        max_height,
                    } => {
                        properties.extend(
                            [("maxWidth", *max_width), ("maxHeight", *max_height)].map(
                                |(name, value)| {
                                    DiagnosticsNode::property(
                                        &DiagnosticsProperty::double(name, Some(f64::from(value)))
                                            .default_value(Some(f64::INFINITY)),
                                    )
                                },
                            ),
                        );
                        Some("RenderLimitedBox")
                    }
                    RenderKind::Overflow {
                        min_width,
                        max_width,
                        min_height,
                        max_height,
                        alignment,
                        fit,
                    } => {
                        properties.push(describe(
                            "alignment",
                            alignment.to_string(),
                            DiagnosticLevel::Info,
                        ));
                        properties.extend(
                            [
                                ("minWidth", *min_width),
                                ("maxWidth", *max_width),
                                ("minHeight", *min_height),
                                ("maxHeight", *max_height),
                            ]
                            .map(|(name, value)| {
                                DiagnosticsNode::property(
                                    &DiagnosticsProperty::double(name, value.map(f64::from))
                                        .if_null(format!("use parent {name} constraint")),
                                )
                            }),
                        );
                        let fit = match fit {
                            OverflowBoxFit::Max => "max",
                            OverflowBoxFit::DeferToChild => "deferToChild",
                        };
                        properties.push(describe("fit", fit.into(), DiagnosticLevel::Info));
                        Some("RenderConstrainedOverflowBox")
                    }
                    RenderKind::Constrained { constraints, .. } => {
                        properties.push(describe(
                            "additionalConstraints",
                            constraints.to_string(),
                            DiagnosticLevel::Info,
                        ));
                        Some("RenderConstrainedBox")
                    }
                    RenderKind::Fractional {
                        width_factor,
                        height_factor,
                        alignment,
                    } => {
                        properties.push(describe(
                            "alignment",
                            alignment.to_string(),
                            DiagnosticLevel::Info,
                        ));
                        properties.extend(
                            [
                                ("widthFactor", *width_factor),
                                ("heightFactor", *height_factor),
                            ]
                            .map(|(name, value)| {
                                DiagnosticsNode::property(
                                    &DiagnosticsProperty::double(name, value.map(f64::from))
                                        .default_value(None),
                                )
                            }),
                        );
                        Some("RenderFractionallySizedOverflowBox")
                    }
                    _ => None,
                };
                if let Some(render_type) = render_type {
                    let id = element.render.0;
                    let short_id = (id.index() ^ id.generation().rotate_left(10)) & 0xfffff;
                    properties.push(describe(
                        "renderObject",
                        format!("{render_type}#{short_id:05x}"),
                        DiagnosticLevel::Info,
                    ));
                }
                if let Some(direction) = self.own_environment_value::<TextDirection>(id) {
                    let value = match direction {
                        TextDirection::Ltr => "ltr",
                        TextDirection::Rtl => "rtl",
                    };
                    properties.push(describe(
                        "textDirection",
                        value.into(),
                        DiagnosticLevel::Info,
                    ));
                }
                let inherited = self.diagnostic_inherited_dependencies(element);
                if !inherited.is_empty() {
                    properties.push(DiagnosticsNode::property(&DiagnosticsProperty::iterable(
                        "dependencies",
                        Some(inherited),
                    )));
                }
                if let Some(constraints) = render.constraints {
                    if !matches!(render.object.kind(), RenderKind::Positioned { .. })
                        && !self.forwards_container_parent_data(element.render)
                        && let Some(parent_data) = self.positioned_parent_data_diagnostics(id)
                    {
                        properties.push(parent_data);
                    }
                    properties.push(describe(
                        "constraints",
                        format!("{constraints:?}"),
                        DiagnosticLevel::Info,
                    ));
                    properties.push(describe(
                        "size",
                        format!("{:?}", render.size),
                        DiagnosticLevel::Info,
                    ));
                    properties.push(describe(
                        "offset",
                        format!("{:?}", render.offset),
                        DiagnosticLevel::Info,
                    ));
                }
                properties.push(flag(
                    "needsLayout",
                    render.dirty.contains(DirtyFlags::LAYOUT),
                    DiagnosticLevel::Debug,
                ));
                properties.push(flag(
                    "needsPaint",
                    render.dirty.contains(DirtyFlags::PAINT),
                    DiagnosticLevel::Debug,
                ));
                if let Some(baseline) = render.baseline {
                    properties.push(DiagnosticsNode::property(
                        &DiagnosticsProperty::double("baseline", Some(f64::from(baseline)))
                            .level(DiagnosticLevel::Fine),
                    ));
                }
                properties.push(describe(
                    "renderId",
                    format!("{:?}", element.render),
                    DiagnosticLevel::Hidden,
                ));
                node = node.with_properties(properties);
            }
            if !descend {
                return Some(node);
            }
            let index = visited.len();
            if let WidgetKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Slotted(layout),
                ..
            } = element.widget.kind()
            {
                let names = layout.debug_child_names();
                pending.extend(
                    element
                        .children
                        .iter()
                        .enumerate()
                        .map(|(slot, &child)| (Some(index), child, names.get(slot).cloned())),
                );
            } else if let WidgetKind::Table {
                sparse_grid: Some(grid),
                ..
            } = element.widget.kind()
            {
                debug_assert_eq!(grid.coordinates().len(), element.children.len());
                pending.extend(element.children.iter().zip(grid.coordinates()).map(
                    |(&child, &(row, column))| {
                        (Some(index), child, Some(format!("cell ({row}, {column})")))
                    },
                ));
            } else {
                pending.extend(
                    element
                        .children
                        .iter()
                        .map(|&child| (Some(index), child, None)),
                );
            }
            visited.push((parent, node, Vec::new()));
        }
        // Depth first in reverse sibling order, then children before parents.
        while let Some((parent, node, children)) = visited.pop() {
            let node = node.with_children(children);
            if let Some(parent) = parent {
                visited[parent].2.push(node);
            } else {
                return Some(node);
            }
        }
        None
    }

    /// Captures the mounted Wrap render object's actual layout policy.
    /// Other render kinds and stale IDs do not produce Wrap diagnostics.
    #[must_use]
    pub fn render_wrap_diagnostics(
        &self,
        id: RenderObjectId,
    ) -> Option<incular_core::DiagnosticsNode> {
        use incular_core::{DiagnosticsNode, DiagnosticsProperty};

        let node = self.renders.get(id.0)?;
        let RenderKind::Wrap { wrap, .. } = node.object.kind() else {
            return None;
        };
        let short_id = (id.0.index() ^ id.0.generation().rotate_left(10)) & 0xfffff;
        let mut properties = crate::Wrap::render_diagnostic_properties(wrap);
        if let Some(constraints) = node.constraints {
            properties.insert(
                0,
                DiagnosticsNode::property(&DiagnosticsProperty::message_property(
                    "size",
                    format!("{:?}", node.size),
                )),
            );
            properties.insert(
                0,
                DiagnosticsNode::property(&DiagnosticsProperty::message_property(
                    "constraints",
                    format!("{constraints:?}"),
                )),
            );
        }
        Some(
            DiagnosticsNode::new(format!("RenderWrap#{short_id:05x}"), "RenderWrap")
                .with_properties(properties),
        )
    }

    /// Captures the current mounted Flex render state for inspection.
    /// The snapshot does not perform layout and rejects stale or non-Flex IDs.
    #[must_use]
    pub fn render_flex_diagnostics(
        &self,
        id: RenderObjectId,
    ) -> Option<incular_core::DiagnosticsNode> {
        use incular_core::{DiagnosticsNode, DiagnosticsProperty};

        let node = self.renders.get(id.0)?;
        let RenderKind::Flex {
            flex,
            clip_behavior,
            text_baseline,
        } = node.object.kind()
        else {
            return None;
        };
        let describe = |name, value| {
            DiagnosticsNode::property(
                &DiagnosticsProperty::message_property(name, value).show_name(true),
            )
        };
        let mut properties = Vec::with_capacity(11);
        if let Some(constraints) = node.constraints {
            properties.push(describe("constraints", format!("{constraints:?}")));
            properties.push(describe("size", format!("{:?}", node.size)));
        }
        properties.extend([
            describe("direction", format!("{:?}", flex.direction)),
            describe(
                "mainAxisAlignment",
                format!("{:?}", flex.main_axis_alignment),
            ),
            describe("mainAxisSize", format!("{:?}", flex.main_axis_size)),
            describe(
                "crossAxisAlignment",
                format!("{:?}", flex.cross_axis_alignment),
            ),
            describe("textDirection", format!("{:?}", flex.text_direction)),
            describe(
                "verticalDirection",
                format!("{:?}", flex.vertical_direction),
            ),
            describe("clipBehavior", format!("{clip_behavior:?}")),
            DiagnosticsNode::property(&DiagnosticsProperty::double(
                "spacing",
                Some(f64::from(flex.spacing)),
            )),
        ]);
        if let Some(baseline) = text_baseline {
            properties.push(describe("textBaseline", format!("{baseline:?}")));
        }
        let short_id = (id.0.index() ^ id.0.generation().rotate_left(10)) & 0xfffff;
        Some(
            DiagnosticsNode::new(format!("RenderFlex#{short_id:05x}"), "RenderFlex")
                .with_properties(properties),
        )
    }

    /// Rejects a follower between a layout-built overlay's anchor and its
    /// overlay: it only learns where it paints after layout.
    #[cfg(debug_assertions)]
    fn debug_check_layout_paint_transform(
        &self,
        anchor: RenderObjectId,
        overlay: Option<RenderObjectId>,
    ) -> Result<(), TreeError> {
        let mut next = Some(anchor);
        while let Some(id) = next.filter(|id| Some(*id) != overlay) {
            let Some(node) = self.renders.get(id.0) else {
                break;
            };
            if matches!(node.object.kind(), RenderKind::Follower { .. }) {
                return Err(TreeError::LayoutDiagnostics(
                    incular_core::FlutterError::new(
                        "The paint transform cannot be reliably computed because of RenderFollowerLayer(s)\n\
                     RenderFollowerLayer establishes its paint transform only after the layout phase.\n\
                     Consider replacing the corresponding CompositedTransformFollower with \
                     OverlayPortal::overlay_child_layout_builder if possible.",
                    ),
                ));
            }
            next = node.parent;
        }
        Ok(())
    }

    /// Distinguishes an anchor that can be transformed from one that is
    /// currently painted. An offscreen kept-alive editor still owns its
    /// focus and overlay controller and may return without being remounted.
    fn transient_anchor_in_paint_viewport(
        &self,
        mut render: RenderObjectId,
        bounds: Rect,
        viewport: Rect,
    ) -> bool {
        // A split autocomplete intentionally uses a full-width anchor of
        // zero height. Keep that line visible within the half-open clip
        // without treating a nonempty field that merely touches as visible.
        let horizontal_anchor = bounds.size.height == 0.;
        let clip_anchor = |bounds: Rect, clip: Rect| {
            if horizontal_anchor && bounds.origin.y >= clip.origin.y + clip.size.height {
                return None;
            }
            let visible = bounds.intersection(clip)?;
            (visible.size.width > 0. && (horizontal_anchor || visible.size.height > 0.))
                .then_some(visible)
        };
        let Some(mut visible) = clip_anchor(bounds, viewport) else {
            return false;
        };
        loop {
            let Some(node) = self.renders.get(render.0) else {
                return false;
            };
            if !node.participates_in_paint() {
                return false;
            }
            let clips = match node.object.kind() {
                RenderKind::Scroll { clip_behavior, .. } => {
                    *clip_behavior != incular_config::Clip::None
                }
                RenderKind::SliverViewport { config } => {
                    config.clip_behavior != incular_config::Clip::None
                }
                _ => false,
            };
            if clips {
                let Some(clip) = self
                    .render_world_transform(render)
                    .try_transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, node.size))
                    .and_then(|clip| clip_anchor(visible, clip))
                else {
                    return false;
                };
                visible = clip;
            }
            if let Some(parent) = node.parent {
                render = parent;
            } else {
                return true;
            }
        }
    }

    /// Returns the viewport-local approximate paint clip for a laid-out
    /// sliver child. This is a geometry query, not a painted layer: a
    /// fitting viewport still reports its bounds with clipping enabled.
    /// A detached child, an unclipped viewport, or a sliver expressly kept
    /// in semantics outside both paint and cache has no clip.
    #[must_use]
    pub fn viewport_approximate_paint_clip(
        &self,
        viewport: ElementId,
        child: ElementId,
    ) -> Option<Rect> {
        let entry = self.elements.get(viewport.0)?;
        let render = self.renders.get(entry.render.0)?;
        let incoming = render.constraints?;
        let RenderKind::SliverViewport { config } = render.object.kind() else {
            return None;
        };
        if config.clip_behavior == incular_config::Clip::None {
            return None;
        }
        let slot = entry.children.iter().position(|&id| id == child)?;
        let geometry = config
            .delegate
            .reveal_geometry(*entry.sliver_child_ids().get(slot)?);
        if geometry.outside_paint_and_cache
            && self
                .elements
                .get(child.0)?
                .widget
                .semantic_properties()
                .ensures_sliver_semantics
        {
            return None;
        }
        Some(
            config
                .overlap_paint_clip(incoming, render.size, geometry)
                .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, render.size)),
        )
    }

    #[must_use]
    pub fn parent(&self, id: ElementId) -> Option<ElementId> {
        self.elements.get(id.0).and_then(|e| e.parent)
    }

    /// Returns the exact descriptor configuring a live element.
    #[doc(hidden)]
    #[must_use]
    pub fn element_widget(&self, id: ElementId) -> Option<&Widget> {
        self.elements.get(id.0).map(|element| &element.widget)
    }

    /// Finds the view that owns this element's platform focus. This
    /// routing lookup is independent of inherited-widget visibility.
    #[doc(hidden)]
    pub fn view_containing_focus(&self, id: ElementId) -> Option<crate::ViewController> {
        let mut current = Some(id);
        while let Some(id) = current {
            let element = self.elements.get(id.0)?;
            if let Some(controller) = element.widget.environment_value::<crate::ViewController>() {
                return Some(controller.clone());
            }
            current = element.parent;
        }
        None
    }

    pub(crate) fn viewport_child_containing(
        &self,
        viewport: ElementId,
        mut target: ElementId,
    ) -> Option<ElementId> {
        while let Some(parent) = self.parent(target) {
            if parent == viewport {
                return Some(target);
            }
            target = parent;
        }
        None
    }

    /// The wheel row containing the target, its logical scroll position,
    /// and the local Y origin of that row when centered.
    pub(crate) fn wheel_reveal_geometry(
        &self,
        viewport: ElementId,
        target: ElementId,
    ) -> Option<(ElementId, f32, f32)> {
        let row = self.viewport_child_containing(viewport, target)?;
        let entry = self.elements.get(viewport.0)?;
        let slot = entry.children.iter().position(|&child| child == row)?;
        let wheel = self.renders.get(entry.render.0)?.wheel_state()?;
        let (height, item_height, offset) = if let Some(layout) = &wheel.signed_layout {
            let child = layout.children.get(slot)?;
            (
                layout.size.height,
                child.untransformed_rect.size.height,
                child.layout_offset.y,
            )
        } else {
            let layout = wheel.layout.as_ref()?;
            let child = layout.children.get(slot)?;
            (
                layout.size.height,
                child.untransformed_rect.size.height,
                child.layout_offset.y,
            )
        };
        Some((row, offset, (height - item_height) * 0.5))
    }

    /// The concrete mounted child immediately under a sliver viewport.
    pub(crate) fn viewport_sliver_child(
        &self,
        viewport: ElementId,
        target: ElementId,
    ) -> Option<(ElementId, crate::scrolling::SliverChildId)> {
        let child = self.viewport_child_containing(viewport, target)?;
        let entry = self.elements.get(viewport.0)?;
        let slot = entry
            .children
            .iter()
            .position(|&element| element == child)?;
        Some((child, *entry.sliver_child_ids().get(slot)?))
    }

    /// The unique presented content slot for a top-level persistent header.
    /// Header measurement prototypes and semantics anchors are not reveal
    /// targets. The caller checks that this is a persistent header.
    pub(crate) fn viewport_persistent_header_content(
        &self,
        viewport: ElementId,
        sliver_index: usize,
    ) -> Option<ElementId> {
        let entry = self.elements.get(viewport.0)?;
        let render = self.render_id(viewport)?;
        let RenderKind::SliverViewport { config } = self.render_object_kind(render)? else {
            return None;
        };
        // The top-level scope saturates at the last representable slot.
        // Never direct a request to an ambiguous header in that scope.
        let max_scope = usize::from(u8::MAX) - 1;
        if sliver_index > max_scope
            || (sliver_index == max_scope && config.delegate.sliver_count() > max_scope + 1)
        {
            return None;
        }
        let mut content = entry
            .children
            .iter()
            .copied()
            .zip(entry.sliver_child_ids().iter().copied())
            .filter_map(|(element, id)| {
                (id.scope() == sliver_index && id.0 & u64::from(u32::MAX) == 0).then_some(element)
            });
        let child = content.next()?;
        if content.next().is_some() {
            return None;
        }
        self.element_geometry(child)?;
        Some(child)
    }

    /// The actual before/after padding of a top-level viewport sliver in
    /// its last layout, including a childless or offscreen padding sliver.
    #[must_use]
    pub fn sliver_padding_extents(
        &self,
        viewport: ElementId,
        index: usize,
    ) -> Option<crate::SliverPaddingExtents> {
        let render = self.render_id(viewport)?;
        let RenderKind::SliverViewport { config } = self.render_object_kind(render)? else {
            return None;
        };
        config.delegate.sliver_padding_extents(index)
    }

    /// Looks up geometry from the viewport's last laid-out sliver run
    /// rather than inferring an obstruction from currently painted pixels.
    pub(crate) fn sliver_reveal_geometry(
        &self,
        viewport: ElementId,
        target: ElementId,
    ) -> crate::scrolling::SliverRevealGeometry {
        let Some(RenderKind::SliverViewport { config }) = self
            .render_id(viewport)
            .and_then(|render| self.render_object_kind(render))
        else {
            return crate::scrolling::SliverRevealGeometry::default();
        };
        self.viewport_sliver_child(viewport, target)
            .map_or_else(Default::default, |(_, id)| {
                config.delegate.reveal_geometry(id)
            })
    }

    /// Records why an element is about to rebuild (DevTools builds only).
    #[cfg(feature = "devtools")]
    pub fn note_invalidation(&mut self, id: ElementId, cause: InvalidationCause) {
        if let Some(element) = self.elements.get_mut(id.0) {
            const MAX_CAUSES: usize = 8;
            if element.dev.invalidation_causes.len() == MAX_CAUSES {
                element.dev.invalidation_causes.remove(0);
            }
            element.dev.invalidation_causes.push(cause.clone());
            element.dev.last_cause = Some(cause);
        }
    }

    pub fn mark_build(&mut self, id: ElementId) -> Result<(), TreeError> {
        let element = self
            .elements
            .get_mut(id.0)
            .ok_or(TreeError::MissingElement(id))?;
        self.diagnostics.dirty_requests += 1;
        let was_dirty = element.dirty.contains(DirtyFlags::BUILD);
        element.dirty.insert(DirtyFlags::BUILD);
        if was_dirty {
            self.diagnostics.dirty_queue_deduplicated += 1;
        } else {
            self.diagnostics.dirty_queue_insertions += 1;
        }
        Ok(())
    }
    #[must_use]
    pub fn is_build_dirty(&self, id: ElementId) -> bool {
        self.elements
            .get(id.0)
            .is_some_and(|element| element.dirty.contains(DirtyFlags::BUILD))
    }
    #[must_use]
    pub fn render_id(&self, id: ElementId) -> Option<RenderObjectId> {
        self.elements.get(id.0).map(|e| e.render)
    }
    /// Finds the directly owned render object of an active tree-local
    /// element, including component proxy objects. To forward through
    /// those proxies, use [`Self::find_effective_render_object`].
    /// Parked global elements and unmounted elements are rejected.
    pub fn find_render_object(
        &self,
        element: ElementId,
    ) -> Result<RenderObjectId, ElementRenderLookupError> {
        let render = self
            .render_id(element)
            .ok_or(ElementRenderLookupError::Unmounted { element })?;
        if self.awaiting_global_reattachment(element) {
            return Err(ElementRenderLookupError::AwaitingReattachment { element });
        }
        Ok(render)
    }

    /// Resolves the same effective render object as a mounted build context,
    /// using a tree-local element ID without constructing a context.
    ///
    /// Component builders and parent-data wrappers forward to their one
    /// live child. Layout builders with constraints and explicit views keep
    /// their own render boundary. An active wrapper with no materialized
    /// child returns `Ok(None)`; this query never builds or lays out a child.
    ///
    /// # Errors
    ///
    /// Unmounted elements and parked global-key elements return their
    /// typed lifecycle error rather than resolving a stale render object.
    pub fn find_effective_render_object(
        &self,
        element: ElementId,
    ) -> Result<Option<RenderObjectId>, ElementRenderLookupError> {
        let mut element = element;
        loop {
            let render = self.find_render_object(element)?;
            let mounted = self.elements.get(element.0).expect("resolved live element");
            let forwards = match mounted.widget.kind() {
                WidgetKind::LayoutBuilder {
                    constraint_dependent: false,
                    environment,
                    ..
                } => !environment.as_ref().is_some_and(|scope| {
                    scope.value_type() == std::any::TypeId::of::<crate::ViewController>()
                }),
                WidgetKind::AnimationTicker { .. }
                | WidgetKind::Flexible { .. }
                | WidgetKind::Positioned { .. }
                | WidgetKind::LayoutId { .. } => true,
                _ => false,
            };
            if !forwards {
                return Ok(Some(render));
            }
            let [child] = mounted.children.as_slice() else {
                return Ok(None);
            };
            element = *child;
        }
    }

    /// Reports whether a mounted render object is waiting for layout.
    /// Returns `None` if the render object has already been detached.
    #[must_use]
    pub fn render_needs_layout(&self, id: RenderObjectId) -> Option<bool> {
        self.renders
            .get(id.0)
            .map(|render| render.dirty.contains(DirtyFlags::LAYOUT))
    }

    /// Marks a mounted render object for layout, like Flutter's
    /// `RenderObject.markNeedsLayout`, propagating to its relayout boundary.
    /// Returns `false` without dirtying anything for a detached handle, even
    /// when its arena slot now holds another render object.
    pub fn mark_needs_layout(&mut self, id: RenderObjectId) -> bool {
        if !self.renders.contains(id.0) {
            return false;
        }
        self.mark_render_dirty(id, DirtyFlags::LAYOUT, true);
        true
    }

    /// Reports whether a mounted render object is waiting for paint.
    /// Returns `None` when the render object is no longer mounted.
    #[must_use]
    pub fn render_needs_paint(&self, id: RenderObjectId) -> Option<bool> {
        self.renders
            .get(id.0)
            .map(|render| render.dirty.contains(DirtyFlags::PAINT))
    }

    /// Reports a pending accessibility update in this render subtree.
    /// Returns `None` after its render identity has been detached.
    #[doc(hidden)]
    #[must_use]
    pub fn render_needs_semantics_update(&self, id: RenderObjectId) -> Option<bool> {
        self.renders
            .get(id.0)
            .map(|node| node.subtree_needs_semantics)
    }

    /// Returns the retained render kind for diagnostics and framework tooling.
    #[doc(hidden)]
    #[must_use]
    pub fn render_object_kind(&self, id: RenderObjectId) -> Option<&RenderKind> {
        self.renders.get(id.0).map(|render| render.object.kind())
    }

    /// Flutter's approximate paint clip for an ordinary retained box, in
    /// that box's local coordinates. This is the accessibility projection,
    /// not the precise paint or hit-test shape.
    #[must_use]
    pub fn describe_approximate_paint_clip(&self, id: RenderObjectId) -> Option<Rect> {
        let render = self.renders.get(id.0)?;
        render
            .object
            .layers
            .approximate_box_paint_clip(render.object.kind(), render.size)
    }

    /// Reads the stack-local placement of an actual mounted box. Transparent
    /// wrappers like Positioned and an ordinary Builder do not hide its
    /// parent data. An unrelated descendant or an unlaid-out box returns None.
    #[must_use]
    pub fn stack_parent_data(&self, child: ElementId) -> Option<super::StackParentData> {
        let mut slot = self.render_id(child)?;
        loop {
            let row = self.renders.get(slot.0)?;
            let parent_id = row.parent?;
            let parent = self.renders.get(parent_id.0)?;
            match parent.object.kind() {
                RenderKind::Stack { .. } | RenderKind::IndexedStack { .. } => break,
                RenderKind::Positioned { .. } if parent.children.as_slice() == [slot] => {}
                _ if self.forwards_container_parent_data(parent_id)
                    && parent.children.as_slice() == [slot] => {}
                _ => return None,
            }
            slot = parent_id;
        }
        let row = self.renders.get(slot.0)?;
        row.constraints?;
        let mut source = slot;
        while self.forwards_container_parent_data(source) {
            let [next] = self.renders.get(source.0)?.children.as_slice() else {
                break;
            };
            source = *next;
        }
        Some(super::StackParentData {
            positioning: self.stack_positioning_on(source).unwrap_or_default(),
            offset: row.offset,
        })
    }

    /// Describes all retained IndexedStack children in their logical
    /// order. Only the selected child is shown as an ordinary sparse node;
    /// a null selection marks every child as offstage without unmounting.
    #[must_use]
    pub fn indexed_stack_child_diagnostics(
        &self,
        id: RenderObjectId,
    ) -> Option<Vec<IndexedStackChildDiagnostic>> {
        let retained = self.renders.get(id.0)?;
        let &RenderKind::IndexedStack { index, .. } = retained.object.kind() else {
            return None;
        };
        Some(
            retained
                .children
                .iter()
                .copied()
                .enumerate()
                .map(|(slot, render)| IndexedStackChildDiagnostic {
                    render,
                    name: format!("child {}", slot + 1),
                    style: if index == Some(slot) {
                        IndexedStackChildDebugStyle::Sparse
                    } else {
                        IndexedStackChildDebugStyle::Offstage
                    },
                })
                .collect(),
        )
    }

    /// Returns the cached text layout for a retained text render object.
    #[doc(hidden)]
    #[must_use]
    pub fn text_layout(&self, id: RenderObjectId) -> Option<&TextLayout> {
        self.renders
            .get(id.0)
            .and_then(RenderNode::text_layout)
            .map(Arc::as_ref)
    }
    /// The last measured local size of an element. A mounted but not yet
    /// laid-out element has no measured size, unlike a laid-out zero-size
    /// element. A pending relayout does not erase the previous measurement.
    #[must_use]
    pub fn element_layout_size(&self, id: ElementId) -> Option<Size> {
        let render = self.renders.get(self.render_id(id)?.0)?;
        render.constraints.map(|_| render.size)
    }

    /// Current world-space bounds for a mounted element. Unplaced inline
    /// widgets retain their layout size but do not have a world-space box.
    /// This is useful for platform-neutral tooling and tests.
    #[must_use]
    pub fn element_bounds(&self, id: ElementId) -> Option<Rect> {
        let render = self.render_id(id)?;
        if self.paint_path_has_omitted_inline_child(render) {
            return None;
        }
        let size = self.renders.get(render.0)?.size;
        if self.has_projective_paint_ancestor(render, true) {
            let matrix = self.render_world_paint_matrix_with_wheel_projection(render, true);
            let values = matrix.columns();
            let (width, height) = (f64::from(size.width), f64::from(size.height));
            let weights = [
                values[15],
                values[3] * width + values[15],
                values[7] * height + values[15],
                values[3] * width + values[7] * height + values[15],
            ];
            if weights.iter().any(|&w| !w.is_finite() || w <= 0.) {
                // Unclipped or hidden at the camera horizon has no finite
                // conservative rectangle in view coordinates.
                return None;
            }
            let bounds = matrix.transform_rect(incular_core::Rect64::new(0., 0., width, height));
            let origin = Offset::new(bounds.x0 as f32, bounds.y0 as f32);
            let size = Size::maybe_new(bounds.width() as f32, bounds.height() as f32)?;
            return (origin.x.is_finite() && origin.y.is_finite())
                .then(|| Rect::from_origin_size(origin, size));
        }
        Some(
            self.render_world_transform(render)
                .transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, size)),
        )
    }
    /// On-demand visible geometry for headless pointer finders. This excludes
    /// retained but unpainted children and clips the conservative world-space
    /// box to the viewport and rectangular ancestor clip bounds. Shape edges
    /// and overlapping siblings still use the ordinary pointer hit test.
    #[doc(hidden)]
    pub fn test_visible_bounds(&self, id: ElementId, viewport: Rect) -> Option<Rect> {
        let mut current = self.render_id(id)?;
        self.element_layout_size(id)?;
        let mut bounds = self.element_bounds(id)?.intersection(viewport)?;
        loop {
            let node = self.renders.get(current.0)?;
            if self.parks_hidden_child_paint(current, node.object.kind()) {
                return None;
            }
            if self.view_space_overlay_roots.contains(&current) {
                break;
            }
            let Some(parent) = node.parent else { break };
            let parent_node = self.renders.get(parent.0)?;
            if !super::painting::visible_paint_children(parent_node).contains(&current) {
                return None;
            }
            let clips = match parent_node.object.kind() {
                RenderKind::SliverViewport { .. } => true,
                RenderKind::ClipRect { clip_behavior, .. }
                | RenderKind::ClipRRect { clip_behavior, .. }
                | RenderKind::ClipOval { clip_behavior, .. }
                | RenderKind::ClipPath { clip_behavior, .. }
                | RenderKind::FittedBox { clip_behavior, .. }
                | RenderKind::IndexedStack { clip_behavior, .. } => *clip_behavior != Clip::None,
                _ => false,
            };
            if clips {
                let parent_bounds = self
                    .element_for_render(parent)
                    .and_then(|element| self.element_bounds(element))?;
                bounds = bounds.intersection(parent_bounds)?;
                if let Some(clip) = self.host_rect_paint_clip(parent) {
                    bounds = bounds.intersection(clip)?;
                }
            }
            current = parent;
        }
        (bounds.size.width > 0. && bounds.size.height > 0.).then_some(bounds)
    }

    fn host_rect_paint_clip(&self, id: RenderObjectId) -> Option<Rect> {
        let render = self.renders.get(id.0)?;
        // Default ClipRect already agrees with the ancestor layout bounds.
        // Only a custom rectangular clip adds a tighter paint boundary.
        let RenderKind::ClipRect {
            clip_behavior,
            clipper: Some(_),
        } = render.object.kind()
        else {
            return None;
        };
        if *clip_behavior == Clip::None {
            return None;
        }
        // Placement is synchronized after painting. Use the committed clip
        // rather than invoking the application clipper a second time.
        let (incular_rendering::LayerKind::ClipRect { rect, .. }, _) =
            self.compositor.layer(render.object.layers.clip()?)?
        else {
            return None;
        };
        self.render_world_transform(id)
            .try_transform_rect_bbox(*rect)
    }

    /// Where every mounted [`PlatformViewSurface`](crate::PlatformViewSurface)
    /// with nonempty layout is, in element order, plus explicitly requested
    /// layoutless creations. The visible bounds clip a placed view to its
    /// ancestors; a clipped view still has a valid layout size.
    #[must_use]
    pub fn platform_view_placements(&self) -> Vec<crate::PlatformViewPlacement> {
        let mut placements: Vec<crate::PlatformViewPlacement> =
            Vec::with_capacity(self.tracked.platform_views.len());
        // A PlatformViewLink can surround an actual PlatformViewSurface
        // using the same controller. The surface owns geometry; the link
        // supplies the focus boundary and fills in for custom surfaces.
        let mut indices = (self.tracked.platform_views.len() > 1).then(
            std::collections::HashMap::<incular_platform::PlatformViewId, (usize, bool)>::new,
        );
        for &id in &self.tracked.platform_views {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let Some(marker) = crate::platform_view::platform_view_marker(element.widget.kind())
            else {
                continue;
            };
            // Creation waits for the box's local layout, not its
            // transformed/visible screen area. A clipped view may have
            // a real size before becoming visible.
            let Some(measured) = self.element_layout_size(id) else {
                continue;
            };
            let laid_out = measured.width > 0. && measured.height > 0.;
            if !laid_out && !marker.controller.has_unissued_layoutless_create() {
                continue;
            }
            let Some((transform, _)) = self.element_geometry(id) else {
                continue;
            };
            let bounds =
                transform.transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, measured));
            let initial_layout = laid_out
                .then(|| Rect::from_origin_size(transform.transform_point(Offset::ZERO), measured));
            let mut visible = laid_out.then_some(bounds);
            let mut ancestor = element.parent;
            while let (Some(parent), Some(rect)) = (ancestor, visible) {
                let Some(parent_element) = self.elements.get(parent.0) else {
                    break;
                };
                let render = parent_element.render;
                if self.frozen_snapshots.contains_key(&render) {
                    visible = None;
                    break;
                }
                if let Some(parent_bounds) = self.element_bounds(parent) {
                    visible = rect.intersection(parent_bounds);
                }
                if let Some(remaining) = visible
                    && let Some(paint_clip) = self.host_rect_paint_clip(render)
                {
                    visible = remaining.intersection(paint_clip);
                }
                ancestor = parent_element.parent;
            }
            let mut placement = crate::PlatformViewPlacement {
                controller: marker.controller.clone(),
                focus_node: marker.focus_node.clone(),
                initial_layout,
                bounds,
                visible_bounds: visible
                    .filter(|rect| rect.size.width > 0. && rect.size.height > 0.),
            };
            if let Some(indices) = &mut indices {
                use std::collections::hash_map::Entry;
                match indices.entry(marker.controller.id()) {
                    Entry::Occupied(mut existing) => {
                        let (index, has_presentation) = *existing.get();
                        let prior = &mut placements[index];
                        if marker.presentation && !has_presentation {
                            placement.focus_node = prior.focus_node.take().or(placement.focus_node);
                            *prior = placement;
                            existing.get_mut().1 = true;
                        } else if !marker.presentation || prior.focus_node.is_none() {
                            prior.focus_node = placement.focus_node.or(prior.focus_node.take());
                        }
                        continue;
                    }
                    Entry::Vacant(new) => {
                        new.insert((placements.len(), marker.presentation));
                    }
                }
            }
            placements.push(placement);
        }
        placements
    }
    /// The affine source geometry of a mounted render object, including
    /// its size and scroll offset. A wheel row uses its unprojected slot
    /// here so layout clients can reveal it before the wheel centers it.
    /// Use [Self::element_paint_geometry] for projected paint geometry.
    #[doc(hidden)]
    #[must_use]
    pub fn element_geometry(&self, id: ElementId) -> Option<(CoreTransform, Size)> {
        let render = self.render_id(id)?;
        if self.has_projective_paint_ancestor(render, false) {
            return None;
        }
        let size = self.renders.get(render.0)?.size;
        let world = self
            .resolve_element_transform(id, None)
            .ok()?
            .unwrap_or_else(|| CoreTransform::scale(0.));
        Some((world, size))
    }

    /// The full paint matrix and last measured size, including perspective
    /// and scroll offsets. Returns no geometry until the element is laid out.
    #[must_use]
    pub fn element_paint_geometry(&self, id: ElementId) -> Option<(incular_core::Matrix4, Size)> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        node.constraints.map(|_| {
            (
                self.render_world_paint_matrix_with_wheel_projection(render, true),
                node.size,
            )
        })
    }
    #[must_use]
    #[cfg(feature = "devtools")]
    pub(crate) fn dev_elements(&self) -> &Arena<Element> {
        &self.elements
    }

    /// Exact retained transforms for a live element, exposed only to the
    /// read-only DevTools snapshot adapter. Kurbo remains the geometry
    /// authority; this does not re-run layout or compositor work.
    #[must_use]
    /// Returns the retained flex wrapper represented by a direct child slot.
    /// Like the flex layout pass, look through ordinary composition wrappers,
    /// but never rebuild one merely to answer an inspection.
    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_flex_slot(
        &self,
        mut id: ElementId,
    ) -> Option<(ElementId, u32, incular_config::FlexFit)> {
        loop {
            let element = self.elements.get(id.0)?;
            let render = self.renders.get(element.render.0)?;
            if let RenderKind::Flexible { flex, fit, .. } = render.object.kind() {
                return Some((id, *flex, *fit));
            }
            if !self.forwards_container_parent_data(element.render) {
                return None;
            }
            let [child] = element.children.as_slice() else {
                return None;
            };
            id = *child;
        }
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_flex_parent_data(
        &self,
        id: ElementId,
    ) -> Option<(u32, incular_config::FlexFit)> {
        let visible_parent = |mut current: ElementId| loop {
            let parent = self.elements.get(self.elements.get(current.0)?.parent?.0)?;
            let parent_id = self.element_for_render(parent.render)?;
            if !self.forwards_container_parent_data(parent.render) {
                break Some(parent_id);
            }
            current = parent_id;
        };
        let (wrapper, factor, fit) = self.devtools_flex_slot(id).or_else(|| {
            let parent = visible_parent(id)?;
            self.devtools_flex_slot(parent)
        })?;
        let parent = self.elements.get(visible_parent(wrapper)?.0)?;
        let kind = self.renders.get(parent.render.0)?.object.kind();
        matches!(kind, RenderKind::Flex { .. }).then_some((factor, fit))
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_layout_transforms(
        &self,
        id: ElementId,
    ) -> Option<(CoreTransform, CoreTransform, CoreTransform)> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        Some((
            self.render_placement(render, node),
            self.render_world_transform(render),
            self.content_transform(render)
                .unwrap_or(CoreTransform::IDENTITY),
        ))
    }

    /// Line count from the existing Parley-backed retained result. It is
    /// intentionally an observation only: DevTools never asks the text
    /// engine to shape content for inspection.
    #[must_use]
    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_text_line_count(&self, id: ElementId) -> Option<usize> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        if let Some(layout) = node.field_layout() {
            return Some(incular_text::TextGeometry::line_count(&layout));
        }
        Some(node.text_layout()?.lines.len())
    }

    #[must_use]
    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_is_layer_boundary(&self, id: ElementId) -> bool {
        self.render_id(id)
            .and_then(|render| self.renders.get(render.0))
            .is_some_and(|render| {
                render.object.layers.picture.is_some()
                    || render.object.layers.may_clip()
                    || render.object.layers.opacity().is_some()
                    || render.object.layers.blur().is_some()
                    || render.object.layers.shadow().is_some()
                    || render.object.layers.color_filter().is_some()
                    || render.object.layers.blend().is_some()
            })
    }

    /// Per-viewport variant of [`Self::sliver_viewport_diagnostics`], used by
    /// the selected-node Layout Explorer rather than a global first-match
    /// query. Values are retained by the live sliver viewport.
    #[must_use]
    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_sliver_viewport_diagnostics(
        &self,
        id: ElementId,
    ) -> Option<SliverViewportDiagnostics> {
        self.viewport_diagnostics(id)
    }
    #[cfg(feature = "devtools")]
    pub(crate) fn dev_renders(&self) -> &Arena<RenderNode> {
        &self.renders
    }

    /// Applies a narrowly typed, temporary DevTools property override to a
    /// live retained element and remembers it so a later parent rebuild
    /// re-applies it. Unsupported properties and stale IDs are rejected
    /// without mutating the tree.
    #[cfg(feature = "devtools")]
    pub fn devtools_edit_property(
        &mut self,
        target: DevWidgetId,
        name: &str,
        value: &DebugValue,
    ) -> crate::devtools_edit::DevEdit {
        self.devtools_apply_edit(target, name, value, true)
    }

    /// Restores `original` and forgets the remembered override.
    #[cfg(feature = "devtools")]
    pub fn devtools_revert_property(
        &mut self,
        target: DevWidgetId,
        name: &str,
        original: &DebugValue,
    ) -> crate::devtools_edit::DevEdit {
        if let Some(list) = self.dev_overrides.get_mut(&target) {
            list.retain(|(existing, _)| existing != name);
            if list.is_empty() {
                self.dev_overrides.remove(&target);
            }
        }
        self.devtools_apply_edit(target, name, original, false)
    }

    #[cfg(feature = "devtools")]
    fn devtools_apply_edit(
        &mut self,
        target: DevWidgetId,
        name: &str,
        value: &DebugValue,
        remember: bool,
    ) -> crate::devtools_edit::DevEdit {
        use crate::devtools_edit::{DevEdit, apply_edit};
        let Some(id) = self.devtools_resolve_id(target) else {
            return DevEdit::Rejected;
        };
        let Some(element) = self.elements.get(id.0) else {
            return DevEdit::Rejected;
        };
        let mut candidate = element.widget.clone();
        let Some(changed) = apply_edit(candidate.kind_mut(), name, value) else {
            return DevEdit::Rejected;
        };
        if remember {
            let list = self.dev_overrides.entry(target).or_default();
            match list.iter_mut().find(|(existing, _)| existing == name) {
                Some(entry) => entry.1 = value.clone(),
                None => list.push((name.to_owned(), value.clone())),
            }
        }
        if !changed {
            return DevEdit::Unchanged;
        }
        self.describe_apart(id);
        if matches!(candidate.kind(), WidgetKind::Opacity { .. }) {
            return if self.devtools_apply_opacity(id, candidate) {
                DevEdit::Applied
            } else {
                DevEdit::Rejected
            };
        }
        match self.update_existing_inner(id, &candidate) {
            Ok(_) => DevEdit::Applied,
            Err(_) => DevEdit::Rejected,
        }
    }

    /// Opacity is a compositor property: update the retained layer in place
    /// without a rebuild, layout or repaint.
    #[cfg(feature = "devtools")]
    fn devtools_apply_opacity(&mut self, id: ElementId, candidate: Widget) -> bool {
        let WidgetKind::Opacity { alpha: value, .. } = candidate.kind() else {
            return false;
        };
        let value = value.current();
        let render = {
            let Some(element) = self.elements.get_mut(id.0) else {
                return false;
            };
            element.widget = candidate;
            element.dev.revision = element
                .dev
                .revision
                .checked_add(1)
                .expect("revision exhausted");
            element.dev.composite_reason = Some("DevTools opacity override".into());
            element.render
        };
        {
            let Some(render_node) = self.renders.get_mut(render.0) else {
                return false;
            };
            let RenderKind::Opacity {
                alpha,
                controller: None,
            } = render_node.object.kind_mut()
            else {
                return false;
            };
            *alpha = value;
        }
        self.update_render_opacity(render, value);
        self.diagnostics.compositor_only_updates =
            self.diagnostics.compositor_only_updates.wrapping_add(1);
        true
    }

    /// Re-applies remembered DevTools overrides to an incoming descriptor.
    #[cfg(feature = "devtools")]
    pub(super) fn devtools_overridden_widget(
        &self,
        id: ElementId,
        incoming: &Widget,
    ) -> Option<Widget> {
        if self.dev_overrides.is_empty() {
            return None;
        }
        let list = self
            .dev_overrides
            .get(&crate::devtools::dev_id(self.tree_id(), id))?;
        let mut widget = incoming.clone();
        let mut changed = false;
        for (name, value) in list {
            changed |=
                crate::devtools_edit::apply_edit(widget.kind_mut(), name, value).unwrap_or(false);
        }
        changed.then_some(widget)
    }

    /// Forgets every remembered override without touching the tree.
    #[cfg(feature = "devtools")]
    pub fn devtools_clear_overrides(&mut self) {
        self.dev_overrides.clear();
    }
    #[cfg(feature = "devtools")]
    pub(crate) fn dev_semantic_ids(&self) -> &FastHashMap<ElementId, SemanticNodeId> {
        &self.semantic_ids
    }
    #[cfg(feature = "devtools")]
    pub fn arena_index(&self, id: ElementId) -> u32 {
        id.0.index()
    }
    pub fn element_for_render(&self, render: RenderObjectId) -> Option<ElementId> {
        self.renders.get(render.0)?.element.filter(|element| {
            self.elements
                .get(element.0)
                .is_some_and(|element| element.render == render)
        })
    }
    /// The DevTools ids of the widgets whose retained pictures are
    /// `pictures`, in the same order: `None` for a layer no mounted widget
    /// paints into. One walk of the render tree answers every picture.
    #[cfg(feature = "devtools")]
    pub fn devtools_picture_owners(
        &self,
        pictures: &[incular_rendering::LayerId],
    ) -> Vec<Option<incular_devtools_protocol::DevWidgetId>> {
        picture_owners::collect(
            pictures,
            self.renders.iter().map(|(raw, render)| {
                let layers = &render.object.layers;
                (
                    layers.picture,
                    layers.foreground_picture,
                    RenderObjectId(raw),
                )
            }),
            |render| {
                self.element_for_render(render)
                    .and_then(|element| self.devtools_id_for_element(element))
            },
            || {},
        )
    }
    pub fn release_edit_subscriptions(&mut self) {
        for (_, element) in self.elements.iter_mut() {
            if let Some(editor) = element.existing_editor_state_mut() {
                editor.edit_transform_subscription = None;
                editor.edit_changed_subscription = None;
                editor.spell_check_subscription = None;
            }
        }
    }

    #[must_use]
    pub fn action_for_element(&self, id: ElementId) -> Option<ActionId> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::Button(spec) => Some(spec.action),
            _ => None,
        }
    }
    /// Whether pointer policy or a semantic annotation blocks user actions
    /// in the exposed tree. The semantic flag does not block physical input
    /// or change keyboard focus.
    #[doc(hidden)]
    #[must_use]
    pub fn pointer_actions_blocked(&self, mut id: ElementId) -> bool {
        loop {
            let Some(element) = self.elements.get(id.0) else {
                return true;
            };
            if element.widget.semantic_properties().block_user_actions {
                return true;
            }
            match element.widget.kind() {
                WidgetKind::IgnorePointer { ignoring: true, .. }
                | WidgetKind::AbsorbPointer {
                    absorbing: true, ..
                } => return true,
                WidgetKind::Visibility {
                    visible: false,
                    hidden,
                    ..
                } if !hidden.interactivity => return true,
                _ => {}
            }
            let Some(parent) = element.parent else {
                return false;
            };
            id = parent;
        }
    }
    /// Returns an application-provided semantic action callback, if one was
    /// attached by [`Semantics`](crate::Semantics). The callback is cloned
    /// before the runtime invokes it, so it never runs while the tree is
    /// borrowed mutably.
    #[must_use]
    pub fn semantic_action_callback(
        &self,
        id: ElementId,
        action: SemanticActionKind,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        if self.pointer_actions_blocked(id) {
            return None;
        }
        self.elements.get(id.0).and_then(|element| {
            element
                .widget
                .semantic_properties()
                .callbacks
                .callback(action)
                .or_else(|| self.gesture_semantic_callback(id, element, action))
                .or_else(|| {
                    let gesture = self.focus_gesture_action_target(id, action)?;
                    self.gesture_semantic_callback(gesture, self.elements.get(gesture.0)?, action)
                })
                .or_else(|| self.merged_compatible_action_callback(id, action))
                .or_else(|| self.merged_slider_action_callback(id, action))
        })
    }
    /// Returns the current bound handler for an explicitly bound semantic action.
    #[doc(hidden)]
    #[must_use]
    pub fn semantic_bound_callback(
        &self,
        id: ElementId,
        action: SemanticActionKind,
    ) -> Option<Rc<dyn Fn(incular_semantics::SemanticAction) + 'static>> {
        if !action.is_accessibility_focus_notification() && self.pointer_actions_blocked(id) {
            return None;
        }
        self.elements
            .get(id.0)?
            .widget
            .semantic_properties()
            .callbacks
            .bound_callback(action)
            .or_else(|| self.merged_bound_action_callback(id, action))
    }

    #[must_use]
    pub fn action_ids(&self) -> HashSet<ActionId> {
        let mut active = HashSet::new();
        self.collect_action_ids(&mut active);
        active
    }

    /// Replaces the contents of an existing set with current bound action IDs.
    #[doc(hidden)]
    pub fn collect_action_ids<S: std::hash::BuildHasher>(&self, active: &mut HashSet<ActionId, S>) {
        active.clear();
        // A local rebuild may prune callbacks without changing any other
        // subtree. Only action owners participate, not every mounted element.
        for id in &self.tracked.action_owners {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            if let WidgetKind::Button(spec) = element.widget.kind() {
                for action in [spec.action, spec.hover_action, spec.exit_action] {
                    if action.0 != 0 {
                        active.insert(action);
                    }
                }
            }
        }
    }
    #[must_use]
    pub fn hover_actions_for_element(&self, id: ElementId) -> (Option<ActionId>, Option<ActionId>) {
        match &self.elements.get(id.0).map(|element| element.widget.kind()) {
            Some(WidgetKind::Button(spec)) => (
                (spec.hover_action.0 != 0).then_some(spec.hover_action),
                (spec.exit_action.0 != 0).then_some(spec.exit_action),
            ),
            _ => (None, None),
        }
    }
}
