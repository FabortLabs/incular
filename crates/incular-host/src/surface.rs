//! One presented window: renderer, layout metrics and retry pacing.

use incular_core::compact_sort::CompactSort as _;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard};

#[cfg(not(target_arch = "wasm32"))]
use crate::compositor::{Completion, Compositor, CompositorLink};
use crate::{PresentationRetry, render_metrics};
use incular_core::time::{Duration, Instant};
use incular_platform::{PhysicalSize, WindowId, WindowMetrics};
use incular_rendering::DisplayList;
use incular_runtime::{Application, GpuSample, Screenshot};
use incular_wgpu::{
    CapturedFrame, DrawSource, FrameOutcome, GpuFrameTimings, PrefetchBudget, PresentGate,
    RenderStats, RendererError, WgpuRenderer,
};

/// One window's renderer, shared between the UI thread and the compositor
/// thread.
///
/// `None` once the owning surface dropped: queued frames find it empty and
/// are discarded, so the renderer never drops on the worker.
pub(crate) type RendererSlot = Arc<Mutex<Option<WgpuRenderer>>>;

/// Locks `slot`. A poisoned lock means a render panicked on the compositor
/// thread, which re-raises that panic when the shell drains completions.
pub(crate) fn lock(slot: &RendererSlot) -> MutexGuard<'_, Option<WgpuRenderer>> {
    slot.lock()
        .expect("renderer lock poisoned by a panic on the compositor thread")
}

/// Frames a threaded surface may have queued or presenting at once: one on
/// screen's way and one waiting behind it, as in Flutter's raster pipeline.
/// The UI thread builds no further frame until one of them settles, so
/// presentation still paces the application.
const PIPELINE_DEPTH: u8 = 2;

/// The renderer of one runtime window together with the metrics its content
/// was laid out for and the pacing of skipped presentations.
///
/// Keeping the three together lets [`Self::resize`] keep the surface size and
/// the reported metrics consistent, and lets [`Self::present`] settle pacing
/// and runtime bookkeeping in one place for every shell.
///
/// A surface presents either inline, blocking the caller until the frame is
/// on screen, or through a [`Compositor`] thread
/// ([`Self::threaded`]); there [`Self::present`] only queues the frame and
/// [`Self::settle`] completes the bookkeeping once it finished.
pub struct HostSurface {
    id: WindowId,
    renderer: RendererSlot,
    /// Whether `renderer` is filled, known without waiting for its lock.
    attached: bool,
    retry: PresentationRetry,
    metrics: WindowMetrics,
    #[cfg(not(target_arch = "wasm32"))]
    compositor: Option<CompositorLink>,
    /// Shared with the renderer of a threaded surface.
    gate: Option<Arc<PresentGate>>,
    animations_suspended: bool,
    requests: FrameRequests,
    clock: FrameClock,
    /// Copied into every frame's requests: see `set_draw_attribution`.
    draw_attribution: bool,
    in_flight: u8,
}

const MAX_INTERVAL: Duration = Duration::from_nanos(16_666_667);

#[derive(Default)]
struct FrameClock {
    previous_start: Option<Instant>,
    display_interval: Option<Duration>,
    first_input: Option<Instant>,
}

impl FrameClock {
    fn schedule(&mut self, started: Instant, now: Instant) -> (Option<Instant>, Duration) {
        // A foreign/future clock must not grant an unbounded time slice.
        let start = started.min(now);
        let observed = self
            .previous_start
            .replace(start)
            .map(|last| start.saturating_duration_since(last))
            .unwrap_or(MAX_INTERVAL)
            .clamp(Duration::from_millis(4), MAX_INTERVAL);
        let cadence = observed.min(self.display_interval.unwrap_or(MAX_INTERVAL));
        // Include dispatch, UI work and time in the compositor queue.
        // Reserve an eighth for host bookkeeping and jitter.
        let deadline = self
            .first_input
            .take()
            .unwrap_or(start)
            .min(start)
            .checked_add(cadence - cadence / 8);
        // Autonomous replay shares this clock, but never inherits an expired
        // speculative deadline or runs faster than the minimum interval.
        (deadline, cadence.max(Duration::from_millis(4)))
    }
}

/// What [`HostSurface::resize`] changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResizeOutcome {
    /// The logical metrics changed; the shell must publish them to the runtime.
    pub metrics_changed: bool,
    /// The surface has a usable size and pacing was reset, so the shell
    /// should request a frame now.
    pub redraw: bool,
}

/// The settled result of one presented frame.
#[derive(Debug)]
pub enum PresentOutcome {
    /// The frame reached the screen.
    Presented {
        /// What the renderer did for the frame.
        stats: RenderStats,
        /// The latest resolved GPU timing sample, when supported.
        gpu: Option<GpuFrameTimings>,
        /// The pictures that started the most draws, most first, while
        /// [`HostSurface::set_draw_attribution`] is on; empty otherwise.
        sources: Vec<DrawSource>,
    },
    /// The screen already showed this frame's scene; nothing was drawn.
    Unchanged,
    /// The renderer skipped the frame; pacing decides when to retry.
    Skipped,
    /// The renderer failed. The runtime simulation waiters were failed with
    /// the error and no automatic retry is armed.
    Failed(RendererError),
    /// The GPU device is gone, for this window and every other one that shares
    /// it. The shell must [`HostSurface::detach`] them all, let go of the
    /// [`SharedGpuContext`](incular_wgpu::SharedGpuContext), and
    /// [`HostSurface::attach`] renderers of a new one.
    DeviceLost,
    /// The frame was handed to the compositor thread. Its outcome arrives
    /// later through [`HostSurface::settle`].
    Queued,
}

/// Exclusive access to a surface's renderer. On a threaded surface, holding
/// it keeps the compositor thread from rendering this window.
pub struct RendererGuard<'a>(MutexGuard<'a, Option<WgpuRenderer>>);

impl Deref for RendererGuard<'_> {
    type Target = WgpuRenderer;

    fn deref(&self) -> &WgpuRenderer {
        self.0.as_ref().expect("a live surface keeps its renderer")
    }
}

impl DerefMut for RendererGuard<'_> {
    fn deref_mut(&mut self) -> &mut WgpuRenderer {
        self.0.as_mut().expect("a live surface keeps its renderer")
    }
}

/// A frame the renderer finished, with what must be read from the renderer
/// right after it (on whichever thread rendered it).
#[derive(Debug)]
pub(crate) struct Rendered {
    pub(crate) result: Result<FrameOutcome, RendererError>,
    gpu: Option<GpuFrameTimings>,
    capture: Option<Result<CapturedFrame, String>>,
    async_capture: Option<u64>,
    #[cfg(feature = "devtools")]
    automation_capture: Option<u64>,
    sources: Vec<DrawSource>,
}

/// What the shell asked of the next frame, applied by whichever thread
/// renders it so the UI thread never waits on the renderer for them.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FrameRequests {
    deadline: Option<Instant>,
    resize: Option<PhysicalSize>,
    capture: bool,
    async_capture: Option<u64>,
    #[cfg(feature = "devtools")]
    automation_capture: Option<u64>,
    present_unchanged: bool,
    draw_attribution: bool,
}

/// Renders one frame, honoring what was requested for it.
pub(crate) fn render_frame(
    renderer: &mut WgpuRenderer,
    list: &DisplayList,
    scale_factor: f64,
    requests: FrameRequests,
    pressure: Option<(&AtomicUsize, &AtomicUsize, usize)>,
) -> Rendered {
    if let Some(size) = requests.resize {
        renderer.resize(size);
    }
    if requests.capture {
        renderer.request_capture();
    }
    if requests.present_unchanged {
        renderer.forget_presented_scene();
    }
    renderer.set_draw_attribution(requests.draw_attribution);
    let mut budget = PrefetchBudget::until(requests.deadline.unwrap_or_else(Instant::now));
    if let Some((queued, generation, submitted)) = pressure {
        budget = budget
            .yield_to(queued)
            .yield_on_change(generation, submitted);
    }
    let result = renderer.render_with_budget(list, scale_factor, budget);
    // A frame that was not presented never reached the gate.
    if let Some(gate) = renderer.present_gate() {
        gate.open();
    }
    let presented = matches!(result, Ok(FrameOutcome::Presented(_)));
    Rendered {
        sources: if presented && requests.draw_attribution {
            top_draw_sources(renderer.draw_sources())
        } else {
            Vec::new()
        },
        gpu: presented.then(|| renderer.gpu_frame_timings()).flatten(),
        // Only a frame asked for a capture answers capture waiters: one already
        // in flight when the request came must leave them pending.
        #[cfg(feature = "devtools")]
        automation_capture: requests.automation_capture,
        async_capture: requests.async_capture,
        capture: (presented && requests.capture).then(|| {
            renderer
                .take_capture()
                .unwrap_or_else(|| Err("the renderer did not return a capture".into()))
        }),
        result,
    }
}

/// The most draw sources a frame reports.
const TOP_DRAW_SOURCES: usize = 8;

/// `sources` summed per picture, the [`TOP_DRAW_SOURCES`] that started
/// the most batches first.
fn top_draw_sources(sources: &[DrawSource]) -> Vec<DrawSource> {
    let mut top: Vec<DrawSource> = Vec::new();
    for source in sources {
        match top.iter_mut().find(|kept| kept.picture == source.picture) {
            Some(kept) => kept.batches = kept.batches.saturating_add(source.batches),
            None => top.push(*source),
        }
    }
    top.compact_sort_by_key(|source| std::cmp::Reverse(source.batches));
    top.truncate(TOP_DRAW_SOURCES);
    top
}

impl HostSurface {
    /// Wraps a renderer created for `id` at `metrics` that presents inline,
    /// on the thread that calls [`Self::present`].
    #[must_use]
    pub fn new(id: WindowId, renderer: WgpuRenderer, metrics: WindowMetrics) -> Self {
        Self {
            id,
            renderer: Arc::new(Mutex::new(Some(renderer))),
            attached: true,
            retry: PresentationRetry::new(),
            metrics,
            #[cfg(not(target_arch = "wasm32"))]
            compositor: None,
            gate: None,
            animations_suspended: false,
            requests: FrameRequests::default(),
            clock: FrameClock::default(),
            draw_attribution: false,
            in_flight: 0,
        }
    }

    /// Wraps a renderer created for `id` at `metrics` that presents on
    /// `compositor`'s thread.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn threaded(
        id: WindowId,
        renderer: WgpuRenderer,
        metrics: WindowMetrics,
        compositor: &Compositor,
    ) -> Self {
        let mut surface = Self::new(id, renderer, metrics);
        surface.compositor = Some(compositor.link());
        let gate = Arc::new(PresentGate::default());
        surface.renderer().set_present_gate(Arc::clone(&gate));
        surface.gate = Some(gate);
        surface
    }

    /// Holds back frames of this window that the compositor thread finishes
    /// while the gate is armed. `None` when the surface presents inline.
    #[must_use]
    pub const fn present_gate(&self) -> Option<&Arc<PresentGate>> {
        self.gate.as_ref()
    }

    /// The runtime window this surface presents.
    #[must_use]
    pub const fn id(&self) -> WindowId {
        self.id
    }

    /// The metrics the runtime lays this window out with.
    #[must_use]
    pub const fn metrics(&self) -> WindowMetrics {
        self.metrics
    }

    /// Locks the renderer. On a threaded surface this waits for a frame the
    /// compositor thread is rendering for this window, so keep per-frame
    /// paths on [`Self::idle_renderer`].
    ///
    /// # Panics
    ///
    /// Panics between [`Self::detach`] and [`Self::attach`]; use
    /// [`Self::attached_renderer`] where that can be.
    #[must_use]
    pub fn renderer(&self) -> RendererGuard<'_> {
        RendererGuard(lock(&self.renderer))
    }

    /// The renderer, unless [`Self::detach`] took it. Waits as
    /// [`Self::renderer`] does.
    #[must_use]
    pub fn attached_renderer(&self) -> Option<RendererGuard<'_>> {
        let slot = lock(&self.renderer);
        slot.is_some().then(|| RendererGuard(slot))
    }

    /// Whether the surface has a renderer: `false` from [`Self::detach`] to
    /// [`Self::attach`].
    #[must_use]
    pub const fn is_attached(&self) -> bool {
        self.attached
    }

    /// Drops the renderer and everything it holds of its device, after a
    /// device was lost. The window keeps its metrics and shows nothing new
    /// until [`Self::attach`]; frames still on their way are discarded.
    pub fn detach(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(link) = &mut self.compositor {
            link.cancel();
        }
        if let Some(gate) = &self.gate {
            gate.open();
        }
        // A new slot tells late completions apart from those of the next
        // renderer.
        let old = std::mem::take(&mut self.renderer);
        self.attached = false;
        self.requests.resize = None;
        self.in_flight = 0;
        // Here, on the owning thread, after the frame the compositor may be
        // rendering with it.
        let renderer = lock(&old).take();
        drop(renderer);
    }

    /// Presents with `renderer` from now on, in place of the one
    /// [`Self::detach`] dropped. The shell should request a frame.
    pub fn attach(&mut self, mut renderer: WgpuRenderer) {
        self.detach();
        if let Some(gate) = &self.gate {
            renderer.set_present_gate(Arc::clone(gate));
        }
        *lock(&self.renderer) = Some(renderer);
        self.attached = true;
        self.retry.note_recovered();
    }

    /// Whether `completion` is of a frame this surface still waits for, not
    /// of one it gave up with an earlier renderer.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn awaits(&self, completion: &Completion) -> bool {
        completion.renders_into(&self.renderer)
    }

    /// The renderer when no frame of this window is queued or presenting, so
    /// locking it never waits. Idle maintenance such as trimming uses this:
    /// a window with frames in flight is not idle.
    #[must_use]
    pub fn idle_renderer(&self) -> Option<RendererGuard<'_>> {
        if self.in_flight != 0 {
            return None;
        }
        let slot = self.renderer.try_lock().ok()?;
        slot.is_some().then(|| RendererGuard(slot))
    }

    /// Frames queued on the compositor thread or presenting there.
    #[must_use]
    pub const fn frames_in_flight(&self) -> u8 {
        self.in_flight
    }

    /// The presentation retry pacing.
    #[must_use]
    pub const fn retry(&self) -> &PresentationRetry {
        &self.retry
    }

    /// The presentation retry pacing, for shell maintenance passes.
    pub const fn retry_mut(&mut self) -> &mut PresentationRetry {
        &mut self.retry
    }

    /// Reads back the next presented frame for a pending simulation capture.
    pub const fn request_capture(&mut self) {
        self.requests.capture = true;
    }

    /// Presents the next frame even if the screen should already show its
    /// scene, for when the platform may have dropped the window's pixels.
    pub const fn forget_presented_scene(&mut self) {
        self.requests.present_unchanged = true;
    }

    /// Reports, with each presented frame, which pictures started the most
    /// draws ([`PresentOutcome::Presented`]'s `sources`). Diagnostics turn
    /// it on; it costs a little bookkeeping per picture while on.
    pub const fn set_draw_attribution(&mut self, enabled: bool) {
        self.draw_attribution = enabled;
    }

    /// Whether the shell may build a frame now. A threaded surface with a
    /// full pipeline answers `false`: the shell keeps the demand and asks
    /// again after [`Self::settle`].
    #[must_use]
    pub const fn ready_for_frame(&self) -> bool {
        self.in_flight < PIPELINE_DEPTH
    }

    /// Stop replaying timed scenes while a window cannot present. Resume
    /// only authorizes a *new* submission; a hidden scene is never revived.
    /// Ordinary UI frames (including explicit captures) remain available.
    pub fn suspend_animations(&mut self, suspended: bool) {
        self.animations_suspended = suspended;
        #[cfg(not(target_arch = "wasm32"))]
        if suspended && let Some(link) = &mut self.compositor {
            link.cancel();
        }
    }

    /// Applies a new native surface size and scale factor.
    pub fn resize(&mut self, size: PhysicalSize, scale_factor: f64) -> ResizeOutcome {
        self.requests.resize = None;
        let metrics = WindowMetrics::new(size, scale_factor);
        let metrics_changed = self.metrics != metrics;
        let mut slot = lock(&self.renderer);
        // Without a renderer, the next one is made at the new size.
        let surface_size_changed = slot
            .as_ref()
            .is_some_and(|renderer| renderer.physical_size() != size);
        if !metrics_changed && !surface_size_changed {
            return ResizeOutcome::default();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(link) = &mut self.compositor {
            link.cancel();
        }
        if surface_size_changed && let Some(renderer) = slot.as_mut() {
            renderer.resize(size);
        }
        drop(slot);
        self.apply_metrics(metrics)
    }

    /// Update layout immediately but configure the swapchain together with
    /// the first frame laid out for this size. A native size callback with a
    /// deadline must not block on the renderer lock behind an older frame.
    /// Repeated changes before the next submission keep only the latest size.
    pub fn resize_on_present(&mut self, size: PhysicalSize, scale_factor: f64) -> ResizeOutcome {
        let metrics = WindowMetrics::new(size, scale_factor);
        if self.metrics == metrics {
            return ResizeOutcome::default();
        }
        if self.metrics.physical_size != size && self.attached {
            self.requests.resize = Some(size);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(link) = &mut self.compositor {
            link.cancel();
        }
        self.apply_metrics(metrics)
    }

    fn apply_metrics(&mut self, metrics: WindowMetrics) -> ResizeOutcome {
        let metrics_changed = self.metrics != metrics;
        self.metrics = metrics;
        let redraw = !metrics.physical_size.is_zero();
        if redraw {
            // A usable size makes attempts useful again: clear any backoff
            // or dormancy so recovery is prompt.
            self.retry.note_recovered();
        }
        ResizeOutcome {
            metrics_changed,
            redraw,
        }
    }

    /// Bounds even the first frame after idle by the current display rate.
    /// Hosts without a monitor clock use observed starts only.
    pub fn set_refresh_rate_millihertz(&mut self, rate: Option<u32>) {
        self.clock.display_interval = rate
            .filter(|v| *v != 0)
            .map(|v| Duration::from_nanos(1_000_000_000_000 / u64::from(v)));
    }

    /// Yield an older speculative pass on the same worker before the UI
    /// starts a redraw. No paired release is needed if it produces no scene.
    pub fn begin_visible_work(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(link) = &self.compositor {
            link.begin_visible_work();
        }
    }

    /// Include the oldest input in this burst in the next frame's budget.
    /// This hint never requests a frame or bypasses presentation backoff.
    pub fn note_input_at(&mut self, now: Instant) {
        self.begin_visible_work();
        self.clock.first_input.get_or_insert(now);
    }

    /// Presents `list`. An inline surface renders it now and settles pacing,
    /// presentation, render metrics and simulation captures with the
    /// runtime; a threaded surface queues it and answers
    /// [`PresentOutcome::Queued`], leaving that to [`Self::settle`].
    pub fn present(&mut self, application: &mut Application, list: DisplayList) -> PresentOutcome {
        self.present_at(application, list, Instant::now())
    }

    /// Presents a frame whose UI work began at `started`. An observed shorter
    /// frame interval tightens the default 60 Hz budget; never extrapolate
    /// a long idle gap into a long speculative pass. A late frame still
    /// presents normally, but defers optional resource preparation.
    pub fn present_at(
        &mut self,
        application: &mut Application,
        list: DisplayList,
        started: Instant,
    ) -> PresentOutcome {
        if !self.is_attached() {
            return self.settle_lost(application);
        }
        let mut requests = std::mem::take(&mut self.requests);
        let now = Instant::now();
        let (deadline, cadence) = self.clock.schedule(started, now);
        #[cfg(target_arch = "wasm32")]
        let _ = cadence;
        requests.deadline = deadline;
        #[cfg(feature = "devtools")]
        if requests.capture && application.automation_capture_pending(self.id) {
            // The retained display list has been built. Capture authorization
            // must travel with this precise submission through the pipeline.
            requests.automation_capture = application.prepare_automation_capture(self.id);
            requests.capture = requests.automation_capture.is_some()
                || application.local_simulation_capture_pending(self.id);
        }
        if requests.capture {
            requests.async_capture = application.prepare_async_simulation_capture(self.id);
            // Host simulation waiters should receive the readback promptly.
            requests.deadline = None;
        }
        requests.draw_attribution = self.draw_attribution;
        #[cfg(not(target_arch = "wasm32"))]
        let list = match &mut self.compositor {
            Some(compositor) => match compositor.submit(
                self.id,
                &self.renderer,
                list,
                self.metrics.scale_factor,
                requests,
                (!self.animations_suspended).then_some(cadence),
            ) {
                Ok(()) => {
                    self.in_flight += 1;
                    return PresentOutcome::Queued;
                }
                // The worker is gone; it re-raises its panic when the shell
                // drains completions. Present this frame inline meanwhile.
                Err(list) => list,
            },
            None => list,
        };
        let rendered = render_frame(
            &mut self.renderer(),
            &list,
            self.metrics.scale_factor,
            requests,
            None,
        );
        self.settle_rendered(application, rendered)
    }

    /// Settles a frame the compositor thread finished for this surface. The
    /// pipeline has room again, so the shell should request a frame if the
    /// application still wants one.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn settle(
        &mut self,
        application: &mut Application,
        completion: Completion,
    ) -> PresentOutcome {
        debug_assert_eq!(
            completion.window(),
            self.id,
            "completion for another window"
        );
        if !self.awaits(&completion) {
            return PresentOutcome::Skipped;
        }
        if completion.is_replay_failure() {
            // No UI frame, profiling record or simulation waiter belongs to
            // a replay. Only pacing/error reporting belongs to the shell.
            return match completion.into_rendered().result {
                Err(RendererError::DeviceLost) => PresentOutcome::DeviceLost,
                Ok(outcome) => {
                    self.retry.note_outcome(&outcome, Instant::now());
                    PresentOutcome::Skipped
                }
                Err(error) => {
                    self.retry.note_failed();
                    PresentOutcome::Failed(error)
                }
            };
        }
        self.in_flight = self.in_flight.saturating_sub(1);
        self.settle_rendered(application, completion.into_rendered())
    }

    /// Settles a frame that no device was left to draw. Like a skipped one it
    /// leaves simulation waiters pending: the next renderer answers them.
    fn settle_lost(&mut self, application: &mut Application) -> PresentOutcome {
        application.note_presented(self.id, false);
        application.note_render_metrics(self.id, Default::default(), None);
        application.complete_simulation_frame(self.id, false, None);
        PresentOutcome::DeviceLost
    }

    fn settle_rendered(
        &mut self,
        application: &mut Application,
        rendered: Rendered,
    ) -> PresentOutcome {
        let id = self.id;
        match rendered.result {
            Ok(outcome) => {
                // Settle pacing first: skips arm a deadline (or park dormant)
                // instead of requesting an immediate redraw, so no path can
                // spin an unrestricted cycle.
                self.retry.note_outcome(&outcome, Instant::now());
                let stats = match outcome {
                    FrameOutcome::Presented(stats) => stats,
                    FrameOutcome::Unchanged => {
                        // The window shows the requested scene: settle the
                        // frame as presented, with no render work to report.
                        application.note_presented(id, true);
                        application.note_render_metrics(id, Default::default(), None);
                        application.complete_simulation_frame(id, true, None);
                        return PresentOutcome::Unchanged;
                    }
                    FrameOutcome::Skipped(_) => {
                        // Skipped attempts record no presentation and an empty
                        // metrics sample; simulator waiters stay pending for
                        // the armed attempt.
                        application.note_presented(id, false);
                        application.note_render_metrics(id, Default::default(), None);
                        application.complete_simulation_frame(id, false, None);
                        return PresentOutcome::Skipped;
                    }
                };
                application.note_presented(id, true);
                let gpu = rendered.gpu;
                let sample = gpu.map(|timing| GpuSample {
                    supported: true,
                    frame: timing.frame,
                    main_pass_us: timing.main_pass_us,
                });
                application.note_render_metrics(id, render_metrics(&stats), sample);
                let mut capture = rendered.capture.map(|result| {
                    result.and_then(|frame| {
                        Screenshot::from_rgba8(frame.width, frame.height, frame.rgba8)
                            .map_err(|error| error.to_string())
                    })
                });
                application.complete_async_simulation_capture(
                    id,
                    rendered.async_capture,
                    &mut capture,
                );
                #[cfg(feature = "devtools")]
                application.complete_simulation_capture_frame(
                    id,
                    true,
                    capture,
                    rendered.automation_capture,
                );
                #[cfg(not(feature = "devtools"))]
                application.complete_simulation_frame(id, true, capture);
                // Presented frames never re-request: the next frame comes from
                // normal application demand.
                PresentOutcome::Presented {
                    stats,
                    gpu,
                    sources: rendered.sources,
                }
            }
            Err(RendererError::DeviceLost) => self.settle_lost(application),
            Err(error) => {
                if matches!(error, RendererError::OutOfMemory) {
                    application.fail_simulation_frame(id, "renderer stopped: out of GPU memory");
                } else {
                    application.fail_simulation_frame(id, error.to_string());
                    // Terminal failure, not a skippable attempt: drop any armed
                    // retry so the same content is not re-attempted
                    // automatically. Later demand re-renders from idle.
                    self.retry.note_failed();
                }
                PresentOutcome::Failed(error)
            }
        }
    }
}

impl Drop for HostSurface {
    fn drop(&mut self) {
        self.suspend_animations(true);
        // Drop the renderer here, on the owning thread, after any frame the
        // compositor is rendering for it; frames still queued find the slot
        // empty and are discarded.
        let renderer = match self.renderer.lock() {
            Ok(mut slot) => slot.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        drop(renderer);
    }
}

impl incular_wgpu::ReclaimStaleTextures for HostSurface {
    /// Reclaims through the renderer lock, so the maintenance pass that
    /// visits every surface still runs on the owning thread.
    fn reclaim_stale_textures(&mut self) -> usize {
        self.attached_renderer()
            .map_or(0, |mut renderer| renderer.reclaim_stale_textures())
    }
}

#[cfg(test)]
#[path = "../tests/unit/surface.rs"]
mod tests;
