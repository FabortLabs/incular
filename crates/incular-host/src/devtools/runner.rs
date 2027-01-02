//! Runner-side DevTools glue: agent lifecycle, per-frame command draining,
//! debug overlays drawn OUTSIDE the widget tree (compositor-only), and
//! Select Widget input interception.

use super::overlay::{self, FrameSample};
use incular_core::{PRIMARY_POINTER_BUTTON, PointerPhase, time::Instant};
use incular_devtools::AgentHandle;
use incular_devtools::commands::UiCommand;
use incular_devtools_protocol::{
    DebugOption, DebugValue, DevWidgetId, DevWindowId, DevtoolsProfilerMode, ElementState,
    ErrorCode, MemorySnapshot, RequestMethod, ResponsePayload, TargetEvent, TreeDelta, WidgetNode,
};
use incular_platform::WindowId;
use incular_widgets::devtools::DevOverlayGeometry;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

type PhaseCounters = HashMap<DevWidgetId, [u64; 5]>;

/// How long a phase flash takes to fade out.
const FLASH_DURATION: Duration = Duration::from_millis(500);
/// Phases in draw order: build, layout, paint, semantics, composite.
const PHASE_OPTIONS: [DebugOption; 5] = [
    DebugOption::HighlightBuild,
    DebugOption::HighlightLayout,
    DebugOption::HighlightPaint,
    DebugOption::HighlightSemantics,
    DebugOption::HighlightComposite,
];
const PHASE_COLORS: [incular_core::Color; 5] = [
    incular_core::Color::rgba(248, 98, 88, 255),
    incular_core::Color::rgba(246, 194, 62, 255),
    incular_core::Color::rgba(114, 166, 255, 255),
    incular_core::Color::rgba(78, 212, 146, 255),
    incular_core::Color::rgba(170, 108, 244, 255),
];
const MAX_FLASHES: usize = 4_000;
const TREE_SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

/// One element whose phase counters recently advanced. Each phase fades on
/// its own clock so a later layout flash does not restart an older build one.
struct Flash {
    bounds: [f32; 4],
    started: [Option<Instant>; 5],
}

struct NodeHighlight {
    window: WindowId,
    id: DevWidgetId,
    geometry: DevOverlayGeometry,
    type_name: String,
    label: String,
}

/// Last measured state delivered for the most recent detail request in
/// an open tree. There is only one watch per inspector session.
struct InspectedLayout {
    window: DevWindowId,
    id: DevWidgetId,
    state: ElementState,
}

impl InspectedLayout {
    fn geometry_changed(&self, next: &ElementState) -> bool {
        let old = &self.state;
        old.constraints != next.constraints
            || old.size != next.size
            || old.offset != next.offset
            || old.world_bounds != next.world_bounds
            || old.baseline != next.baseline
            || old.clip != next.clip
    }
}

struct RainbowEntry {
    bounds: [f32; 4],
    generation: u8,
}

#[derive(Clone)]
struct PropertyOverride {
    original: DebugValue,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct InspectionPress {
    window: WindowId,
    /// Device and contact identifiers. None represents the direct picker API.
    pointer: Option<(u64, u64)>,
    button: Option<u32>,
}

/// Overlay + inspect-mode state for the whole application.
#[derive(Default)]
pub struct DevToolsState {
    agent: Option<AgentHandle>,
    automation: super::automation::AutomationState,
    /// Extension calls that answer with a later frame.
    pending_extensions: Vec<(
        incular_runtime::ServiceExtensionReply,
        incular_devtools::commands::CommandCompletion,
    )>,
    /// Present while a session listens to service events.
    service_events: Option<incular_runtime::ServiceEventSubscription>,
    /// The application's `inspector.show`, as last applied to the picker.
    extension_show: bool,
    /// Stable per-session mapping protocol id -> platform window.
    window_map: std::collections::HashMap<DevWindowId, incular_platform::WindowId>,
    /// Window id currently in Select Widget mode.
    select_window: Option<incular_platform::WindowId>,
    /// Presses withheld from the app, independent of visual selection mode.
    inspection_presses: Vec<InspectionPress>,
    /// Paint-visible alternatives from the most recent explicit pick.
    inspection_candidates: Vec<DevWidgetId>,
    inspection_candidate_window: Option<WindowId>,
    /// Hovered element while selecting.
    hover: Option<(DevWidgetId, [f32; 4])>,
    hover_content: Option<[f32; 4]>,
    hover_label: Option<String>,
    /// Selected widget, owned by one retained window.
    highlight: Option<NodeHighlight>,
    /// Window-space rectangle selected from the Semantics/Layers inspectors.
    highlight_rect: Option<(incular_platform::WindowId, [f32; 4])>,
    options: std::collections::BTreeSet<DebugOption>,
    /// Per-window bounded geometry cached for the diagnostic display-list
    /// pass. This lives outside the target Widget tree.
    layout_bounds: std::collections::HashMap<incular_platform::WindowId, Vec<[f32; 4]>>,
    hit_regions: std::collections::HashMap<incular_platform::WindowId, Vec<[f32; 4]>>,
    semantics_bounds: std::collections::HashMap<incular_platform::WindowId, Vec<[f32; 4]>>,
    scroll_viewports: std::collections::HashMap<incular_platform::WindowId, Vec<[f32; 4]>>,
    layer_bounds: std::collections::HashMap<incular_platform::WindowId, Vec<[f32; 4]>>,
    last_layout_bounds_sample: Option<Instant>,
    phase_counters: HashMap<incular_platform::WindowId, PhaseCounters>,
    phase_flashes: HashMap<incular_platform::WindowId, HashMap<DevWidgetId, Flash>>,
    repaint_rainbow: HashMap<incular_platform::WindowId, HashMap<DevWidgetId, RainbowEntry>>,
    /// Reused by `refresh_phase_flashes` so steady frames do not allocate.
    phase_scratch: PhaseCounters,
    live_scratch: std::collections::HashSet<DevWidgetId>,
    /// Most recent presented frames per window for the performance overlay.
    frame_history: HashMap<incular_platform::WindowId, VecDeque<FrameSample>>,
    animation_speed: f32,
    frame_counter: u64,
    profiler_mode: DevtoolsProfilerMode,
    recording: bool,
    recorded_frames: u64,
    /// Only windows explicitly opened in the inspector pay for delta state.
    tree_subscriptions: std::collections::HashSet<DevWindowId>,
    tree_cache:
        std::collections::HashMap<DevWindowId, std::collections::HashMap<DevWidgetId, WidgetNode>>,
    last_tree_sample: Option<Instant>,
    deferred_tree_sample: Option<Instant>,
    reported_window_membership: Option<u64>,
    inspected_layout: Option<InspectedLayout>,
    property_overrides:
        std::collections::HashMap<DevWidgetId, std::collections::HashMap<String, PropertyOverride>>,
    /// `INCULAR_MEMORY_LOG=<seconds>`: how often a memory report goes to
    /// stderr, and when the last one did.
    memory_log: Option<(Duration, Option<Instant>)>,
}

impl DevToolsState {
    pub fn new(agent: Option<AgentHandle>) -> Self {
        Self {
            agent,
            last_tree_sample: None,
            animation_speed: 1.,
            memory_log: memory_log_interval(std::env::var("INCULAR_MEMORY_LOG").ok().as_deref())
                .map(|interval| (interval, None)),
            ..Self::default()
        }
    }

    /// The mobile CLI lease ended, so the shell can drop its diagnostics state
    /// after draining the final session cleanup on the UI thread.
    pub fn agent_stopped(&self) -> bool {
        self.agent.as_ref().is_none_or(AgentHandle::is_stopped)
    }

    pub fn is_selecting(&self, window: incular_platform::WindowId) -> bool {
        self.select_window == Some(window)
    }

    /// True while pointer input for `window` belongs to the picker: either
    /// Select Widget mode is active or a consumed pick has not been released.
    pub fn captures_pointer(&self, window: incular_platform::WindowId) -> bool {
        self.is_selecting(window)
            || self
                .inspection_presses
                .iter()
                .any(|press| press.window == window)
    }

    /// Enters Select Widget mode for a platform window.
    pub fn begin_inspection(&mut self, window: incular_platform::WindowId) {
        self.inspection_candidates.clear();
        self.inspection_candidate_window = None;
        self.select_window = Some(window);
        self.clear_inspection_hover();
    }

    /// Alternatives for the most recent explicit on-device widget pick.
    #[must_use]
    pub fn inspection_candidates(&self) -> &[DevWidgetId] {
        &self.inspection_candidates
    }

    fn clear_inspection_hover(&mut self) -> bool {
        let had_hover = self.hover.take().is_some();
        self.hover_content = None;
        self.hover_label = None;
        had_hover
    }

    /// Drops the mouse highlight when the pointer leaves this window,
    /// without ending Select Widget mode or releasing a consumed press.
    pub fn leave_inspection_hover(&mut self, window: incular_platform::WindowId) -> bool {
        self.is_selecting(window) && self.clear_inspection_hover()
    }

    /// Stops selection. A press already consumed by the picker must still
    /// finish there rather than hand the application an unpaired release.
    pub fn cancel_inspection(&mut self, window: incular_platform::WindowId) -> bool {
        if !self.is_selecting(window) {
            return false;
        }
        self.select_window = None;
        self.clear_inspection_hover();
        if let Some(window) = self
            .window_map
            .iter()
            .find_map(|(dev, native)| (*native == window).then_some(*dev))
        {
            let _ = self.push_frame(TargetEvent::InspectModeEnded { window });
        }
        true
    }

    /// A closed or unfocused native window will not finish this selection
    /// gesture normally and must not retain it into the next activation.
    pub fn abandon_window_inspection(&mut self, window: WindowId) -> bool {
        self.inspection_presses
            .retain(|press| press.window != window);
        self.cancel_inspection(window)
    }

    /// Enables or disables one debug overlay.
    pub fn set_option(&mut self, option: DebugOption, enabled: bool) {
        if enabled {
            self.options.insert(option);
        } else {
            self.options.remove(&option);
        }
    }

    /// Reads the current setting without scheduling a frame or changing the overlay.
    pub fn option_enabled(&self, option: DebugOption) -> bool {
        self.options.contains(&option)
    }

    pub fn animation_speed(&self) -> f32 {
        self.animation_speed
    }

    /// Records a hovered candidate during Select Widget mode.
    pub fn note_hover(&mut self, id: DevWidgetId, bounds: [f32; 4]) {
        self.hover = Some((id, bounds));
    }

    /// Completes selection: emits the event and exits mode unless locked.
    pub fn complete_selection(
        &mut self,
        window: incular_platform::WindowId,
    ) -> Option<DevWidgetId> {
        if self.is_selecting(window) {
            self.select_window = None;
            self.hover.as_ref().map(|(id, _)| *id)
        } else {
            None
        }
    }

    /// Maps a generational protocol window id to its live platform window.
    fn resolve_window(
        &mut self,
        application: &incular_runtime::Application,
        id: DevWindowId,
    ) -> Option<incular_platform::WindowId> {
        if let Some(existing) = self.window_map.get(&id) {
            return Some(*existing);
        }
        let mapped = application.active_window_ids().into_iter().find(|window| {
            u64::from(window.index()) + 1 == id.index()
                && u64::from(window.generation()) == id.generation()
        })?;
        self.window_map.insert(id, mapped);
        Some(mapped)
    }

    /// Monotonic per-session frame counter for streamed records.
    pub fn next_frame(&mut self) -> u64 {
        self.frame_counter = self
            .frame_counter
            .checked_add(1)
            .expect("DevTools frame/tree revision exhausted");
        self.frame_counter
    }

    /// Drains a bounded amount of queued DevTools work on the UI thread.
    ///
    /// Returns true when another coalesced event-loop wake was scheduled.
    #[must_use]
    pub fn drain(
        &mut self,
        application: &mut incular_runtime::Application,
        renderer_memory: &dyn Fn() -> RendererMemory,
    ) -> bool {
        let Some(agent) = self.agent.as_ref().map(|agent| agent.commands.clone()) else {
            return false;
        };
        if let Some(handle) = &self.agent {
            handle.telemetry.forward_app_logs(256);
        }
        let mut repaint_overlays = false;
        if agent.take_session_cleanup() {
            self.reset_session(application);
            repaint_overlays = true;
        }
        const COMMAND_BUDGET: usize = 32;
        for _ in 0..COMMAND_BUDGET {
            let Some(command) = agent.try_next() else {
                break;
            };
            let UiCommand {
                body, completion, ..
            } = command;
            if completion.is_abandoned() {
                continue;
            }
            repaint_overlays |= matches!(
                &body,
                RequestMethod::StartInspectMode { .. }
                    | RequestMethod::StopInspectMode { .. }
                    | RequestMethod::HighlightNode { .. }
                    | RequestMethod::HighlightRect { .. }
                    | RequestMethod::SetDebugOption { .. }
            );
            let reply = match body {
                RequestMethod::CallServiceExtension { name, parameters }
                    if name == incular_devtools_protocol::automation::AUTOMATION_SERVICE =>
                {
                    if let Some(handle) = &self.agent {
                        self.automation
                            .dispatch(application, handle, &parameters, completion);
                    }
                    continue;
                }
                RequestMethod::CallServiceExtension { name, parameters } => {
                    self.listen_to_service_events(application);
                    let reply = application
                        .call_service_extension(&name, &parameters.into_iter().collect());
                    self.pending_extensions.push((reply, completion));
                    repaint_overlays = true;
                    continue;
                }
                RequestMethod::StartInspectMode { window } => {
                    if let Some(platform_window) = self.resolve_window(application, window) {
                        self.begin_inspection(platform_window);
                        Ok(ResponsePayload::Ok)
                    } else {
                        Err(ErrorCode::UnknownId)
                    }
                }
                RequestMethod::StopInspectMode { window } => {
                    if let Some(platform_window) = self.resolve_window(application, window) {
                        self.cancel_inspection(platform_window);
                    }
                    Ok(ResponsePayload::Ok)
                }
                RequestMethod::GetTargetInfo => {
                    let membership = application.devtools_window_membership_revision();
                    self.remember_window_membership(application, membership);
                    Ok(ResponsePayload::TargetInfo(Box::new(
                        incular_devtools::target_info(
                            env!("CARGO_PKG_VERSION"),
                            application.devtools_windows(),
                        ),
                    )))
                }
                RequestMethod::GetWidgetTree { window } => {
                    match application.devtools_widget_tree(window) {
                        Ok(deltas) => {
                            self.tree_subscriptions.insert(window);
                            self.remember_tree(window, &deltas);
                            Ok(ResponsePayload::WidgetTree {
                                deltas,
                                tree_revision: self.frame_counter,
                            })
                        }
                        Err(code) => Err(code),
                    }
                }
                RequestMethod::GetParentChain { window, id } => application
                    .devtools_parent_chain(window, id)
                    .map(|path| ResponsePayload::ParentChain { path }),
                RequestMethod::GetChildren { window, id } => application
                    .devtools_inspector_children(window, id)
                    .map(|nodes| ResponsePayload::Children { nodes }),
                RequestMethod::GetNodeDetails { id } => match application.devtools_node_details(id)
                {
                    Ok(mut details) => {
                        if self.tree_subscriptions.contains(&details.window) {
                            self.inspected_layout = Some(InspectedLayout {
                                window: details.window,
                                id,
                                state: details.state.clone(),
                            });
                        }
                        for property in &mut details.properties {
                            property.overridden =
                                self.property_overrides.get(&id).is_some_and(|overrides| {
                                    overrides.contains_key(property.name.as_str())
                                });
                        }
                        Ok(ResponsePayload::NodeDetails(Box::new(details)))
                    }
                    Err(code) => Err(code),
                },
                RequestMethod::EditProperty { id, name, value } => {
                    let original = self
                        .property_overrides
                        .get(&id)
                        .and_then(|overrides| overrides.get(&name))
                        .map(|entry| entry.original.clone())
                        .or_else(|| {
                            application
                                .devtools_node_details(id)
                                .ok()?
                                .properties
                                .into_iter()
                                .find(|property| property.name == name && property.editable)
                                .map(|property| property.value)
                        });
                    if let Some(original) = original
                        && application.devtools_edit_property(id, &name, &value)
                    {
                        self.property_overrides
                            .entry(id)
                            .or_default()
                            .insert(name, PropertyOverride { original });
                        Ok(ResponsePayload::Edited)
                    } else {
                        Err(ErrorCode::Unsupported)
                    }
                }
                RequestMethod::HighlightNode { window, id } => self
                    .resolve_window(application, window)
                    .ok_or(ErrorCode::UnknownId)
                    .and_then(|window| self.highlight_node(application, window, id))
                    .map(|()| ResponsePayload::Ok),
                RequestMethod::HighlightRect { window, rect } => match rect {
                    None => {
                        self.highlight_rect = None;
                        Ok(ResponsePayload::Ok)
                    }
                    Some(rect) if rect.iter().all(|value| value.is_finite()) => {
                        match self.resolve_window(application, window) {
                            Some(platform_window) => {
                                self.highlight_rect = Some((platform_window, rect));
                                Ok(ResponsePayload::Ok)
                            }
                            None => Err(ErrorCode::UnknownId),
                        }
                    }
                    Some(_) => Err(ErrorCode::InvalidRequest),
                },
                RequestMethod::GetRuntimeDiagnostics { window } => application
                    .devtools_runtime_diagnostics(window)
                    .map(|wire| ResponsePayload::RuntimeDiagnostics(Box::new(wire))),
                RequestMethod::GetSemanticsTree { window } => application
                    .devtools_semantics_tree(window)
                    .map(|(nodes, truncated)| ResponsePayload::SemanticsTree {
                        window,
                        nodes,
                        truncated,
                    }),
                RequestMethod::GetLayerTree { window } => application
                    .devtools_layer_tree(window)
                    .map(|(layers, truncated)| ResponsePayload::LayerTree {
                        window,
                        layers,
                        truncated,
                    }),
                RequestMethod::GetWorkCounts { window, limit } => application
                    .devtools_work_counts(window, limit as usize)
                    .map(|entries| ResponsePayload::WorkCounts { window, entries }),
                RequestMethod::SetDebugOption { name, enabled } => {
                    self.set_option(name, enabled);
                    Ok(ResponsePayload::Ok)
                }
                RequestMethod::SetAnimationSpeed { scale } => {
                    self.animation_speed = if scale.is_finite() {
                        scale.clamp(0., incular_widgets::internal::MAX_ANIMATION_TIME_SCALE)
                    } else {
                        1.
                    };
                    application.set_animation_time_scale(self.animation_speed);
                    Ok(ResponsePayload::AnimationSpeedSet(self.animation_speed()))
                }
                RequestMethod::SetProfilerMode { mode } => {
                    self.profiler_mode = mode;
                    application.set_profiler_mode(match mode {
                        DevtoolsProfilerMode::Basic => incular_runtime::ProfilerMode::Normal,
                        DevtoolsProfilerMode::Performance => {
                            incular_runtime::ProfilerMode::Diagnostic
                        }
                        DevtoolsProfilerMode::Deep => incular_runtime::ProfilerMode::Profiling,
                    });
                    Ok(ResponsePayload::ProfilerModeSet(mode))
                }
                RequestMethod::StartRecording => {
                    self.recording = true;
                    self.recorded_frames = 0;
                    Ok(ResponsePayload::RecordingStarted)
                }
                RequestMethod::StopRecording => {
                    self.recording = false;
                    Ok(ResponsePayload::RecordingStopped {
                        frames: self.recorded_frames,
                    })
                }
                RequestMethod::TakeMemorySnapshot { label } => Ok(ResponsePayload::MemorySnapshot(
                    Box::new(memory_snapshot(label, application, &renderer_memory())),
                )),
                RequestMethod::ListSignals => Ok(ResponsePayload::Signals {
                    signals: application.devtools_signals(),
                }),
                RequestMethod::GetSignalSubscribers { id } => {
                    Ok(ResponsePayload::SignalSubscribers {
                        subscribers: application.devtools_signal_subscribers(id),
                    })
                }
                RequestMethod::EditSignal { id, value } => {
                    if application.devtools_edit_signal(id, &value) {
                        Ok(ResponsePayload::Edited)
                    } else {
                        Err(incular_devtools_protocol::ErrorCode::Unsupported)
                    }
                }
                RequestMethod::ResetOverrides => {
                    self.revert_overrides(application);
                    Ok(ResponsePayload::OverridesReset)
                }
                _ => Err(incular_devtools_protocol::ErrorCode::Unsupported),
            };
            completion.complete(reply);
        }
        self.follow_service_extensions(application);
        self.settle_service_extensions();
        self.refresh_layout_bounds(application);
        self.refresh_auxiliary_overlays(application);
        if repaint_overlays {
            for window in application.active_window_ids() {
                if let Some(handle) = application.window_handle(window) {
                    let _ = handle.request_redraw();
                }
            }
        }
        agent.acknowledge_wake()
    }

    fn listen_to_service_events(&mut self, application: &mut incular_runtime::Application) {
        if self.service_events.is_some() {
            return;
        }
        let Some(telemetry) = self.agent.as_ref().map(|agent| agent.telemetry.clone()) else {
            return;
        };
        self.service_events = Some(application.on_service_event(move |event| {
            let _ = telemetry.try_push(TargetEvent::ServiceEvent {
                kind: event.kind.clone(),
                json: serde_json::Value::Object(event.data.clone()).to_string(),
            });
        }));
    }

    /// Answers the extension calls whose frame has been drawn.
    fn settle_service_extensions(&mut self) {
        let mut index = 0;
        while let Some((reply, _)) = self.pending_extensions.get(index) {
            let Some(result) = reply.result() else {
                index += 1;
                continue;
            };
            let (_, completion) = self.pending_extensions.swap_remove(index);
            completion.complete(Ok(match result {
                Ok(json) => ResponsePayload::ServiceExtension {
                    json: serde_json::Value::Object(json).to_string(),
                },
                Err(error) => ResponsePayload::Error {
                    code: match error {
                        incular_runtime::ServiceExtensionError::NotRegistered(_) => {
                            ErrorCode::Unsupported
                        }
                        _ => ErrorCode::InvalidRequest,
                    },
                    message: error.to_string(),
                },
            }));
        }
    }

    /// Starts or ends Select Widget mode when `inspector.show` changed.
    fn follow_service_extensions(&mut self, application: &incular_runtime::Application) {
        let show = application.debug_show_widget_inspector();
        if show == std::mem::replace(&mut self.extension_show, show) {
            return;
        }
        if show {
            self.begin_inspection(application.primary_window());
        } else if let Some(window) = self.select_window {
            self.cancel_inspection(window);
        }
    }

    fn reset_session(&mut self, application: &mut incular_runtime::Application) {
        self.automation.reset();
        self.service_events = None;
        self.pending_extensions.clear();
        self.select_window = None;
        self.hover = None;
        self.hover_content = None;
        self.hover_label = None;
        self.highlight = None;
        self.highlight_rect = None;
        self.options.clear();
        self.animation_speed = 1.0;
        application.set_animation_time_scale(1.0);
        self.profiler_mode = DevtoolsProfilerMode::Basic;
        application.set_profiler_mode(incular_runtime::ProfilerMode::Normal);
        self.recording = false;
        self.recorded_frames = 0;
        self.tree_subscriptions.clear();
        self.tree_cache.clear();
        self.last_tree_sample = None;
        self.deferred_tree_sample = None;
        self.reported_window_membership = None;
        self.inspected_layout = None;
        self.window_map.clear();
        self.layout_bounds.clear();
        self.hit_regions.clear();
        self.semantics_bounds.clear();
        self.scroll_viewports.clear();
        self.layer_bounds.clear();
        self.phase_counters.clear();
        self.phase_flashes.clear();
        self.repaint_rainbow.clear();
        self.frame_history.clear();
        self.revert_overrides(application);
    }

    fn revert_overrides(&mut self, application: &mut incular_runtime::Application) {
        for (id, overrides) in std::mem::take(&mut self.property_overrides) {
            for (name, property) in overrides {
                let _ = application.devtools_revert_property(id, &name, &property.original);
            }
        }
    }

    fn refresh_auxiliary_overlays(&mut self, application: &incular_runtime::Application) {
        self.hit_regions.clear();
        self.semantics_bounds.clear();
        self.scroll_viewports.clear();
        self.layer_bounds.clear();
        const LIMIT: usize = incular_widgets::devtools::MAX_OVERLAY_NODES;
        for window in application.active_window_ids() {
            if self.options.contains(&DebugOption::HitTestRegions) {
                self.hit_regions.insert(
                    window,
                    application.devtools_window_hit_regions(window, LIMIT),
                );
            }
            if self.options.contains(&DebugOption::SemanticsBounds) {
                self.semantics_bounds.insert(
                    window,
                    application.devtools_window_semantics_bounds(window, LIMIT),
                );
            }
            if self.options.contains(&DebugOption::ScrollViewports) {
                self.scroll_viewports.insert(
                    window,
                    application.devtools_window_scroll_viewports(window, LIMIT),
                );
            }
            if self.options.contains(&DebugOption::LayerBoundaries) {
                self.layer_bounds.insert(
                    window,
                    application.devtools_window_layer_bounds(window, LIMIT),
                );
            }
        }
    }

    fn refresh_layout_bounds(&mut self, application: &incular_runtime::Application) {
        let active = self.options.contains(&DebugOption::LayoutBoundsSubtree)
            || self.options.contains(&DebugOption::LayoutBoundsWholeWindow);
        if !active {
            self.layout_bounds.clear();
            return;
        }
        if self
            .last_layout_bounds_sample
            .is_some_and(|last| last.elapsed() < Duration::from_millis(125))
        {
            return;
        }
        self.last_layout_bounds_sample = Some(Instant::now());
        self.layout_bounds.clear();
        const LIMIT: usize = incular_widgets::devtools::MAX_OVERLAY_NODES;
        if self.options.contains(&DebugOption::LayoutBoundsWholeWindow) {
            for window in application.active_window_ids() {
                self.layout_bounds.insert(
                    window,
                    application.devtools_window_layout_bounds(window, LIMIT),
                );
            }
        } else if let Some(highlight) = &self.highlight
            && let Some(bounds) = application.devtools_window_node_subtree_layout_bounds(
                highlight.window,
                highlight.id,
                LIMIT,
            )
        {
            self.layout_bounds.insert(highlight.window, bounds);
        }
    }

    /// Selects or clears a highlight in the named target window.
    pub fn highlight_node(
        &mut self,
        application: &incular_runtime::Application,
        window: WindowId,
        id: Option<DevWidgetId>,
    ) -> Result<(), ErrorCode> {
        if let Some(id) = id {
            let highlight = Self::node_highlight(application, window, id)?;
            self.inspection_candidates.clear();
            self.inspection_candidate_window = None;
            self.highlight = Some(highlight);
        } else if self
            .highlight
            .as_ref()
            .is_some_and(|node| node.window == window)
        {
            self.highlight = None;
        }
        self.last_layout_bounds_sample = None;
        Ok(())
    }

    fn node_highlight(
        application: &incular_runtime::Application,
        window: WindowId,
        id: DevWidgetId,
    ) -> Result<NodeHighlight, ErrorCode> {
        let geometry = application
            .devtools_window_node_overlay_geometry(window, id)
            .ok_or(ErrorCode::UnknownId)?;
        let type_name = application
            .devtools_window_node_type_name(window, id)
            .ok_or(ErrorCode::UnknownId)?;
        Ok(NodeHighlight {
            window,
            id,
            geometry,
            label: chip_text(&type_name, geometry.bounds),
            type_name,
        })
    }

    fn refresh_highlight(&mut self, application: &incular_runtime::Application, window: WindowId) {
        let Some(node) = self.highlight.as_mut().filter(|node| node.window == window) else {
            return;
        };
        let Some(geometry) = application.devtools_window_node_overlay_geometry(window, node.id)
        else {
            self.highlight = None;
            self.last_layout_bounds_sample = None;
            return;
        };
        if [node.geometry.bounds[2], node.geometry.bounds[3]]
            != [geometry.bounds[2], geometry.bounds[3]]
        {
            node.label = chip_text(&node.type_name, geometry.bounds);
        }
        node.geometry = geometry;
    }

    /// Per-frame overlay maintenance for one window, run right after the
    /// retained frame and before the overlay is painted into it.
    /// Writes the memory report to stderr when `INCULAR_MEMORY_LOG` is set
    /// and its interval has passed. Checked once per presented frame; an
    /// idle application neither renders nor logs.
    pub fn log_memory(
        &mut self,
        application: &incular_runtime::Application,
        renderer_memory: &dyn Fn() -> RendererMemory,
    ) {
        let Some((interval, last)) = self.memory_log.as_mut() else {
            return;
        };
        let now = Instant::now();
        if last.is_some_and(|last| now.duration_since(last) < *interval) {
            return;
        }
        *last = Some(now);
        let snapshot = memory_snapshot("log".into(), application, &renderer_memory());
        eprintln!("{}", format_memory_report(&snapshot));
    }

    pub fn frame_update(
        &mut self,
        application: &incular_runtime::Application,
        window: incular_platform::WindowId,
    ) {
        if self.inspection_candidate_window == Some(window) {
            application.devtools_retain_live_candidates(window, &mut self.inspection_candidates);
            if self.inspection_candidates.is_empty() {
                self.inspection_candidate_window = None;
            }
        }
        self.settle_service_extensions();
        self.refresh_highlight(application, window);
        self.refresh_layout_bounds(application);
        self.refresh_auxiliary_overlays(application);
        self.refresh_phase_flashes(application, window);
    }

    fn refresh_phase_flashes(
        &mut self,
        application: &incular_runtime::Application,
        window: incular_platform::WindowId,
    ) {
        let flash_on = self.flashes_enabled();
        let rainbow_on = self.options.contains(&DebugOption::RepaintRainbow)
            || application.debug_repaint_rainbow_enabled();
        if !flash_on && !rainbow_on {
            self.phase_flashes.remove(&window);
            self.phase_counters.remove(&window);
            self.repaint_rainbow.remove(&window);
            return;
        }
        const LIMIT: usize = incular_widgets::devtools::MAX_OVERLAY_NODES;
        let now = Instant::now();
        let previous = self.phase_counters.entry(window).or_default();
        let flashes = self.phase_flashes.entry(window).or_default();
        let rainbow = self.repaint_rainbow.entry(window).or_default();
        let next = &mut self.phase_scratch;
        let live = &mut self.live_scratch;
        next.clear();
        live.clear();
        for node in application.devtools_window_phase_nodes(window, LIMIT) {
            let counters = [
                node.builds,
                node.layouts,
                node.paints,
                node.semantics,
                node.composites,
            ];
            live.insert(node.id);
            if let Some(before) = previous.get(&node.id) {
                let changed: [bool; 5] =
                    std::array::from_fn(|index| counters[index] > before[index]);
                if flash_on && changed.into_iter().any(|value| value) && flashes.len() < MAX_FLASHES
                {
                    let flash = flashes.entry(node.id).or_insert(Flash {
                        bounds: node.bounds,
                        started: [None; 5],
                    });
                    flash.bounds = node.bounds;
                    for (index, changed) in changed.into_iter().enumerate() {
                        if changed {
                            flash.started[index] = Some(now);
                        }
                    }
                }
                if rainbow_on && changed[2] {
                    let entry = rainbow.entry(node.id).or_insert(RainbowEntry {
                        bounds: node.bounds,
                        generation: u8::MAX,
                    });
                    entry.generation = entry.generation.wrapping_add(1);
                    entry.bounds = node.bounds;
                } else if let Some(entry) = rainbow.get_mut(&node.id) {
                    entry.bounds = node.bounds;
                }
            }
            next.insert(node.id, counters);
        }
        std::mem::swap(previous, next);
        rainbow.retain(|id, _| live.contains(id));
        flashes.retain(|id, flash| {
            live.contains(id)
                && flash
                    .started
                    .iter()
                    .flatten()
                    .any(|started| now.duration_since(*started) < FLASH_DURATION)
        });
    }

    fn flashes_enabled(&self) -> bool {
        PHASE_OPTIONS
            .into_iter()
            .any(|option| self.options.contains(&option))
            || self.options.contains(&DebugOption::FlashRebuilds)
    }

    /// True while a flash is still fading in `window`: the host must keep
    /// redrawing it so the fade completes even if the app goes idle.
    pub fn wants_redraw(&self, window: incular_platform::WindowId) -> bool {
        if !self.flashes_enabled() {
            return false;
        }
        let now = Instant::now();
        self.phase_flashes.get(&window).is_some_and(|flashes| {
            flashes.values().any(|flash| {
                flash
                    .started
                    .iter()
                    .flatten()
                    .any(|started| now.duration_since(*started) < FLASH_DURATION)
            })
        })
    }

    /// Records one presented frame for the performance overlay.
    pub fn record_frame_sample(&mut self, window: incular_platform::WindowId, sample: FrameSample) {
        let history = self.frame_history.entry(window).or_default();
        if history.len() == overlay::PERFORMANCE_HISTORY {
            history.pop_front();
        }
        history.push_back(sample);
    }

    /// Whether frame records go to a DevTools agent, so per-frame
    /// diagnostics such as draw attribution are worth collecting.
    #[must_use]
    pub const fn streams_frames(&self) -> bool {
        self.agent.is_some()
    }

    /// Streams one frame record to connected DevTools clients.
    #[must_use]
    pub fn push_frame(&self, event: TargetEvent) -> bool {
        if let Some(agent) = &self.agent {
            agent.telemetry.try_push(event)
        } else {
            false
        }
    }

    /// Activates bounded node timestamps only for an explicit Deep recording.
    pub fn begin_deep_frame(
        &self,
        application: &mut incular_runtime::Application,
        window: incular_platform::WindowId,
    ) {
        if self.recording && self.profiler_mode == DevtoolsProfilerMode::Deep {
            const MAX_EVENTS_PER_FRAME: usize = 4_096;
            application.devtools_begin_deep_trace(window, MAX_EVENTS_PER_FRAME);
        }
    }

    /// Returns whether this rendered frame belongs to the bounded recording.
    /// At 300 frames capture stops explicitly and a visible diagnostic is sent.
    pub fn note_recorded_frame(&mut self) -> bool {
        if !self.recording {
            return false;
        }
        self.recorded_frames = self.recorded_frames.saturating_add(1);
        if self.recorded_frames >= 300 {
            self.recording = false;
            let _ = self.push_frame(TargetEvent::Log {
                level: "info".into(),
                target: "incular::devtools".into(),
                message: "recording stopped: 300-frame limit reached".into(),
            });
        }
        true
    }

    pub fn deep_recording(&self) -> bool {
        self.profiler_mode == DevtoolsProfilerMode::Deep
            && (self.recording || self.recorded_frames == 300)
    }

    /// Draws the selected/hovered exact world bounds after the retained
    /// display list. This is a compositor-only debug adornment: it neither
    /// enters the widget tree nor changes its constraints, hit testing, or
    /// retained layout state.
    pub fn paint_overlay(
        &self,
        window: incular_platform::WindowId,
        window_size: incular_core::Size,
        list: &mut incular_rendering::DisplayList,
    ) {
        use overlay::{chrome_highlight, fill, inset, outline, with_alpha};
        let highlight = self.highlight.as_ref().filter(|node| node.window == window);
        // Adjacent Rect commands are consumed by the renderer's existing
        // rect-instance batch. This is one diagnostic display-list pass, not
        // a widget or a GPU pass per target node.
        if let Some(bounds) = self.layout_bounds.get(&window) {
            for &bounds in bounds {
                outline(
                    list,
                    bounds,
                    1.,
                    incular_core::Color::rgba(255, 172, 44, 150),
                );
            }
        }
        for (regions, color) in [
            (
                self.hit_regions.get(&window),
                incular_core::Color::rgba(72, 214, 164, 255),
            ),
            (
                self.semantics_bounds.get(&window),
                incular_core::Color::rgba(246, 214, 72, 255),
            ),
            (
                self.scroll_viewports.get(&window),
                incular_core::Color::rgba(65, 188, 246, 255),
            ),
            (
                self.layer_bounds.get(&window),
                incular_core::Color::rgba(190, 102, 246, 255),
            ),
        ] {
            for &bounds in regions.into_iter().flatten() {
                fill(list, bounds, with_alpha(color, 0.12));
                outline(list, bounds, 1., with_alpha(color, 0.7));
            }
        }
        if self.options.contains(&DebugOption::PaddingContent)
            && let Some(bounds) = highlight.and_then(|node| node.geometry.content_bounds)
        {
            outline(
                list,
                bounds,
                1.,
                incular_core::Color::rgba(62, 218, 142, 230),
            );
        }
        self.paint_flashes(window, list);
        // Entries exist only while the rainbow is on.
        if let Some(entries) = self.repaint_rainbow.get(&window) {
            for entry in entries.values() {
                if entry.generation == u8::MAX {
                    continue;
                }
                let color =
                    overlay::RAINBOW[usize::from(entry.generation) % overlay::RAINBOW.len()];
                outline(list, entry.bounds, 2., color);
            }
        }
        if self.options.contains(&DebugOption::Clips)
            && let Some(bounds) = highlight.and_then(|node| node.geometry.clip_bounds)
        {
            outline(
                list,
                bounds,
                2.,
                incular_core::Color::rgba(240, 72, 92, 220),
            );
        }
        if self.options.contains(&DebugOption::Baselines)
            && let Some(node) = highlight
            && let Some(y) = node.geometry.baseline_y
            && node.geometry.bounds[2] > 0.
        {
            let [x, _, width, _] = node.geometry.bounds;
            fill(
                list,
                [x, y, width, 1.],
                incular_core::Color::rgba(104, 232, 130, 180),
            );
        }
        if let Some((rect_window, bounds)) = self.highlight_rect
            && rect_window == window
        {
            chrome_highlight(list, bounds, None);
        }
        let picked = highlight
            .map(|node| {
                (
                    node.geometry.bounds,
                    node.geometry.content_bounds,
                    Some(node.label.as_str()),
                )
            })
            .or_else(|| {
                self.hover
                    .filter(|_| self.is_selecting(window))
                    .map(|(_, bounds)| (bounds, self.hover_content, self.hover_label.as_deref()))
            });
        if let Some((bounds, content, label)) = picked
            && bounds[2] > 0.
            && bounds[3] > 0.
        {
            chrome_highlight(list, bounds, content);
            if let Some(label) = label {
                overlay::label_chip(list, window_size, bounds, label);
            }
        }
        if self.options.contains(&DebugOption::PerformanceOverlay)
            && let Some(history) = self.frame_history.get(&window)
        {
            overlay::performance_overlay(list, window_size, history);
        }
        if self.is_selecting(window) {
            // The whole window is captured while picking; make that visible.
            let frame = [0., 0., window_size.width, window_size.height];
            outline(
                list,
                frame,
                3.,
                incular_core::Color::rgba(61, 133, 198, 235),
            );
            outline(
                list,
                inset(frame, 3.),
                1.,
                incular_core::Color::rgba(255, 255, 255, 120),
            );
        }
    }

    fn paint_flashes(
        &self,
        window: incular_platform::WindowId,
        list: &mut incular_rendering::DisplayList,
    ) {
        use overlay::{contains, fill, inset, outline, with_alpha};
        let Some(flashes) = self.phase_flashes.get(&window) else {
            return;
        };
        let now = Instant::now();
        let fade = |started: Option<Instant>| {
            started.and_then(|started| {
                let age = now.duration_since(started).as_secs_f32();
                let remaining = 1. - age / FLASH_DURATION.as_secs_f32();
                (remaining > 0.).then_some(remaining)
            })
        };
        for (index, option) in PHASE_OPTIONS.into_iter().enumerate() {
            let enabled = self.options.contains(&option)
                || (index == 0 && self.options.contains(&DebugOption::FlashRebuilds));
            if !enabled {
                continue;
            }
            let color = PHASE_COLORS[index];
            let alive: Vec<([f32; 4], f32)> = flashes
                .values()
                .filter_map(|flash| Some((flash.bounds, fade(flash.started[index])?)))
                .filter(|(bounds, _)| bounds[2] > 0. && bounds[3] > 0.)
                .collect();
            // Fill only the innermost changed elements: an ancestor that
            // merely re-laid out because a child changed would otherwise
            // wash the whole window. Every element keeps its own outline.
            const MAX_LEAF_TESTS: usize = 512;
            let leaf_tests = alive.len() <= MAX_LEAF_TESTS;
            for (position, &(bounds, fade)) in alive.iter().enumerate() {
                let is_leaf = !leaf_tests
                    || !alive.iter().enumerate().any(|(other, (inner, _))| {
                        other != position && contains(bounds, *inner) && *inner != bounds
                    });
                if is_leaf {
                    fill(list, bounds, with_alpha(color, 0.22 * fade));
                }
                // Later phases sit further inside so same-rect outlines stay visible.
                outline(
                    list,
                    inset(bounds, index as f32 * 2.),
                    2.,
                    with_alpha(color, 0.9 * fade),
                );
            }
        }
    }

    /// Samples subscribed trees at most four times per second. Alongside
    /// structural/configuration deltas, the single inspected node can report
    /// new layout details without adding geometry to every tree row.
    pub fn stream_tree_updates(&mut self, application: &incular_runtime::Application) {
        if self.tree_subscriptions.is_empty() {
            return;
        }
        let now = Instant::now();
        if let Some(next) = self
            .last_tree_sample
            .map(|last| last + TREE_SAMPLE_INTERVAL)
            && now < next
        {
            self.deferred_tree_sample = Some(next);
        } else {
            self.sample_trees(application, now);
        }
    }

    /// Publishes window membership changes and flushes one tree scan
    /// skipped by the redraw throttle. The runtime can
    /// go idle immediately after a resize, so do not wait for another frame
    /// to publish the final layout. This never schedules a redraw or polls
    /// again until a new frame defers another scan.
    pub fn flush_deferred_tree_updates(
        &mut self,
        application: &incular_runtime::Application,
        now: Instant,
    ) -> Option<Instant> {
        if let Some(reported) = self.reported_window_membership {
            let current = application.devtools_window_membership_revision();
            if reported != current && self.push_frame(TargetEvent::WindowsChanged) {
                self.remember_window_membership(application, current);
            }
        }
        let pending = self.deferred_tree_sample?;
        if now < pending {
            return Some(pending);
        }
        self.sample_trees(application, now);
        None
    }

    fn remember_window_membership(
        &mut self,
        application: &incular_runtime::Application,
        revision: u64,
    ) {
        if self.reported_window_membership == Some(revision) {
            return;
        }
        self.reported_window_membership = Some(revision);
        // A retired window may never redraw again. Discard its
        // retained tree cache on this idle-safe membership path.
        let live: std::collections::HashSet<_> = application
            .active_window_ids()
            .into_iter()
            .map(|id| DevWindowId::new(u64::from(id.index()) + 1, u64::from(id.generation())))
            .collect();
        self.window_map.retain(|id, _| live.contains(id));
        self.tree_subscriptions.retain(|id| live.contains(id));
        self.tree_cache.retain(|id, _| live.contains(id));
        if self
            .inspected_layout
            .as_ref()
            .is_some_and(|watch| !live.contains(&watch.window))
        {
            self.inspected_layout = None;
        }
    }

    fn sample_trees(&mut self, application: &incular_runtime::Application, now: Instant) {
        self.deferred_tree_sample = None;
        self.last_tree_sample = Some(now);
        let windows: Vec<_> = self.tree_subscriptions.iter().copied().collect();
        for window in windows {
            let Ok(snapshot) = application.devtools_widget_tree(window) else {
                self.tree_subscriptions.remove(&window);
                self.tree_cache.remove(&window);
                if self
                    .inspected_layout
                    .as_ref()
                    .is_some_and(|watch| watch.window == window)
                {
                    self.inspected_layout = None;
                }
                continue;
            };
            let next = tree_nodes_owned(snapshot);
            let mut changed_layout = None;
            if let Some(watch) = self
                .inspected_layout
                .as_ref()
                .filter(|watch| watch.window == window)
            {
                if !next.contains_key(&watch.id) {
                    self.inspected_layout = None;
                } else if let Some(state) = application.devtools_window_node_state(window, watch.id)
                    && watch.geometry_changed(&state)
                {
                    changed_layout = Some(InspectedLayout {
                        window,
                        id: watch.id,
                        state,
                    });
                }
            }
            let deltas = {
                let previous = self.tree_cache.entry(window).or_default();
                let mut deltas = Vec::new();
                for id in previous.keys().filter(|id| !next.contains_key(id)) {
                    deltas.push(TreeDelta::Remove { id: *id });
                }
                for (id, node) in &next {
                    match previous.get(id) {
                        None => deltas.push(TreeDelta::Insert {
                            node: Box::new(node.clone()),
                        }),
                        Some(old) if old != node => deltas.push(TreeDelta::Update {
                            node: Box::new(node.clone()),
                        }),
                        Some(_) => {}
                    }
                }
                // A descriptor insert/update already invalidates details.
                // Repeat it only if the selected geometry alone changed.
                if let Some(watch) = &changed_layout
                    && let Some(node) = next.get(&watch.id)
                    && previous.get(&watch.id) == Some(node)
                {
                    deltas.push(TreeDelta::Update {
                        node: Box::new(node.clone()),
                    });
                }
                deltas
            };
            if deltas.is_empty()
                || self.push_frame(TargetEvent::WidgetTreeDeltas {
                    window,
                    deltas,
                    tree_revision: self.frame_counter,
                })
            {
                self.tree_cache.insert(window, next);
                if changed_layout.is_some() {
                    self.inspected_layout = changed_layout;
                }
            }
        }
    }

    fn remember_tree(&mut self, window: DevWindowId, deltas: &[TreeDelta]) {
        self.tree_cache.insert(window, tree_nodes(deltas));
    }

    /// Emits user-driven widget selection during Select Widget mode.
    pub fn emit_selection(&mut self, window: incular_platform::WindowId, id: DevWidgetId) {
        let dev_window = self
            .window_map
            .iter()
            .find(|(_, platform)| **platform == window)
            .map(|(id, _)| *id);
        if let Some(dev_window) = dev_window {
            let _ = self.push_frame(TargetEvent::WidgetSelectedByUser {
                window: dev_window,
                id,
            });
        }
    }

    /// Routes one translated host input to Select Widget. Contacts carry
    /// their own positions and keep their input ownership through release.
    pub fn inspect_platform_input<'a>(
        &mut self,
        application: &incular_runtime::Application,
        window: WindowId,
        cursor: incular_core::Offset,
        moved: bool,
        events: impl IntoIterator<Item = &'a incular_platform::PlatformEvent>,
    ) -> bool {
        use incular_core::InputEvent;
        use incular_platform::PlatformEvent;

        if !self.captures_pointer(window) {
            return false;
        }
        let mut consumed = false;
        let mut saw_pointer = false;
        for event in events {
            let event = match event {
                PlatformEvent::Input(event) | PlatformEvent::InputAt { input: event, .. } => event,
                _ => continue,
            };
            let (pointer, button, phase, position) = match event {
                InputEvent::PointerWithMetadata {
                    pointer,
                    device,
                    kind,
                    buttons,
                    phase,
                    button,
                    position,
                    ..
                } => {
                    use incular_core::PointerDeviceKind;
                    // Some touch/pen adapters expose the held primary bit but
                    // not which button changed. Canonicalize only a confirmed
                    // sole primary contact, never an ambiguous mouse or barrel
                    // press. Keep the canonical button through its release.
                    let button = button.or_else(|| {
                        (*phase == PointerPhase::Down
                            && *buttons == PRIMARY_POINTER_BUTTON
                            && matches!(
                                kind,
                                PointerDeviceKind::Touch
                                    | PointerDeviceKind::Stylus
                                    | PointerDeviceKind::InvertedStylus
                            ))
                        .then_some(PRIMARY_POINTER_BUTTON)
                    });
                    (Some((*device, *pointer)), button, *phase, *position)
                }
                // The legacy input variants represent primary-only contacts;
                // unlike metadata-rich mouse input, no other button exists.
                InputEvent::PointerWithId {
                    pointer,
                    phase,
                    position,
                } => (
                    Some((0, *pointer)),
                    (*phase == PointerPhase::Down).then_some(PRIMARY_POINTER_BUTTON),
                    *phase,
                    *position,
                ),
                InputEvent::Pointer { phase, position } => (
                    Some((0, 0)),
                    (*phase == PointerPhase::Down).then_some(PRIMARY_POINTER_BUTTON),
                    *phase,
                    *position,
                ),
                InputEvent::Scroll { .. }
                | InputEvent::ScrollAt { .. }
                | InputEvent::PointerScroll(_)
                | InputEvent::TrackpadGesture(_)
                | InputEvent::PointerPanZoom(_) => {
                    consumed |= self.is_selecting(window);
                    continue;
                }
                _ => continue,
            };
            saw_pointer = true;
            consumed |= self.route_inspection_pointer(
                application,
                InspectionPress {
                    window,
                    pointer,
                    button,
                },
                phase,
                position,
                moved,
            );
        }
        if !saw_pointer && moved && self.is_selecting(window) {
            self.inspect_at(application, window, cursor, false);
            return true;
        }
        consumed
    }

    /// Routes the picker without a native contact identity. Real host input
    /// should use [Self::inspect_platform_input] for per-contact ownership.
    pub fn inspect_pointer(
        &mut self,
        application: &incular_runtime::Application,
        window: WindowId,
        point: incular_core::Offset,
        input: InspectInput,
    ) -> bool {
        let phase = if input.released {
            PointerPhase::Up
        } else if input.pressed {
            PointerPhase::Down
        } else {
            PointerPhase::Move
        };
        self.route_inspection_pointer(
            application,
            InspectionPress {
                window,
                pointer: None,
                button: Some(PRIMARY_POINTER_BUTTON),
            },
            phase,
            point,
            input.moved,
        )
    }

    fn route_inspection_pointer(
        &mut self,
        application: &incular_runtime::Application,
        press: InspectionPress,
        phase: PointerPhase,
        point: incular_core::Offset,
        moved: bool,
    ) -> bool {
        let same_contact = |entry: &InspectionPress| {
            entry.window == press.window && entry.pointer == press.pointer
        };
        let selecting = self.is_selecting(press.window);
        match phase {
            PointerPhase::Up | PointerPhase::Cancel => {
                // An unrelated release belongs to whatever received its
                // press, even if a different contact started inspection.
                let before = self.inspection_presses.len();
                self.inspection_presses.retain(|entry| {
                    !same_contact(entry)
                        || (phase == PointerPhase::Up
                            && press.button.is_some()
                            && entry.button != press.button)
                });
                before != self.inspection_presses.len()
            }
            PointerPhase::Down => {
                if self.inspection_presses.contains(&press) {
                    return true;
                }
                if !selecting {
                    return false;
                }
                // Empty and non-primary presses also need a balanced release.
                self.inspection_presses.push(press);
                if press.button == Some(PRIMARY_POINTER_BUTTON) {
                    self.inspect_at(application, press.window, point, true);
                }
                true
            }
            _ if selecting => {
                if moved {
                    self.inspect_at(application, press.window, point, false);
                }
                true
            }
            _ => self.inspection_presses.iter().any(same_contact),
        }
    }

    fn inspect_at(
        &mut self,
        application: &incular_runtime::Application,
        window: WindowId,
        point: incular_core::Offset,
        pressed: bool,
    ) {
        let target = if pressed {
            let candidates = application.devtools_inspector_candidates(window, point);
            self.inspection_candidates.clear();
            self.inspection_candidates
                .extend(candidates.iter().map(|(id, _)| *id));
            self.inspection_candidate_window = (!candidates.is_empty()).then_some(window);
            candidates.first().copied()
        } else {
            application.devtools_hit_test(window, point)
        };
        let Some((id, bounds)) = target else {
            self.clear_inspection_hover();
            return;
        };
        if pressed {
            // Commit the local selection even without an attached client.
            // Hover cleanup must not remove the selected widget.
            let Ok(highlight) = Self::node_highlight(application, window, id) else {
                self.clear_inspection_hover();
                return;
            };
            self.highlight = Some(highlight);
            self.last_layout_bounds_sample = None;
            self.clear_inspection_hover();
            self.emit_selection(window, id);
            self.select_window = None;
            return;
        }
        if self.hover != Some((id, bounds)) {
            self.hover_label = application
                .devtools_window_node_type_name(window, id)
                .map(|name| chip_text(&name, bounds));
        }
        self.note_hover(id, bounds);
        self.hover_content = application
            .devtools_window_node_overlay_geometry(window, id)
            .and_then(|geometry| geometry.content_bounds);
    }
}

/// Pointer facts about one translated native event, as needed by the picker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InspectInput {
    /// The cursor moved.
    pub moved: bool,
    /// The primary button went down.
    pub pressed: bool,
    /// Any button was released or the contact was cancelled.
    pub released: bool,
}

/// `TypeName  W x H`, as shown on the highlight chip.
fn chip_text(type_name: &str, [_, _, width, height]: [f32; 4]) -> String {
    format!("{type_name}  {} \u{d7} {}", width.round(), height.round())
}

fn tree_nodes(deltas: &[TreeDelta]) -> std::collections::HashMap<DevWidgetId, WidgetNode> {
    let mut nodes = std::collections::HashMap::new();
    for delta in deltas {
        if let TreeDelta::Snapshot {
            root, nodes: rest, ..
        } = delta
        {
            nodes.insert(root.id, (**root).clone());
            nodes.extend(rest.iter().cloned().map(|node| (node.id, node)));
        }
    }
    nodes
}

fn tree_nodes_owned(deltas: Vec<TreeDelta>) -> std::collections::HashMap<DevWidgetId, WidgetNode> {
    let mut nodes = std::collections::HashMap::new();
    for delta in deltas {
        if let TreeDelta::Snapshot {
            root, nodes: rest, ..
        } = delta
        {
            nodes.insert(root.id, *root);
            nodes.extend(rest.into_iter().map(|node| (node.id, node)));
        }
    }
    nodes
}

/// GPU-side memory of the host's renderers, gathered on demand for a memory
/// snapshot or the memory log.
#[derive(Clone, Debug, Default)]
pub struct RendererMemory {
    /// The device allocator's live allocations by label, when reported.
    pub allocator: Option<incular_wgpu::GpuAllocatorSummary>,
    /// Device caches shared by every window.
    pub shared: Vec<incular_wgpu::GpuMemoryEntry>,
    /// Per-window caches, summed over windows by name.
    pub retained: Vec<incular_wgpu::GpuMemoryEntry>,
    /// The largest retained layer textures across windows.
    pub layers: Vec<incular_wgpu::GpuMemoryEntry>,
    /// Decoded image pixels alive on the process heap.
    pub decoded_images: incular_wgpu::GpuMemoryEntry,
}

impl RendererMemory {
    /// How many layer textures a snapshot lists.
    pub const LAYER_LIMIT: usize = 24;

    /// The memory of the renderers that `surfaces` hold, which share `shared`.
    pub fn of_surfaces<'a>(
        shared: Option<&incular_wgpu::SharedGpuContext>,
        surfaces: impl Iterator<Item = &'a crate::HostSurface>,
    ) -> Self {
        let renderers: Vec<_> = surfaces
            .filter_map(crate::HostSurface::attached_renderer)
            .collect();
        Self::gather(shared, renderers.iter().map(|renderer| &**renderer))
    }

    /// Gathers the memory of `renderers`, which share `shared`.
    pub fn gather<'a>(
        shared: Option<&incular_wgpu::SharedGpuContext>,
        renderers: impl Iterator<Item = &'a incular_wgpu::WgpuRenderer>,
    ) -> Self {
        let mut retained: Vec<incular_wgpu::GpuMemoryEntry> = Vec::new();
        let mut layers = Vec::new();
        for renderer in renderers {
            for entry in renderer.memory_usage() {
                match retained.iter_mut().find(|sum| sum.name == entry.name) {
                    Some(sum) => {
                        sum.bytes += entry.bytes;
                        sum.count += entry.count;
                    }
                    None => retained.push(entry),
                }
            }
            layers.extend(renderer.retained_layer_textures(Self::LAYER_LIMIT));
        }
        retained.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
        layers.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
        layers.truncate(Self::LAYER_LIMIT);
        Self {
            allocator: shared.and_then(incular_wgpu::SharedGpuContext::allocator_summary),
            shared: shared
                .map(incular_wgpu::SharedGpuContext::shared_memory_usage)
                .unwrap_or_default(),
            retained,
            layers,
            decoded_images: incular_wgpu::live_decoded_images(),
        }
    }
}

/// Parses `INCULAR_MEMORY_LOG`: seconds between reports. Unset, empty,
/// zero or unparsable disables the log.
fn memory_log_interval(value: Option<&str>) -> Option<Duration> {
    let seconds = value?.trim().parse::<f64>().ok()?;
    Duration::try_from_secs_f64(seconds)
        .ok()
        .filter(|interval| !interval.is_zero())
}

/// One memory snapshot: framework inventories, process totals, and what
/// holds the memory by owner.
pub fn memory_snapshot(
    label: String,
    application: &incular_runtime::Application,
    renderer: &RendererMemory,
) -> MemorySnapshot {
    use incular_devtools_protocol::{MemoryBucket, memory_groups};
    let mut counts = application.devtools_resource_counts();
    let mut process = incular_devtools::process_memory();
    counts.rss_mb = (process.resident_bytes / (1024 * 1024)) as usize;
    if let Some(heap) = incular_core::memory::heap_stats() {
        process.heap_live_bytes = Some(heap.live_bytes);
        process.heap_peak_bytes = Some(heap.peak_bytes);
        process.heap_live_allocations = Some(heap.live_allocations);
    }
    if let Some(allocator) = &renderer.allocator {
        process.gpu_allocated_bytes = Some(allocator.allocated_bytes);
        process.gpu_reserved_bytes = Some(allocator.reserved_bytes);
        process.gpu_blocks = allocator.block_count;
    }
    let find = |entries: &[incular_wgpu::GpuMemoryEntry], name: &str| {
        entries
            .iter()
            .find(|entry| entry.name == name)
            .map_or((0, 0), |entry| (entry.bytes as usize, entry.count as usize))
    };
    counts.image_resources = find(&renderer.shared, "Image textures").1;
    counts.gradient_resources = find(&renderer.shared, "Gradient lookups").1;
    counts.glyph_atlas_pages = find(&renderer.shared, "Glyph atlas pages").1;
    counts.path_meshes = find(&renderer.retained, "Path meshes").1;
    counts.offscreen_bytes = find(&renderer.retained, "Retained layer groups").0;
    counts.effect_cached_bytes = find(&renderer.retained, "Retained effect results").0;
    let bucket = |group: &str, entry: &incular_wgpu::GpuMemoryEntry| MemoryBucket {
        group: group.to_owned(),
        name: entry.name.clone(),
        bytes: entry.bytes,
        count: entry.count,
    };
    let mut buckets = Vec::new();
    if let Some(allocator) = &renderer.allocator {
        buckets.extend(
            allocator
                .allocations
                .iter()
                .map(|entry| bucket(memory_groups::GPU_ALLOCATIONS, entry)),
        );
    }
    let mut caches: Vec<&incular_wgpu::GpuMemoryEntry> = renderer
        .shared
        .iter()
        .chain(&renderer.retained)
        .filter(|entry| !entry.name.ends_with("(CPU)"))
        .collect();
    caches.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
    buckets.extend(
        caches
            .into_iter()
            .map(|entry| bucket(memory_groups::RENDERER, entry)),
    );
    buckets.extend(
        renderer
            .layers
            .iter()
            .map(|entry| bucket(memory_groups::LAYERS, entry)),
    );
    let mut cpu: Vec<&incular_wgpu::GpuMemoryEntry> = renderer
        .retained
        .iter()
        .filter(|entry| entry.name.ends_with("(CPU)"))
        .chain((renderer.decoded_images.count > 0).then_some(&renderer.decoded_images))
        .collect();
    cpu.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
    buckets.extend(
        cpu.into_iter()
            .map(|entry| bucket(memory_groups::CPU, entry)),
    );
    MemorySnapshot {
        label,
        counts,
        process,
        buckets,
    }
}

/// A snapshot as the plain-text report `INCULAR_MEMORY_LOG` writes.
pub fn format_memory_report(snapshot: &MemorySnapshot) -> String {
    use std::fmt::Write as _;
    const MIB: f64 = 1024. * 1024.;
    let megabytes = |bytes: u64| bytes as f64 / MIB;
    let optional = |bytes: Option<u64>| {
        bytes.map_or_else(
            || "n/a".to_owned(),
            |bytes| format!("{:.1}", megabytes(bytes)),
        )
    };
    let process = &snapshot.process;
    let counts = &snapshot.counts;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "[incular memory] private {:.1} MiB, resident {:.1} MiB (peak {:.1}), heap {} MiB (peak {}), \
         GPU allocated {} MiB in {} MiB reserved ({} blocks)",
        megabytes(process.private_bytes),
        megabytes(process.resident_bytes),
        megabytes(process.peak_resident_bytes),
        optional(process.heap_live_bytes),
        optional(process.heap_peak_bytes),
        optional(process.gpu_allocated_bytes),
        optional(process.gpu_reserved_bytes),
        process.gpu_blocks,
    );
    let _ = writeln!(
        out,
        "[incular memory] elements {}, render objects {}, layers {}, semantics {}, signals {}, tasks {}",
        counts.elements,
        counts.render_objects,
        counts.layers,
        counts.semantics_nodes,
        counts.signals,
        counts.tasks_active,
    );
    let mut group = "";
    for bucket in &snapshot.buckets {
        if bucket.group != group {
            group = &bucket.group;
            let total: u64 = snapshot
                .buckets
                .iter()
                .filter(|other| other.group == group)
                .map(|other| other.bytes)
                .sum();
            let _ = writeln!(out, "[incular memory] {group}: {:.1} MiB", megabytes(total));
        }
        let _ = writeln!(
            out,
            "[incular memory]   {:>9.2} MiB  x{:<5} {}",
            megabytes(bucket.bytes),
            bucket.count,
            bucket.name,
        );
    }
    out.pop();
    out
}
