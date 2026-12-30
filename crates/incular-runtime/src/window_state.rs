use crate::TransientPresentationResolution;
use crate::application_shell::ApplicationShellService;
use crate::application_types::ApplicationLifecycle;
use crate::application_types::{RestorableWindowMetadata, WindowError, WindowRestorationId};
use crate::context::BuildContext;
use crate::environment::{
    BuildScope, BuildScopeGuard, EnvironmentFields, InitialBuildDependencies, ReactiveQueue,
};
use crate::file_dialogs::{FileDialogBridge, FileDialogService};
use crate::frame::Runtime;
use crate::global_shortcuts::GlobalShortcutBridge;
use crate::profiling::{FrameRecord, GpuSample, RenderFrameMetrics};
use crate::restoration;
use crate::semantics_activation::GlobalSemanticsActivation;
use crate::tasks::{self, TaskScope};
use crate::window_commands::{
    DisplayCatalog, NativeWindowCommand, WindowCommandBridge, WindowHandle,
};
use incular_accessibility::AccessibilityDiagnostics;
use incular_config::{Constraints, ContentSensitivity, RuntimeEnvironment, WindowSizePolicy};
use incular_core::{IdGenerator, RestorationKey, RestorationScope, Size};
use incular_platform::{
    CapabilitySupport, PlatformCapabilities, PlatformEvent, PlatformOperationError, WindowId,
    WindowLifecycle, WindowMetrics, WindowObservedState, WindowOptions, WindowRequestedState,
};
use incular_widgets::{SizedBox, Widget, WindowDelegate, WindowScopeData};
use std::{
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
    rc::{Rc, Weak},
    sync::{Arc, RwLock},
};

/// The registered application builder is owned by a stable root slot, not
/// by the widget it returns. Replacing app content must reconcile that
/// slot's child without replacing the builder, its dependencies or window.
fn declarative_window_content(content: Widget) -> Widget {
    SizedBox::new().child(content).into()
}

/// Debug-facing, native-free state of one retained application window.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowDiagnostics {
    pub id: WindowId,
    pub title: String,
    pub logical_size: incular_core::Size,
    pub physical_size: incular_platform::PhysicalSize,
    pub scale_factor: f64,
    pub visible: bool,
    pub native_focused: bool,
    pub lifecycle: WindowLifecycle,
    /// Application-wide runtime lifecycle inherited from the native adapter.
    /// This is intentionally separate from the window-local visibility/focus
    /// lifecycle above.
    pub application_lifecycle: ApplicationLifecycle,
    pub frame_requested: bool,
    pub requested_frames: u64,
    pub presented_frames: u64,
    pub skipped_frames: u64,
    pub input_events: u64,
    pub surface_generation: u64,
    /// Effective retained-tree capture policy at the last diagnostics read.
    pub content_sensitivity: ContentSensitivity,
    pub elements: usize,
    pub render_objects: usize,
    pub semantics: usize,
    /// Adapter health for this window only. It contains no native IDs or text
    /// values, and remains zero when no desktop accessibility adapter exists.
    pub accessibility: AccessibilityDiagnostics,
    /// Native backend capabilities currently published for this window.
    pub capabilities: PlatformCapabilities,
    /// Most recent native operation failure, if any. The stable error category
    /// is suitable for diagnostics; no native error object is retained.
    pub last_platform_error: Option<PlatformOperationError>,
    /// Last application-requested mutable native state.
    pub requested_state: WindowRequestedState,
    /// State most recently observed from the native backend. Unknown fields are
    /// `None` rather than copied from requested state.
    pub observed_state: WindowObservedState,
    /// Resolved native-vs-overlay presentation for every currently visible
    /// semantic transient in this window.
    pub transient_presentations: Vec<TransientPresentationResolution>,
}

/// Aggregate lifecycle and stale-command diagnostics for an application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApplicationDiagnostics {
    pub windows_created: u64,
    pub windows_closed: u64,
    pub active_windows: usize,
    pub stale_window_commands: u64,
    pub pending_native_requests: usize,
    pub pending_file_dialog_requests: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct PendingContentSensitivity {
    pub(crate) id: incular_platform::NativeRequestId,
    pub(crate) policy: ContentSensitivity,
    /// A successful explicit request outside any mounted override sets
    /// the default restored after widget scopes eventually disappear.
    pub(crate) sets_fallback: bool,
}

pub(crate) struct WindowRecord {
    pub(crate) runtime: Runtime,
    pub(crate) scope: TaskScope,
    pub(crate) last_frame: FrameRecord,
    pub(crate) render_metrics: RenderFrameMetrics,
    pub(crate) gpu_sample: Option<GpuSample>,
    pub(crate) options: WindowOptions,
    pub(crate) lifecycle: WindowLifecycle,
    pub(crate) metrics: WindowMetrics,
    pub(crate) native_focused: bool,
    pub(crate) observed_content_size: Size,
    /// The window this one closes with. A side view of a `ViewAnchor` has one
    /// even when its options name none, so that it stays unowned natively.
    pub(crate) parent: Option<WindowId>,
    /// A modal dialog elsewhere in this window's family takes its input.
    pub(crate) blocked: bool,
    /// The window this popup belongs to is active.
    pub(crate) inherits_activation: bool,
    /// What code outside this window's turn may read of it.
    pub(crate) shared: WindowShared,
    pub(crate) requested_frames: u64,
    pub(crate) frame_scheduled: bool,
    pub(crate) warm_up_requested: bool,
    pub(crate) warm_up_pointer_events: VecDeque<PlatformEvent>,
    pub(crate) presented_frames: u64,
    pub(crate) skipped_frames: u64,
    pub(crate) input_events: u64,
    pub(crate) surface_generation: u64,
    pub(crate) accessibility: AccessibilityDiagnostics,
    pub(crate) fallback_content_sensitivity: ContentSensitivity,
    pub(crate) unknown_native_content_sensitivity: bool,
    pub(crate) requested_content_sensitivity: Option<ContentSensitivity>,
    pub(crate) applied_content_sensitivity: Option<ContentSensitivity>,
    pub(crate) pending_content_sensitivity: Option<PendingContentSensitivity>,
    pub(crate) content_sizing: ContentSizeCoordinator,
    pub(crate) restoration: Option<RestorableWindowMetadata>,
    pub(crate) _restoration_scope_lease: Option<restoration::ScopeLease>,
    pub(crate) capabilities: Arc<RwLock<PlatformCapabilities>>,
    pub(crate) last_platform_error: Option<PlatformOperationError>,
    pub(crate) requested_state: WindowRequestedState,
    pub(crate) observed_state: Arc<RwLock<WindowObservedState>>,
    pub(crate) transient_presentations: Arc<RwLock<Vec<TransientPresentationResolution>>>,
}

impl WindowRecord {
    pub(crate) fn publish_capabilities(
        &mut self,
        capabilities: PlatformCapabilities,
    ) -> Option<PendingContentSensitivity> {
        let previous_managed = {
            let mut snapshot = self
                .capabilities
                .write()
                .expect("window capability snapshot lock");
            let previous = snapshot.window.content_sensitivity.is_supported();
            *snapshot = capabilities;
            previous
        };
        if previous_managed != capabilities.window.content_sensitivity.is_supported() {
            // A new host capability does not certify any earlier operation.
            self.applied_content_sensitivity = None;
            let retired = self.pending_content_sensitivity.take();
            self.requested_content_sensitivity = None;
            self.update_content_sensitivity_delivery();
            return retired;
        }
        None
    }

    pub(crate) fn manages_content_sensitivity(&self) -> bool {
        self.capabilities
            .read()
            .expect("window capability snapshot lock")
            .window
            .content_sensitivity
            .is_supported()
    }

    pub(crate) fn update_content_sensitivity_delivery(&mut self) {
        use incular_widgets::internal::ContentSensitivityDelivery;
        let delivery = if self.manages_content_sensitivity() {
            ContentSensitivityDelivery::Managed {
                applied: self.applied_content_sensitivity,
                pending: self
                    .pending_content_sensitivity
                    .map(|pending| pending.policy),
            }
        } else {
            ContentSensitivityDelivery::Unmanaged
        };
        if self
            .runtime
            .tree_mut()
            .set_content_sensitivity_delivery(delivery)
        {
            self.runtime.request_frame();
        }
    }

    pub(crate) fn publish_native_activation(&mut self, id: WindowId, focused: bool) {
        self.native_focused = focused;
        self.refresh_window_scope(id);
        self.publish_environment_focus();
    }

    /// A popup is as active as the window it belongs to, wherever the window
    /// system puts the keyboard.
    pub(crate) fn publish_inherited_activation(&mut self, id: WindowId, active: bool) {
        if self.inherits_activation == active {
            return;
        }
        self.inherits_activation = active;
        self.refresh_window_scope(id);
        self.publish_environment_focus();
    }

    fn publish_environment_focus(&mut self) {
        let focused = self.native_focused || self.inherits_activation;
        if !focused {
            self.runtime
                .dismiss_transients(incular_widgets::TransientDismissReason::ParentDeactivated);
        }
        let mut environment = self.runtime.environment();
        environment.window_focused = focused;
        self.runtime.set_environment(environment);
    }

    pub(crate) fn refresh_window_scope(&mut self, id: WindowId) {
        let data = self.window_scope(id);
        self.shared.scope.replace(data.clone());
        self.runtime.publish_window_scope(data);
    }

    fn window_scope(&self, id: WindowId) -> WindowScopeData {
        let observed = *self
            .observed_state
            .read()
            .expect("window observed-state snapshot lock");
        WindowScopeData {
            id,
            kind: self.options.kind,
            parent: self.parent,
            title: self.options.title.as_str().into(),
            content_size: self.observed_content_size,
            is_activated: (self.native_focused || self.inherits_activation)
                && self.options.kind.can_activate(),
            is_minimized: observed.minimized.unwrap_or(false),
            is_maximized: observed.maximized.unwrap_or(false),
            is_fullscreen: observed.fullscreen.unwrap_or(false),
            is_destroyed: self.lifecycle == WindowLifecycle::Closed,
        }
    }
}

/// Window-local negotiation state for content-driven native sizing.
///
/// The retained root layout produces a logical target, while the native host
/// remains asynchronous. Paint-only overflow (including transient overlays,
/// shadows, and filters) is deliberately excluded. Remembering the outstanding target prevents redraws from
/// flooding the event loop with identical resize requests before metrics catch
/// up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ContentSizeCoordinator {
    pending: Option<PendingContentSize>,
    /// A resizable shrink-wrapped window took its content's size once and is
    /// now the user's to size.
    released: bool,
    /// The usable area of the window's display, which bounds a
    /// shrink-wrapped window.
    pub(crate) available: Option<Size>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingContentSize {
    target: Size,
    /// The size the window had when this was requested.
    from: Size,
}

impl ContentSizeCoordinator {
    fn follows_content(&self, options: &WindowOptions) -> bool {
        match options.size_policy {
            WindowSizePolicy::Viewport => false,
            WindowSizePolicy::Content => true,
            WindowSizePolicy::ShrinkWrap => !self.released,
        }
    }

    pub(crate) fn layout_constraints(
        &self,
        options: &WindowOptions,
        viewport_constraints: Constraints,
    ) -> Constraints {
        if !self.follows_content(options) {
            return viewport_constraints;
        }
        let minimum = content_minimum(options);
        let maximum = self.content_maximum(options);
        Constraints::new(
            minimum.width,
            maximum.width.max(minimum.width),
            minimum.height,
            maximum.height.max(minimum.height),
        )
    }

    fn content_maximum(&self, options: &WindowOptions) -> Size {
        let unbounded = Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        };
        let declared = options.maximum_logical_size.unwrap_or(unbounded);
        if options.size_policy != WindowSizePolicy::ShrinkWrap {
            return declared;
        }
        let available = self.available.unwrap_or(unbounded);
        Size {
            width: declared.width.min(available.width),
            height: declared.height.min(available.height),
        }
    }

    pub(crate) fn reconcile(
        &mut self,
        options: &WindowOptions,
        metrics: WindowMetrics,
        root_layout_size: Option<Size>,
    ) -> Option<Size> {
        if !self.follows_content(options) {
            self.pending = None;
            return None;
        }

        let minimum = content_minimum(options);
        let maximum = self.content_maximum(options);
        let extent = root_layout_size.unwrap_or(Size::ZERO);
        let clamped = |size: Size| {
            Size::new(
                size.width.min(maximum.width).max(minimum.width),
                size.height.min(maximum.height).max(minimum.height),
            )
        };
        let mut target = clamped(snap_outward_to_physical_pixels(
            clamped(extent),
            metrics.scale_factor,
        ));
        if options.size_policy == WindowSizePolicy::ShrinkWrap {
            // A window of no size has no surface to draw its next frame on.
            target = Size::new(target.width.max(1.0), target.height.max(1.0));
        }

        let current = metrics.logical_size();
        if equivalent_logical_size(target, current, metrics.scale_factor) {
            self.pending = None;
            self.release_if_resizable(options);
            return None;
        }
        if let Some(pending) = self.pending
            && equivalent_logical_size(pending.target, target, metrics.scale_factor)
        {
            if pending.from != current {
                // The window system settled on another size.
                self.release_if_resizable(options);
            }
            return None;
        }
        self.pending = Some(PendingContentSize {
            target,
            from: current,
        });
        Some(target)
    }

    fn release_if_resizable(&mut self, options: &WindowOptions) {
        self.released |= options.size_policy == WindowSizePolicy::ShrinkWrap && options.resizable;
    }

    /// Whether the window still has the size it had before its content asked
    /// for another. Showing it now would flash the wrong size.
    pub(crate) fn awaits_resize(&self, metrics: WindowMetrics) -> bool {
        self.pending
            .is_some_and(|pending| pending.from == metrics.logical_size())
    }

    /// The application chose a size itself.
    pub(crate) fn set_explicit_size(&mut self, options: &WindowOptions) {
        self.reset();
        self.release_if_resizable(options);
    }

    pub(crate) fn reset(&mut self) {
        self.pending = None;
    }
}

fn content_minimum(options: &WindowOptions) -> Size {
    let declared = options.minimum_logical_size.unwrap_or(Size::ZERO);
    if options.size_policy == WindowSizePolicy::ShrinkWrap {
        return declared;
    }
    Size::new(
        options.initial_logical_size.width.max(declared.width),
        options.initial_logical_size.height.max(declared.height),
    )
}

fn snap_outward_to_physical_pixels(size: Size, scale_factor: f64) -> Size {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor as f32
    } else {
        1.0
    };
    Size::new(
        (size.width * scale).ceil() / scale,
        (size.height * scale).ceil() / scale,
    )
}

fn equivalent_logical_size(left: Size, right: Size, scale_factor: f64) -> bool {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor as f32
    } else {
        1.0
    };
    let tolerance = 0.5 / scale + f32::EPSILON;
    (left.width - right.width).abs() <= tolerance && (left.height - right.height).abs() <= tolerance
}

// The slot index is registry-local; a process-wide generation prevents
// two live applications with the same slot index from accepting each
// other's native events and close requests.
static NEXT_WINDOW_GENERATION: IdGenerator = IdGenerator::starting_at(0);

pub(crate) struct WindowSlot {
    pub(crate) generation: u32,
    pub(crate) reserved: bool,
    /// Boxed because every event and frame takes the record out of the
    /// registry and puts it back; inline that moves over 30 KiB each way.
    pub(crate) record: Option<Box<WindowRecord>>,
    shared: Option<WindowShared>,
}

/// The parts of a window that code running in its own turn, while its record
/// is out of the registry, still needs to reach.
#[derive(Clone)]
pub(crate) struct WindowShared {
    pub(crate) scope: Rc<RefCell<WindowScopeData>>,
    pub(crate) observed_state: Arc<RwLock<WindowObservedState>>,
    pub(crate) delegate: Rc<RefCell<WindowDelegate>>,
}

#[derive(Default)]
pub(crate) struct WindowRegistry {
    pub(crate) slots: Vec<WindowSlot>,
    pub(crate) windows_created: u64,
    pub(crate) windows_closed: u64,
    pub(crate) stale_window_commands: u64,
}

impl WindowRegistry {
    pub(crate) fn reserve(&mut self) -> WindowId {
        let generation = u32::try_from(NEXT_WINDOW_GENERATION.next())
            .expect("window generation space exhausted");
        if let Some((index, slot)) = self
            .slots
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| !slot.reserved && slot.record.is_none())
        {
            slot.reserved = true;
            slot.generation = generation;
            return WindowId::from_parts(
                u32::try_from(index).expect("window index was validated on insertion"),
                slot.generation,
            );
        }
        let index = u32::try_from(self.slots.len()).expect("window identity space exhausted");
        self.slots.push(WindowSlot {
            generation,
            reserved: true,
            record: None,
            shared: None,
        });
        WindowId::from_parts(index, generation)
    }

    pub(crate) fn insert(&mut self, id: WindowId, record: WindowRecord) {
        let slot = &mut self.slots[id.index() as usize];
        debug_assert!(slot.reserved && slot.generation == id.generation());
        slot.shared = Some(record.shared.clone());
        slot.record = Some(Box::new(record));
        self.windows_created += 1;
    }

    pub(crate) fn take(&mut self, id: WindowId) -> Option<Box<WindowRecord>> {
        self.slots
            .get_mut(id.index() as usize)
            .filter(|slot| slot.reserved && slot.generation == id.generation())?
            .record
            .take()
    }

    pub(crate) fn restore(&mut self, id: WindowId, record: Box<WindowRecord>) {
        let slot = &mut self.slots[id.index() as usize];
        debug_assert!(slot.reserved && slot.generation == id.generation());
        debug_assert!(slot.record.is_none());
        slot.record = Some(record);
    }

    pub(crate) fn close(&mut self, id: WindowId) -> Option<Box<WindowRecord>> {
        let slot = self
            .slots
            .get_mut(id.index() as usize)
            .filter(|slot| slot.reserved && slot.generation == id.generation())?;
        let record = slot.record.take()?;
        slot.reserved = false;
        slot.shared = None;
        self.windows_closed += 1;
        Some(record)
    }

    pub(crate) fn ids(&self) -> Vec<WindowId> {
        self.iter_ids().collect()
    }

    pub(crate) fn iter_ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.record.as_ref().map(|_| {
                WindowId::from_parts(
                    u32::try_from(index).expect("window index was validated on insertion"),
                    slot.generation,
                )
            })
        })
    }

    /// Whether this exact window is open, even if its record is in use.
    pub(crate) fn is_reserved(&self, id: WindowId) -> bool {
        self.slots
            .get(id.index() as usize)
            .is_some_and(|slot| slot.reserved && slot.generation == id.generation())
    }

    /// Every open window, including one whose record is in use.
    pub(crate) fn reserved_ids(&self) -> Vec<WindowId> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.shared.is_some())
            .map(|(index, slot)| {
                WindowId::from_parts(
                    u32::try_from(index).expect("window index was validated on insertion"),
                    slot.generation,
                )
            })
            .collect()
    }

    pub(crate) fn shared(&self, id: WindowId) -> Option<&WindowShared> {
        self.slots
            .get(id.index() as usize)
            .filter(|slot| slot.reserved && slot.generation == id.generation())?
            .shared
            .as_ref()
    }

    pub(crate) fn contains(&self, id: WindowId) -> bool {
        self.slots.get(id.index() as usize).is_some_and(|slot| {
            slot.reserved && slot.generation == id.generation() && slot.record.is_some()
        })
    }

    pub(crate) fn get(&self, id: WindowId) -> Option<&WindowRecord> {
        self.slots
            .get(id.index() as usize)
            .filter(|slot| slot.reserved && slot.generation == id.generation())?
            .record
            .as_deref()
    }

    pub(crate) fn get_mut(&mut self, id: WindowId) -> Option<&mut WindowRecord> {
        self.slots
            .get_mut(id.index() as usize)
            .filter(|slot| slot.reserved && slot.generation == id.generation())?
            .record
            .as_deref_mut()
    }

    pub(crate) fn visible_ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.iter_ids()
            .filter(|&id| self.get(id).is_some_and(|record| record.options.visible))
    }

    pub(crate) fn visible_count(&self) -> usize {
        self.visible_ids().count()
    }
}

#[derive(Clone)]
pub(crate) struct WindowManager {
    pub(crate) registry: Weak<RefCell<WindowRegistry>>,
    pub(crate) scheduler: Rc<RefCell<tasks::TaskScheduler>>,
    pub(crate) bridge: Arc<WindowCommandBridge>,
    pub(crate) file_dialog_bridge: Arc<FileDialogBridge>,
    pub(crate) global_shortcut_bridge: Arc<GlobalShortcutBridge>,
    pub(crate) application_shell: ApplicationShellService,
    pub(crate) native_commands: Rc<RefCell<VecDeque<NativeWindowCommand>>>,
    pub(crate) restoration: Option<restoration::RestorationManager>,
    pub(crate) application_capabilities: Arc<RwLock<PlatformCapabilities>>,
    pub(crate) displays: Arc<RwLock<DisplayCatalog>>,
    pub(crate) application_lifecycle: Rc<Cell<ApplicationLifecycle>>,
    pub(crate) app_lifecycle: incular_platform::AppLifecycleObservers,
    pub(crate) global_semantics: Rc<GlobalSemanticsActivation>,
    pub(crate) pending_platform_menu_intents: crate::frame::PendingPlatformMenuIntents,
    pub(crate) performance_overlay: incular_widgets::internal::HostPerformanceOverlay,
    /// A window opened, closed, or changed its parent or visibility since the
    /// application last worked out who blocks whom.
    pub(crate) relations_changed: Rc<Cell<bool>>,
}

impl WindowManager {
    /// The parent may be building the very widget that opens this window, so
    /// its slot counts even while its record is taken out of it.
    fn check_relationship(&self, options: &WindowOptions) -> Result<(), WindowError> {
        if options.kind.needs_parent()
            && self
                .application_capabilities
                .read()
                .expect("application capability snapshot lock")
                .display
                .set_window_position
                == CapabilitySupport::Unsupported
        {
            return Err(WindowError::UnsupportedKind(options.kind));
        }
        let Some(parent) = options.parent else {
            return Ok(());
        };
        let registry = self
            .registry
            .upgrade()
            .ok_or(WindowError::ApplicationStopped)?;
        if registry.borrow().is_reserved(parent) {
            Ok(())
        } else {
            Err(WindowError::UnknownParent(parent))
        }
    }

    pub(crate) fn open_window(
        &self,
        options: WindowOptions,
        root: Widget,
    ) -> Result<WindowHandle, WindowError> {
        self.open_window_inner(options, root, None)
    }

    pub(crate) fn open_window_inner(
        &self,
        mut options: WindowOptions,
        root: Widget,
        restoration: Option<RestorableWindowMetadata>,
    ) -> Result<WindowHandle, WindowError> {
        options.validate()?;
        self.check_relationship(&options)?;
        self.apply_restored_window_options(&mut options, restoration.as_ref());
        let registry = self
            .registry
            .upgrade()
            .ok_or(WindowError::ApplicationStopped)?;
        let restoration_lease = self.acquire_restoration_scope(restoration.as_ref())?;
        let id = registry.borrow_mut().reserve();
        let scope = tasks::TaskScheduler::spawner(&self.scheduler).scope();
        scope.bind_window(id);
        let runtime = Runtime::with_window(
            root,
            self.scheduler.clone(),
            Some(id),
            scope,
            Some(self.clone()),
            initial_window_environment(initial_metrics(&options)),
        )?;
        Ok(self.install_window(id, runtime, options, restoration, restoration_lease))
    }

    pub(crate) fn open_window_with(
        &self,
        options: WindowOptions,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<WindowHandle, WindowError> {
        self.open_window_with_inner(options, build, None)
    }

    pub(crate) fn open_restorable_window_with(
        &self,
        restoration_id: WindowRestorationId,
        kind: impl Into<String>,
        options: WindowOptions,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
    ) -> Result<WindowHandle, WindowError> {
        self.open_window_with_inner(
            options,
            build,
            Some(RestorableWindowMetadata::new(restoration_id, kind)?),
        )
    }

    pub(crate) fn open_window_with_inner(
        &self,
        mut options: WindowOptions,
        build: impl FnMut(&mut BuildContext) -> Widget + 'static,
        restoration: Option<RestorableWindowMetadata>,
    ) -> Result<WindowHandle, WindowError> {
        options.validate()?;
        self.check_relationship(&options)?;
        self.apply_restored_window_options(&mut options, restoration.as_ref());
        let registry = self
            .registry
            .upgrade()
            .ok_or(WindowError::ApplicationStopped)?;
        let restoration_scope = self.restoration_scope(restoration.as_ref());
        let restoration_lease = self.acquire_restoration_scope(restoration.as_ref())?;
        let id = registry.borrow_mut().reserve();
        let spawner = tasks::TaskScheduler::spawner_for(&self.scheduler, id);
        let window_scope = spawner.scope();
        window_scope.bind_window(id);
        let root_scope = window_scope.child();
        let metrics = initial_metrics(&options);
        let initial_environment = initial_window_environment(metrics);
        let environment = Rc::new(RefCell::new(initial_environment.clone()));
        let environment_dependencies = Rc::new(Cell::new(EnvironmentFields::empty()));
        let build = Rc::new(RefCell::new(build));
        let reactive = ReactiveQueue::new();
        let initial_dependencies = Rc::new(RefCell::new(InitialBuildDependencies::default()));
        let first_frame =
            crate::FirstFrameController::new(self.scheduler.borrow().visual_update_notifier());
        let mut build_context = BuildContext::new(
            spawner.clone(),
            first_frame.clone(),
            root_scope.clone(),
            environment.clone(),
            environment_dependencies.clone(),
            Some(self.clone()),
            restoration_scope.clone(),
        );
        let initial = {
            let _build_scope = BuildScopeGuard::enter(BuildScope {
                root: reactive.borrow().root,
                element: None,
                queue: Rc::downgrade(&reactive),
                initial_dependencies: Some(initial_dependencies.clone()),
                spawner: spawner.clone(),
                owner_scope: root_scope.clone(),
            });
            incular_core::hot_reload::call_with(&mut *build.borrow_mut(), &mut build_context)
        };
        let mut runtime = Runtime::with_window_and_reactive(
            declarative_window_content(initial),
            self.scheduler.clone(),
            Some(id),
            window_scope.clone(),
            Some(self.clone()),
            reactive,
            first_frame.clone(),
            initial_environment,
        )?;
        runtime.environment = environment;
        runtime.environment_dependencies = environment_dependencies;
        let root = runtime.tree().root().expect("new runtime has root");
        root_scope.bind_owner(root);
        runtime.install_initial_dependencies(root, initial_dependencies);
        let closure = build.clone();
        let builder_spawner = spawner.clone();
        let builder_scope = root_scope.clone();
        let builder_environment = runtime.environment.clone();
        let builder_dependencies = runtime.environment_dependencies.clone();
        let builder_manager = self.clone();
        runtime.register_builder_without_rebuild(root, move || {
            let mut context = BuildContext::new(
                builder_spawner.clone(),
                first_frame.clone(),
                builder_scope.clone(),
                builder_environment.clone(),
                builder_dependencies.clone(),
                Some(builder_manager.clone()),
                restoration_scope.clone(),
            );
            // The retained root builder is the hot-patch entry point: every
            // rebuild resolves the application's newest build function.
            declarative_window_content(incular_core::hot_reload::call_with(
                &mut *closure.borrow_mut(),
                &mut context,
            ))
        })?;
        runtime.application_root = Some(root);
        runtime.owner_scopes.insert(root, root_scope);
        Ok(self.install_window(id, runtime, options, restoration, restoration_lease))
    }

    pub(crate) fn adopt_runtime(&self, mut runtime: Runtime) -> WindowId {
        let registry = self
            .registry
            .upgrade()
            .expect("application owns its registry");
        let id = registry.borrow_mut().reserve();
        runtime.window_id = Some(id);
        runtime.window_manager = Some(self.clone());
        runtime
            .tree
            .install_build_host(Rc::new(crate::reactive::BuildHost::new(
                &runtime.reactive,
                runtime.spawner(),
                runtime.window_scope.clone(),
            )));
        runtime.rebind_semantics_dispatcher();
        runtime.refresh_default_auxiliary_view_host();
        runtime.window_scope.bind_window(id);
        for scope in runtime.owner_scopes.values() {
            scope.bind_window(id);
        }
        let options = WindowOptions::default();
        runtime.update_window_metrics(initial_metrics(&options));
        self.install_window(id, runtime, options, None, None).id()
    }

    fn install_window(
        &self,
        id: WindowId,
        mut runtime: Runtime,
        options: WindowOptions,
        restoration: Option<RestorableWindowMetadata>,
        restoration_lease: Option<restoration::ScopeLease>,
    ) -> WindowHandle {
        let registry = self
            .registry
            .upgrade()
            .expect("application owns its registry");
        runtime
            .tree()
            .install_host_performance_overlay(self.performance_overlay.clone());
        if self.global_semantics.is_tracking() {
            runtime.register_global_semantics(&self.global_semantics);
        }
        let lifecycle = if options.visible {
            WindowLifecycle::Visible
        } else {
            WindowLifecycle::Hidden
        };
        runtime.set_host_view_lifecycle(lifecycle);
        let scope = WindowScopeData {
            id,
            kind: options.kind,
            parent: options.parent,
            title: options.title.as_str().into(),
            content_size: Size::ZERO,
            is_activated: false,
            is_minimized: false,
            is_maximized: false,
            is_fullscreen: false,
            is_destroyed: false,
        };
        runtime.publish_window_scope(scope.clone());
        let window_scope = runtime.window_scope.clone();
        let metrics = initial_metrics(&options);
        let capabilities = Arc::new(RwLock::new(
            *self
                .application_capabilities
                .read()
                .expect("application capability snapshot lock"),
        ));
        let observed_state = Arc::new(RwLock::new(WindowObservedState::default()));
        let shared = WindowShared {
            scope: Rc::new(RefCell::new(scope)),
            observed_state: observed_state.clone(),
            delegate: Rc::default(),
        };
        let transient_presentations = Arc::new(RwLock::new(Vec::new()));
        let requested_state = options
            .requested_state()
            .expect("WindowOptions were validated before requested-state construction");
        registry.borrow_mut().insert(
            id,
            WindowRecord {
                runtime,
                scope: window_scope,
                last_frame: FrameRecord::default(),
                render_metrics: RenderFrameMetrics::default(),
                gpu_sample: None,
                lifecycle,
                metrics,
                options: options.clone(),
                native_focused: false,
                observed_content_size: Size::ZERO,
                parent: options.parent,
                blocked: false,
                inherits_activation: false,
                shared: shared.clone(),
                requested_frames: 0,
                frame_scheduled: false,
                warm_up_requested: false,
                warm_up_pointer_events: VecDeque::new(),
                presented_frames: 0,
                skipped_frames: 0,
                input_events: 0,
                surface_generation: 1,
                accessibility: AccessibilityDiagnostics::default(),
                fallback_content_sensitivity: ContentSensitivity::default(),
                unknown_native_content_sensitivity: false,
                requested_content_sensitivity: None,
                applied_content_sensitivity: None,
                pending_content_sensitivity: None,
                content_sizing: ContentSizeCoordinator::default(),
                restoration,
                _restoration_scope_lease: restoration_lease,
                capabilities: capabilities.clone(),
                last_platform_error: None,
                requested_state,
                observed_state: observed_state.clone(),
                transient_presentations: transient_presentations.clone(),
            },
        );
        self.relations_changed.set(true);
        self.sync_restorable_windows(true);
        self.native_commands
            .borrow_mut()
            .push_back(NativeWindowCommand::Create {
                window_id: id,
                options,
            });
        WindowHandle {
            id,
            bridge: self.bridge.clone(),
            file_dialogs: FileDialogService::new(
                id,
                self.file_dialog_bridge.clone(),
                capabilities.clone(),
            ),
            capabilities,
            observed_state,
            displays: self.displays.clone(),
            transient_presentations,
        }
    }

    pub(crate) fn handle(&self, id: WindowId) -> Option<WindowHandle> {
        let registry = self.registry.upgrade()?;
        let (capabilities, observed_state, transient_presentations) = {
            let registry = registry.borrow();
            let record = registry.get(id)?;
            (
                record.capabilities.clone(),
                record.observed_state.clone(),
                record.transient_presentations.clone(),
            )
        };
        Some(WindowHandle {
            id,
            bridge: self.bridge.clone(),
            file_dialogs: FileDialogService::new(
                id,
                self.file_dialog_bridge.clone(),
                capabilities.clone(),
            ),
            capabilities,
            observed_state,
            displays: self.displays.clone(),
            transient_presentations,
        })
    }

    pub(crate) fn send_window_operation(
        &self,
        id: WindowId,
        operation: incular_platform::WindowOperation,
    ) -> bool {
        self.bridge
            .send(incular_platform::WindowCommand::new(id, operation))
            .is_ok()
    }

    pub(crate) fn restoration_scope(
        &self,
        restoration: Option<&RestorableWindowMetadata>,
    ) -> Option<RestorationScope> {
        self.restoration.as_ref().map(|manager| {
            let root = manager.scope();
            restoration.map_or_else(
                || manager.application_scope(),
                |metadata| {
                    root.child_unchecked(RestorationKey::new("window").expect("static key"))
                        .child_unchecked(metadata.id.0.clone())
                },
            )
        })
    }

    pub(crate) fn acquire_restoration_scope(
        &self,
        restoration: Option<&RestorableWindowMetadata>,
    ) -> Result<Option<restoration::ScopeLease>, WindowError> {
        let Some(metadata) = restoration else {
            return Ok(None);
        };
        let Some(manager) = &self.restoration else {
            return Ok(None);
        };
        let path = [
            RestorationKey::new("window").expect("static key"),
            metadata.id.0.clone(),
        ];
        manager
            .acquire_scope(&path)
            .map(Some)
            .map_err(WindowError::Restoration)
    }

    pub(crate) fn apply_restored_window_options(
        &self,
        options: &mut WindowOptions,
        restoration: Option<&RestorableWindowMetadata>,
    ) {
        let Some(metadata) = restoration else {
            return;
        };
        let Some(manager) = &self.restoration else {
            return;
        };
        let Some(saved) = manager
            .windows()
            .into_iter()
            .find(|saved| saved.restoration_id == metadata.id.as_key().as_str())
        else {
            return;
        };
        if saved.kind != metadata.kind {
            return;
        }
        let saved_size = incular_core::Size::new(saved.logical_width, saved.logical_height);
        if saved_size.width.is_finite()
            && saved_size.height.is_finite()
            && saved_size.width > 0.0
            && saved_size.height > 0.0
        {
            let minimum = options
                .minimum_logical_size
                .unwrap_or(incular_core::Size::ZERO);
            let maximum = options.maximum_logical_size;
            options.initial_logical_size = incular_core::Size::new(
                saved_size
                    .width
                    .max(minimum.width)
                    .min(maximum.map_or(f32::MAX, |size| size.width)),
                saved_size
                    .height
                    .max(minimum.height)
                    .min(maximum.map_or(f32::MAX, |size| size.height)),
            );
        }
        options.maximized = saved.maximized;
        options.fullscreen = saved
            .fullscreen
            .then_some(incular_platform::Fullscreen::Borderless);
        manager.note_restored_window();
    }

    pub(crate) fn sync_restorable_windows(&self, retain_unopened: bool) {
        let Some(manager) = &self.restoration else {
            return;
        };
        let Some(registry) = self.registry.upgrade() else {
            return;
        };
        let active_windows = registry
            .borrow()
            .slots
            .iter()
            .filter_map(|slot| slot.record.as_ref())
            .filter_map(|record| {
                let metadata = record.restoration.as_ref()?;
                // Content-driven expansion is derived presentation state.
                // Persist the stable application baseline instead; transient
                // overlays are a separate surface concern and never contribute
                // to top-level content sizing. Explicit SetLogicalSize updates
                // the baseline before synchronization reaches this point.
                let logical = if record.options.size_policy != WindowSizePolicy::Viewport {
                    record.options.initial_logical_size
                } else {
                    record.metrics.logical_size()
                };
                Some(restoration::RestoredWindow {
                    restoration_id: metadata.id.as_key().as_str().to_owned(),
                    kind: metadata.kind.clone(),
                    logical_width: logical.width,
                    logical_height: logical.height,
                    maximized: record.options.maximized,
                    fullscreen: record.options.fullscreen.is_some(),
                })
            })
            .collect::<Vec<_>>();
        let windows = if retain_unopened {
            let mut windows = manager.windows();
            {
                let active_ids = active_windows
                    .iter()
                    .map(|window| window.restoration_id.as_str())
                    .collect::<HashSet<_>>();
                windows.retain(|window| !active_ids.contains(window.restoration_id.as_str()));
            }
            windows.extend(active_windows);
            windows
        } else {
            active_windows
        };
        manager.replace_windows(windows);
    }
}

fn initial_window_environment(metrics: WindowMetrics) -> RuntimeEnvironment {
    RuntimeEnvironment {
        viewport: metrics.logical_size(),
        physical_width: metrics.physical_size.width,
        physical_height: metrics.physical_size.height,
        scale_factor: metrics.scale_factor,
        ..RuntimeEnvironment::default()
    }
}

pub(crate) fn initial_metrics(options: &WindowOptions) -> WindowMetrics {
    WindowMetrics::new(
        incular_platform::PhysicalSize::new(
            options.initial_logical_size.width.ceil() as u32,
            options.initial_logical_size.height.ceil() as u32,
        ),
        incular_config::ApplicationDefaults::DEFAULT.scale_factor,
    )
}
