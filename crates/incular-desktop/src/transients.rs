//! Native transient presentation hosts for the shared desktop event loop.

use crate::DesktopPlatformServices;
use crate::content_protection::ContentProtection;
use crate::input::WindowInputState;
use crate::pointer::{NativeCursorCoordinator, PointerDeviceRegistry};
use crate::transient_input::offset_transient_platform_event;
use crate::window_host::NativeWindowState;
use incular_config::{TransientPresentation, TransientRole};
use incular_core::{Color, Offset};
use incular_platform::{
    NativeWindowSystem, PhysicalSize, PlatformEvent, TransparencyMode,
    WindowEvent as IncularWindowEvent, WindowId as IncularWindowId, WindowMetrics,
};
use incular_rendering::DisplayList;
use incular_runtime::{
    Application, ResolvedTransientPresentation, TransientFallbackReason,
    TransientPresentationResolution,
};
use incular_wgpu::{RendererError, SharedGpuContext, WgpuRenderer};
use incular_widgets::{TransientSurfaceId, TransientSurfaceSnapshot};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use winit::{
    dpi::PhysicalPosition,
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{Window, WindowAttributes, WindowId as NativeWindowId},
};

pub(crate) struct TransientContext<'a> {
    pub(crate) event_proxy: &'a winit::event_loop::EventLoopProxy<crate::RuntimeWakeEvent>,
    pub(crate) application: &'a mut Application,
    pub(crate) windows: &'a mut HashMap<NativeWindowId, NativeWindowState>,
    pub(crate) native_ids: &'a HashMap<IncularWindowId, NativeWindowId>,
    pub(crate) transient_windows: &'a mut HashMap<NativeWindowId, NativeTransientState>,
    pub(crate) transient_native_ids: &'a mut HashMap<TransientHostKey, NativeWindowId>,
    pub(crate) transient_native_rejections:
        &'a mut HashMap<TransientHostKey, TransientNativeRejection>,
    pub(crate) shared_gpu: &'a Option<SharedGpuContext>,
    pub(crate) pointer_devices: &'a mut PointerDeviceRegistry,
    pub(crate) platform_services: &'a dyn DesktopPlatformServices,
    pub(crate) window_system: Option<NativeWindowSystem>,
    pub(crate) pending_native_destructions: &'a mut HashSet<NativeWindowId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct TransientHostKey {
    pub(super) owner: IncularWindowId,
    pub(super) transient: TransientSurfaceId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TransientNativeRejection {
    pub(super) role: TransientRole,
    pub(super) reason: TransientFallbackReason,
}

pub(super) struct NativeTransientState {
    key: TransientHostKey,
    snapshot: TransientSurfaceSnapshot,
    pub(super) renderer: WgpuRenderer,
    retry: incular_host::PresentationRetry,
    metrics: WindowMetrics,
    input: WindowInputState,
    native_cursor: NativeCursorCoordinator,
    display_list: DisplayList,
    requires_opaque_surface_base: bool,
    native_rect: incular_core::Rect,
    requested_position: Option<PhysicalPosition<i32>>,
    visible: bool,
    occluded: bool,
    pub(crate) protection: ContentProtection,
    /// The renderer also owns this window through its surface target. Keeping
    /// the host reference last preserves renderer-before-window teardown.
    window: Arc<Window>,
}

impl NativeTransientState {
    /// Advances this transient's retry scheduling exactly like a normal
    /// window's: returns whether the host must request a redraw now plus
    /// the wake deadline to contribute, if any. Transients always poll as
    /// runnable — their first render is what shows them.
    pub(super) fn poll_retry(
        &mut self,
        now: incular_core::time::Instant,
    ) -> (bool, Option<incular_core::time::Instant>) {
        self.retry.poll(now, true)
    }

    pub(crate) const fn owner(&self) -> IncularWindowId {
        self.key.owner
    }

    /// Dispatches an owed paced retry redraw.
    pub(super) fn request_retry_redraw(&self) {
        self.window.request_redraw();
    }
}

impl TransientContext<'_> {
    fn track_native_window_drop(&mut self, native_id: NativeWindowId) {
        if self.window_system.is_some_and(|system| {
            self.platform_services
                .wait_for_destroyed_event_after_window_drop(system)
        }) {
            self.pending_native_destructions.insert(native_id);
        }
    }
    fn note_window_input(&mut self, native_id: NativeWindowId, kind: crate::input::InputKind) {
        crate::host_environment::note_input(self.application, self.windows, native_id, kind);
    }

    fn transient_owner_native_id(&self, native_id: NativeWindowId) -> Option<NativeWindowId> {
        let owner = self.transient_windows.get(&native_id)?.key.owner;
        self.native_ids.get(&owner).copied()
    }

    pub(super) fn publish_native_transient_bounds(&mut self, owner: IncularWindowId) {
        let bounds = self.native_transient_available_rect(owner);
        let _ = self.application.set_native_transient_bounds(owner, bounds);
        if let Some(state) = self
            .native_ids
            .get(&owner)
            .and_then(|native_id| self.windows.get_mut(native_id))
        {
            state.transient_bounds_published = true;
        }
    }

    fn native_transient_available_rect(
        &self,
        owner: IncularWindowId,
    ) -> Option<incular_core::Rect> {
        self.window_system?;
        let capabilities = self.application.window_capabilities(owner)?;
        if !capabilities.transients.native_surface.is_supported() {
            return None;
        }
        let native_id = self.native_ids.get(&owner)?;
        let parent = self.windows.get(native_id)?;
        let scale = parent.surface.metrics().scale_factor;
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let monitor = parent.window.current_monitor()?;
        let monitor_position = monitor.position();
        let monitor_size = monitor.size();
        let physical = self
            .platform_services
            .work_area(&monitor)
            .unwrap_or_else(|| {
                incular_platform::PhysicalScreenRect::new(
                    monitor_position.x,
                    monitor_position.y,
                    monitor_size.width,
                    monitor_size.height,
                )
            });
        let parent_origin = parent.window.inner_position().ok()?;
        Some(incular_core::Rect::from_origin_size(
            Offset::new(
                ((f64::from(physical.origin.x) - f64::from(parent_origin.x)) / scale) as f32,
                ((f64::from(physical.origin.y) - f64::from(parent_origin.y)) / scale) as f32,
            ),
            incular_core::Size::new(
                (f64::from(physical.size.width) / scale) as f32,
                (f64::from(physical.size.height) / scale) as f32,
            ),
        ))
    }

    fn native_transient_rect(
        &self,
        owner: IncularWindowId,
        snapshot: TransientSurfaceSnapshot,
    ) -> Option<incular_core::Rect> {
        let available_rect = self.native_transient_available_rect(owner)?;
        Some(
            incular_widgets::place_transient(incular_widgets::TransientPlacementInput {
                anchor_rect: snapshot.anchor_rect,
                desired_size: snapshot.desired_size,
                available_rect,
                role: snapshot.role,
                text_direction: snapshot.text_direction,
                placement: snapshot.placement,
            })
            .rect,
        )
    }

    pub(super) fn synchronize_transient_hosts(
        &mut self,
        target: &ActiveEventLoop,
        owner: IncularWindowId,
        snapshots: &[TransientSurfaceSnapshot],
    ) -> HashSet<incular_rendering::SurfacePartitionId> {
        let capabilities = self
            .application
            .window_capabilities(owner)
            .unwrap_or_default();
        // Transient counts per owner are small, so scanning the snapshot slice
        // beats building a map on every painted frame.
        let wanted = |snapshot: &TransientSurfaceSnapshot| {
            snapshot.presentation == TransientPresentation::Auto
                && capabilities.transients.native_surface.is_supported()
                && capabilities
                    .transients
                    .support(snapshot.role)
                    .is_supported()
                && valid_transient_size(snapshot.desired_size)
        };

        self.transient_native_rejections.retain(|key, rejection| {
            key.owner != owner
                || snapshots.iter().any(|snapshot| {
                    snapshot.id == key.transient
                        && wanted(snapshot)
                        && snapshot.role == rejection.role
                })
        });

        let stale = self
            .transient_native_ids
            .keys()
            .copied()
            .filter(|key| {
                key.owner == owner
                    && !snapshots
                        .iter()
                        .any(|snapshot| snapshot.id == key.transient && wanted(snapshot))
            })
            .collect::<Vec<_>>();
        for key in stale {
            self.destroy_transient_host(key);
        }

        for snapshot in snapshots
            .iter()
            .copied()
            .filter(|snapshot| wanted(snapshot))
        {
            let key = TransientHostKey {
                owner,
                transient: snapshot.id,
            };
            if self
                .transient_native_rejections
                .get(&key)
                .is_some_and(|rejection| rejection.role == snapshot.role)
            {
                continue;
            }
            let recreate = self
                .transient_native_ids
                .get(&key)
                .and_then(|native_id| self.transient_windows.get(native_id))
                .is_some_and(|state| state.snapshot.role != snapshot.role);
            if recreate {
                self.destroy_transient_host(key);
            }
            if self.transient_native_ids.contains_key(&key) {
                self.update_transient_host_geometry(key, snapshot);
            } else if !self.create_transient_host(target, key, snapshot) {
                self.transient_native_rejections.insert(
                    key,
                    TransientNativeRejection {
                        role: snapshot.role,
                        reason: TransientFallbackReason::NativeHostUnavailable,
                    },
                );
            }
        }

        snapshots
            .iter()
            .copied()
            .filter(|snapshot| wanted(snapshot))
            .filter_map(|snapshot| {
                let key = TransientHostKey {
                    owner,
                    transient: snapshot.id,
                };
                self.transient_native_ids
                    .contains_key(&key)
                    .then(|| snapshot.id.surface_partition())
            })
            .collect()
    }

    pub(super) fn publish_transient_presentations(
        &mut self,
        owner: IncularWindowId,
        snapshots: &[TransientSurfaceSnapshot],
    ) {
        let capabilities = self
            .application
            .window_capabilities(owner)
            .unwrap_or_default();
        let presentations = snapshots
            .iter()
            .copied()
            .map(|snapshot| {
                let key = TransientHostKey {
                    owner,
                    transient: snapshot.id,
                };
                if snapshot.presentation == TransientPresentation::Overlay {
                    return TransientPresentationResolution {
                        id: snapshot.id,
                        role: snapshot.role,
                        requested: snapshot.presentation,
                        resolved: ResolvedTransientPresentation::Overlay,
                        fallback_reason: Some(TransientFallbackReason::RequestedOverlay),
                    };
                }
                if self.transient_native_ids.contains_key(&key) {
                    return TransientPresentationResolution {
                        id: snapshot.id,
                        role: snapshot.role,
                        requested: snapshot.presentation,
                        resolved: ResolvedTransientPresentation::Native,
                        fallback_reason: None,
                    };
                }
                let fallback_reason = self
                    .transient_native_rejections
                    .get(&key)
                    .filter(|rejection| rejection.role == snapshot.role)
                    .map_or_else(
                        || {
                            if !capabilities.transients.native_surface.is_supported()
                                || !capabilities
                                    .transients
                                    .support(snapshot.role)
                                    .is_supported()
                            {
                                TransientFallbackReason::NativeUnsupported
                            } else {
                                TransientFallbackReason::NativeHostUnavailable
                            }
                        },
                        |rejection| rejection.reason,
                    );
                TransientPresentationResolution {
                    id: snapshot.id,
                    role: snapshot.role,
                    requested: snapshot.presentation,
                    resolved: ResolvedTransientPresentation::Overlay,
                    fallback_reason: Some(fallback_reason),
                }
            })
            .collect();
        let _ = self
            .application
            .set_transient_presentations(owner, presentations);
    }

    pub(super) fn create_transient_host(
        &mut self,
        target: &ActiveEventLoop,
        key: TransientHostKey,
        snapshot: TransientSurfaceSnapshot,
    ) -> bool {
        let Some(system) = self.window_system else {
            return false;
        };
        // Pages have no native popup surfaces, and creating a renderer would
        // have to block the page thread. Capabilities already route these
        // transients to the in-window overlay.
        if system == NativeWindowSystem::Web {
            return false;
        }
        let Some(parent_native_id) = self.native_ids.get(&key.owner).copied() else {
            return false;
        };
        let Some(native_rect) = self.native_transient_rect(key.owner, snapshot) else {
            return false;
        };
        let Some((position, attributes)) = self.windows.get(&parent_native_id).and_then(|parent| {
            let position = transient_screen_position(
                &parent.window,
                parent.surface.metrics(),
                native_rect.origin,
            )?;
            let base = WindowAttributes::default()
                .with_title("")
                .with_inner_size(winit::dpi::LogicalSize::new(
                    f64::from(native_rect.size.width),
                    f64::from(native_rect.size.height),
                ))
                .with_position(position)
                .with_resizable(false)
                .with_decorations(false)
                .with_visible(false)
                .with_transparent(true)
                .with_active(false);
            Some((
                position,
                self.platform_services.configure_transient_attributes(
                    system,
                    &parent.window,
                    snapshot.role,
                    base,
                ),
            ))
        }) else {
            return false;
        };

        let window = match target.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular transient window error: {error}"),
                );
                return false;
            }
        };
        let native_id = window.id();
        let metrics = WindowMetrics::new(
            PhysicalSize::new(window.inner_size().width, window.inner_size().height),
            window.scale_factor(),
        );
        let Some(shared) = self.shared_gpu.clone() else {
            self.track_native_window_drop(native_id);
            return false;
        };
        let surface_target = incular_wgpu::WindowSurfaceTarget::new(window.clone());
        let transparent_renderer = pollster::block_on(shared.create_renderer(
            surface_target.clone(),
            metrics.physical_size,
            TransparencyMode::Transparent,
            Color::TRANSPARENT,
        ));
        let (renderer, requires_opaque_surface_base) = match transparent_renderer {
            Ok(renderer) => (renderer, false),
            Err(RendererError::SurfaceAlpha(_)) => match pollster::block_on(shared.create_renderer(
                surface_target.clone(),
                metrics.physical_size,
                TransparencyMode::Opaque,
                Color::TRANSPARENT,
            )) {
                Ok(renderer) => (renderer, true),
                Err(error) => {
                    incular_core::FlutterError::report_unhandled(
                        "incular-desktop",
                        format!("Incular transient renderer initialization failed: {error}"),
                    );
                    self.track_native_window_drop(native_id);
                    return false;
                }
            },
            Err(error) => {
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular transient renderer initialization failed: {error}"),
                );
                self.track_native_window_drop(native_id);
                return false;
            }
        };
        let Some(parent) = self.windows.get(&parent_native_id) else {
            self.track_native_window_drop(native_id);
            return false;
        };
        let mut protection =
            ContentProtection::new(self.platform_services.content_sensitivity_backend(&window));
        let of_owner = parent.protection.applied();
        if of_owner != protection.applied()
            && let Err(error) = protection.settle(of_owner)
        {
            // Inside the window it stays hidden.
            incular_core::console_error!("Incular transient protection failed: {error}");
            self.track_native_window_drop(native_id);
            return false;
        }
        if let Err(error) =
            self.platform_services
                .attach_transient(system, &parent.window, &window, snapshot.role)
        {
            incular_core::FlutterError::report_unhandled(
                "incular-desktop",
                format!("Incular transient attachment failed: {error}"),
            );
            self.track_native_window_drop(native_id);
            return false;
        }

        self.platform_services.align_resizes(&window, None);
        let _ = self.platform_services.register_native_pen_window(&window);
        let _ = self.platform_services.install_native_trackpad(
            &window,
            crate::native_trackpad_sink(self.event_proxy, native_id, key.owner),
        );
        self.transient_native_ids.insert(key, native_id);
        self.transient_windows.insert(
            native_id,
            NativeTransientState {
                key,
                snapshot,
                window,
                renderer,
                retry: incular_host::PresentationRetry::new(),
                metrics,
                input: WindowInputState::default(),
                native_cursor: NativeCursorCoordinator::default(),
                display_list: DisplayList::new(),
                requires_opaque_surface_base,
                native_rect,
                requested_position: Some(position),
                visible: false,
                occluded: false,
                protection,
            },
        );
        true
    }

    pub(super) fn update_transient_host_geometry(
        &mut self,
        key: TransientHostKey,
        snapshot: TransientSurfaceSnapshot,
    ) {
        let Some(native_id) = self.transient_native_ids.get(&key).copied() else {
            return;
        };
        let Some(parent_native_id) = self.native_ids.get(&key.owner).copied() else {
            return;
        };
        let Some(native_rect) = self.native_transient_rect(key.owner, snapshot) else {
            return;
        };
        let position = self.windows.get(&parent_native_id).and_then(|parent| {
            transient_screen_position(&parent.window, parent.surface.metrics(), native_rect.origin)
        });
        let Some(state) = self.transient_windows.get_mut(&native_id) else {
            return;
        };
        let old_size = state.native_rect.size;
        if old_size != native_rect.size
            && let Some(size) = state
                .window
                .request_inner_size(winit::dpi::LogicalSize::new(
                    f64::from(native_rect.size.width),
                    f64::from(native_rect.size.height),
                ))
        {
            let physical = PhysicalSize::new(size.width, size.height);
            state.metrics = WindowMetrics::new(physical, state.window.scale_factor());
            state.renderer.resize(physical);
        }
        if position != state.requested_position {
            if let Some(position) = position {
                state.window.set_outer_position(position);
            }
            state.requested_position = position;
        }
        state.native_rect = native_rect;
        state.snapshot = snapshot;
    }

    pub(super) fn reposition_transient_hosts(&mut self, owner: IncularWindowId) {
        let snapshots = self
            .transient_native_ids
            .keys()
            .copied()
            .filter(|key| key.owner == owner)
            .filter_map(|key| {
                let native_id = self.transient_native_ids.get(&key)?;
                let snapshot = self.transient_windows.get(native_id)?.snapshot;
                Some((key, snapshot))
            })
            .collect::<Vec<_>>();
        for (key, snapshot) in snapshots {
            self.update_transient_host_geometry(key, snapshot);
        }
    }

    pub(super) fn destroy_transient_host(&mut self, key: TransientHostKey) {
        let Some(native_id) = self.transient_native_ids.remove(&key) else {
            return;
        };
        let Some(state) = self.transient_windows.remove(&native_id) else {
            return;
        };
        self.platform_services
            .unregister_native_pen_window(&state.window);
        self.platform_services
            .uninstall_native_trackpad(&state.window);
        if let (Some(system), Some(parent_native_id)) =
            (self.window_system, self.native_ids.get(&key.owner).copied())
            && let Some(parent) = self.windows.get(&parent_native_id)
        {
            self.platform_services.detach_transient(
                system,
                &parent.window,
                &state.window,
                state.snapshot.role,
            );
        }
        self.track_native_window_drop(native_id);
    }

    pub(super) fn destroy_transient_hosts_for_owner(&mut self, owner: IncularWindowId) {
        let keys = self
            .transient_native_ids
            .keys()
            .copied()
            .filter(|key| key.owner == owner)
            .collect::<Vec<_>>();
        for key in keys {
            self.destroy_transient_host(key);
        }
        self.transient_native_rejections
            .retain(|key, _| key.owner != owner);
    }

    pub(super) fn render_transient_partition(
        &mut self,
        key: TransientHostKey,
        list: &DisplayList,
    ) -> Result<bool, TransientFallbackReason> {
        let Some(system) = self.window_system else {
            return Err(TransientFallbackReason::NativeHostUnavailable);
        };
        let Some(native_id) = self.transient_native_ids.get(&key).copied() else {
            return Err(TransientFallbackReason::NativeHostUnavailable);
        };
        let Some(state) = self.transient_windows.get_mut(&native_id) else {
            return Err(TransientFallbackReason::NativeHostUnavailable);
        };
        // The partition keeps its scene coordinates; the window shows the
        // scene from the popup's corner on.
        // An unchanged popup is not drawn again with its owner.
        state.display_list = list.clone().published_after(&state.display_list);
        state
            .renderer
            .set_scene_origin(state.snapshot.content_offset());
        if state.requires_opaque_surface_base
            && !state
                .display_list
                .begins_with_opaque_surface_rect(state.snapshot.content_rect)
        {
            incular_core::console_error!(
                "Incular transient requires compositor alpha but this GPU surface is opaque; falling back to in-view overlay"
            );
            return Err(TransientFallbackReason::SurfaceTransparencyRequired);
        }
        if state.snapshot.content_rect != state.native_rect {
            // Native negotiation succeeded, but the retained tree is still at
            // its viewport-safe overlay placement. Keep the host hidden and
            // the parent partition attached for this frame; publishing Native
            // below requests the canonical work-area placement frame.
            return Ok(false);
        }
        // The owner frame and possibly more partitions are waiting on
        // this inline draw. Never grant each partition a fresh frame budget.
        let presented = match state.renderer.render_with_budget(
            &state.display_list,
            state.metrics.scale_factor,
            incular_wgpu::PrefetchBudget::until(incular_core::time::Instant::now()),
        ) {
            Ok(outcome) => {
                // Same pacing as normal windows: skips arm the transient's
                // own deadline instead of requesting an immediate redraw.
                state
                    .retry
                    .note_outcome(&outcome, incular_core::time::Instant::now());
                outcome.presented()
            }
            Err(RendererError::OutOfMemory) => {
                incular_core::console_error!(
                    "Incular transient renderer stopped: out of GPU memory"
                );
                return Err(TransientFallbackReason::NativeHostUnavailable);
            }
            Err(error) => {
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular transient renderer error: {error}"),
                );
                return Err(TransientFallbackReason::NativeHostUnavailable);
            }
        };
        if presented && !state.visible {
            if let Err(error) =
                self.platform_services
                    .show_transient(system, &state.window, state.snapshot.role)
            {
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular transient show failed: {error}"),
                );
                return Err(TransientFallbackReason::NativeHostUnavailable);
            }
            state.visible = true;
        }
        Ok(true)
    }

    fn redraw_transient_host(&mut self, native_id: NativeWindowId) -> bool {
        let mut presented = false;
        let Some(system) = self.window_system else {
            return false;
        };
        let mut failed = None;
        {
            let Some(state) = self.transient_windows.get_mut(&native_id) else {
                return false;
            };
            if state.snapshot.content_rect != state.native_rect {
                return false;
            }
            if !state.retry.attempt_due(incular_core::time::Instant::now()) {
                // Same pacing as normal windows: backoff and dormancy gate
                // every redraw path, with the armed deadline re-firing.
                return false;
            }
            if state.requires_opaque_surface_base
                && !state
                    .display_list
                    .begins_with_opaque_surface_rect(state.snapshot.content_rect)
            {
                failed = Some((
                    state.key,
                    state.snapshot.role,
                    TransientFallbackReason::SurfaceTransparencyRequired,
                ));
            } else {
                match state
                    .renderer
                    .render(&state.display_list, state.metrics.scale_factor)
                {
                    Ok(outcome) => {
                        presented = matches!(outcome, incular_wgpu::FrameOutcome::Presented(_));
                        state
                            .retry
                            .note_outcome(&outcome, incular_core::time::Instant::now());
                        if outcome.presented() && !state.visible {
                            match self.platform_services.show_transient(
                                system,
                                &state.window,
                                state.snapshot.role,
                            ) {
                                Ok(()) => state.visible = true,
                                Err(error) => {
                                    incular_core::FlutterError::report_unhandled(
                                        "incular-desktop",
                                        format!("Incular transient show failed: {error}"),
                                    );
                                    failed = Some((
                                        state.key,
                                        state.snapshot.role,
                                        TransientFallbackReason::NativeHostUnavailable,
                                    ));
                                }
                            }
                        }
                    }
                    Err(RendererError::OutOfMemory) => {
                        incular_core::console_error!(
                            "Incular transient renderer stopped: out of GPU memory"
                        );
                        failed = Some((
                            state.key,
                            state.snapshot.role,
                            TransientFallbackReason::NativeHostUnavailable,
                        ));
                    }
                    Err(error) => {
                        incular_core::FlutterError::report_unhandled(
                            "incular-desktop",
                            format!("Incular transient renderer error: {error}"),
                        );
                        failed = Some((
                            state.key,
                            state.snapshot.role,
                            TransientFallbackReason::NativeHostUnavailable,
                        ));
                    }
                }
            }
        }
        if let Some((key, role, reason)) = failed {
            self.destroy_transient_host(key);
            self.transient_native_rejections
                .insert(key, TransientNativeRejection { role, reason });
            let snapshots = self.application.transient_surfaces(key.owner);
            self.publish_transient_presentations(key.owner, &snapshots);
            if let Some(parent_native_id) = self.native_ids.get(&key.owner).copied()
                && let Some(parent) = self.windows.get(&parent_native_id)
            {
                parent.window.request_redraw();
                self.application.note_frame_requested(key.owner);
            }
        }
        presented
    }

    pub(super) fn route_transient_platform_event(
        &mut self,
        native_id: NativeWindowId,
        event: PlatformEvent,
    ) {
        let Some(state) = self.transient_windows.get(&native_id) else {
            return;
        };
        let owner = state.key.owner;
        let offset = state.snapshot.content_offset();
        self.application
            .handle_window_event(IncularWindowEvent::platform(
                owner,
                offset_transient_platform_event(event, offset),
            ));
    }

    pub(super) fn handle_transient_trackpad(
        &mut self,
        native: NativeWindowId,
        owner: IncularWindowId,
        input: crate::NativeTrackpadInput,
    ) {
        let Some(state) = self
            .transient_windows
            .get(&native)
            .filter(|state| state.key.owner == owner)
        else {
            return;
        };
        match input {
            crate::NativeTrackpadInput::Motion { event, valid }
                if valid.load(std::sync::atomic::Ordering::Acquire) =>
            {
                if let Some(parent) = self.transient_owner_native_id(native) {
                    self.note_window_input(parent, crate::InputKind::Trackpad);
                }
                self.route_transient_platform_event(
                    native,
                    PlatformEvent::Input(incular_core::InputEvent::PointerPanZoom(event)),
                );
            }
            crate::NativeTrackpadInput::StopInertia(position) => {
                self.application.cancel_window_scroll_inertia(
                    owner,
                    position + state.snapshot.content_offset(),
                );
            }
            _ => {}
        }
    }

    pub(super) fn sync_transient_cursor(&mut self, native_id: NativeWindowId) {
        let Some(owner) = self
            .transient_windows
            .get(&native_id)
            .map(|state| state.key.owner)
        else {
            return;
        };
        let Some(cursor) = self.application.window_mouse_cursor(owner) else {
            return;
        };
        let Some(state) = self.transient_windows.get_mut(&native_id) else {
            return;
        };
        crate::show_cursor(&mut state.native_cursor, cursor, &state.window);
    }

    pub(super) fn cancel_transient_mouse_pointer(&mut self, native_id: NativeWindowId) {
        let Some(state) = self.transient_windows.get_mut(&native_id) else {
            return;
        };
        self.platform_services
            .reset_native_pen_window(&state.window);
        let pen_events = state.input.pens.cancel(state.metrics);
        let events = state.input.cancel(state.metrics);
        for event in pen_events.into_iter().chain(events.into_iter().flatten()) {
            self.route_transient_platform_event(native_id, event);
        }
        self.sync_transient_cursor(native_id);
    }

    pub(super) fn handle_native_pen(
        &mut self,
        native_id: NativeWindowId,
        event: crate::NativePenEvent,
    ) {
        let Some(state) = self.transient_windows.get_mut(&native_id) else {
            return;
        };
        let events = state
            .input
            .pens
            .translate(event, state.metrics, self.pointer_devices);
        if events.iter().all(Option::is_none) {
            return;
        }
        if let Some(parent) = self.transient_owner_native_id(native_id) {
            self.note_window_input(parent, crate::input::InputKind::Stylus);
        }
        for event in events.into_iter().flatten() {
            self.route_transient_platform_event(native_id, event);
        }
        self.sync_transient_cursor(native_id);
    }

    fn handle_transient_input(&mut self, native_id: NativeWindowId, event: &WindowEvent) {
        let native = if let WindowEvent::Touch(touch) = event {
            self.platform_services.take_native_pointer_sample(touch.id)
        } else {
            None
        };
        let state = self
            .transient_windows
            .get_mut(&native_id)
            .expect("known transient window");
        let owner = state.key.owner;
        let Some(input) = state
            .input
            .translate(event, state.metrics, self.pointer_devices, native)
        else {
            return;
        };
        if let Some(parent) = self.transient_owner_native_id(native_id) {
            self.note_window_input(parent, input.kind);
        }
        for event in input.events.into_iter().flatten() {
            if crate::input::is_text_of_handled_key(self.application, owner, &event) {
                continue;
            }
            self.route_transient_platform_event(native_id, event);
        }
        self.sync_transient_cursor(native_id);
    }

    fn resize_transient(&mut self, native_id: NativeWindowId, physical: PhysicalSize, scale: f64) {
        let Some(state) = self.transient_windows.get_mut(&native_id) else {
            return;
        };
        let deadline = crate::resize::resize_deadline(
            self.window_system,
            state.metrics.physical_size,
            physical,
            state.visible,
            state.occluded,
            || {
                self.shared_gpu
                    .as_ref()
                    .is_some_and(|shared| !shared.gpu().is_lost())
            },
            || state.window.is_minimized().unwrap_or(false),
        );
        state.metrics = WindowMetrics::new(physical, scale);
        if state.renderer.physical_size() != physical {
            state.renderer.resize(physical);
        }
        if let Some(deadline) = deadline {
            // The popup owns an inline renderer and a partition already
            // laid out by its parent. Reuse it without entering the owner.
            if self.redraw_transient_host(native_id) {
                self.platform_services.flush_resize(deadline);
            }
        } else if !physical.is_zero() {
            state.window.request_redraw();
        }
    }

    pub(super) fn handle_transient_window_event(
        &mut self,
        native_id: NativeWindowId,
        event: &WindowEvent,
    ) -> bool {
        if !self.transient_windows.contains_key(&native_id) {
            return false;
        }
        match event {
            WindowEvent::Resized(size) => {
                let scale = self.transient_windows[&native_id].metrics.scale_factor;
                self.resize_transient(native_id, PhysicalSize::new(size.width, size.height), scale);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let size = self.transient_windows[&native_id].window.inner_size();
                self.resize_transient(
                    native_id,
                    PhysicalSize::new(size.width, size.height),
                    *scale_factor,
                );
            }
            WindowEvent::Occluded(occluded) => {
                if let Some(state) = self.transient_windows.get_mut(&native_id) {
                    state.occluded = *occluded;
                }
            }
            WindowEvent::Moved(position) => {
                if let Some(state) = self.transient_windows.get_mut(&native_id) {
                    state.requested_position = Some(*position);
                }
            }
            WindowEvent::Focused(false) => self.cancel_transient_mouse_pointer(native_id),
            WindowEvent::RedrawRequested => {
                self.redraw_transient_host(native_id);
            }
            WindowEvent::CloseRequested | WindowEvent::Focused(true) => {}
            _ => self.handle_transient_input(native_id, event),
        }
        true
    }
}

fn valid_transient_size(size: incular_core::Size) -> bool {
    size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0
}

fn transient_screen_position(
    parent: &Window,
    metrics: WindowMetrics,
    offset: Offset,
) -> Option<PhysicalPosition<i32>> {
    let origin = parent.inner_position().ok()?;
    let scale = metrics.scale_factor;
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    if !offset.x.is_finite() || !offset.y.is_finite() {
        return None;
    }
    let x = f64::from(origin.x) + f64::from(offset.x) * scale;
    let y = f64::from(origin.y) + f64::from(offset.y) * scale;
    if !x.is_finite()
        || !y.is_finite()
        || x < f64::from(i32::MIN)
        || x > f64::from(i32::MAX)
        || y < f64::from(i32::MIN)
        || y > f64::from(i32::MAX)
    {
        return None;
    }
    Some(PhysicalPosition::new(x.round() as i32, y.round() as i32))
}
