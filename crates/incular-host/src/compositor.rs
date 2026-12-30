//! The compositor thread: renders and presents every threaded window off the
//! UI thread.
//!
//! Presenting blocks until the swapchain hands back an image, which on a
//! vsync-paced surface is most of a frame. A shell that presents inline
//! spends that wait on the UI thread, where input, layout and the next
//! frame's build could run instead. A [`Compositor`] owns one worker thread
//! that renders queued frames in submission order, so the UI thread only
//! hands over a finished [`DisplayList`] and later settles the result.
//! The latest retained list can keep moving while the UI is busy. Only
//! explicit, self-contained timed slots participate; wgpu samples their
//! original clocks and curves. The worker never runs application callbacks.
//!
//! Each [`HostSurface`](crate::HostSurface) keeps its renderer in a shared
//! slot. The worker locks a window's slot only while rendering one of its
//! frames; the UI thread locks it for resizes, trimming, reclamation and
//! diagnostics. The renderer is always dropped on the UI thread: a closing
//! surface empties its slot, and frames still queued for it are discarded.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::JoinHandle;

use incular_core::time::{Duration, Instant};
use incular_platform::WindowId;
use incular_rendering::DisplayList;
use incular_wgpu::FrameOutcome;

use crate::surface::{FrameRequests, Rendered, RendererSlot, lock, render_frame};

/// Environment variable that turns the compositor thread off when set to
/// `0`, `false` or `off`; see [`Compositor::from_env`].
pub const COMPOSITOR_THREAD_ENV: &str = "INCULAR_COMPOSITOR_THREAD";

struct Job {
    window: WindowId,
    slot: RendererSlot,
    list: DisplayList,
    scale_factor: f64,
    requests: FrameRequests,
    submitted: usize,
    replay: Option<Replay>,
}

/// One revocable lease for a surface's latest submitted timed scene. A
/// replacement revokes it at enqueue, not when the worker gets to the job.
struct Replay {
    current: Arc<AtomicBool>,
    cadence: Duration,
    due: Instant,
}

impl Job {
    fn current(&self) -> bool {
        self.replay
            .as_ref()
            .is_some_and(|r| r.current.load(Ordering::Acquire))
    }

    fn reschedule(&mut self, sample_lower_bound: Instant, first: bool, delegated: bool) -> bool {
        let Some(replay) = &mut self.replay else {
            return false;
        };
        let Some(table) = self.list.slot_table() else {
            return false;
        };
        // Use a lower bound on the render sample. A slow acquire may
        // straddle the end: wgpu then recognizes the at-rest revision as
        // Unchanged. Never replay missed intermediate frames in a burst.
        // Give a healthy UI a small submission margin before taking over;
        // ordinary frame jitter should not double the presentation rate.
        let interval = if first {
            replay.cadence + replay.cadence / 4
        } else {
            replay.cadence
        };
        // DirectComposition samples every intermediate position. Wake once
        // to reclaim the animation surface and render the exact endpoint.
        let next = if delegated {
            table
                .animations_end()
                .filter(|end| *end > sample_lower_bound)
        } else {
            table.next_animation_tick(sample_lower_bound, interval)
        };
        let Some(next) = next else {
            return false;
        };
        // The deadline is measured from the last draw start. A render
        // taking the whole interval already provided the pacing.
        replay.due = next;
        true
    }
}

/// Ordinary submissions remain FIFO. Alternate a due replay and a waiting
/// submission under sustained load; oldest deadline first across surfaces.
/// The channel wakes a sleeping worker on replacement, suspension or close.
#[derive(Default)]
struct Schedule {
    timed: Vec<Job>,
    prefer_submission: bool,
}

impl Schedule {
    fn next(
        &mut self,
        queue: &Receiver<Option<Job>>,
        listening: &AtomicBool,
    ) -> Option<(Job, bool)> {
        loop {
            if listening.load(Ordering::Acquire) {
                self.timed.retain(Job::current);
            } else {
                self.timed.clear();
            }
            let earliest = self
                .timed
                .iter()
                .enumerate()
                .min_by_key(|(_, job)| job.replay.as_ref().unwrap().due);
            let message = if let Some((index, job)) = earliest {
                let due = job.replay.as_ref().unwrap().due;
                let wait = due.saturating_duration_since(Instant::now());
                if wait.is_zero() && !self.prefer_submission {
                    self.prefer_submission = true;
                    return Some((self.timed.remove(index), true));
                }
                match queue.recv_timeout(wait) {
                    Ok(message) => message,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.prefer_submission = false;
                        continue;
                    }
                }
            } else {
                queue.recv().ok()?
            };
            self.prefer_submission = false;
            if let Some(job) = message {
                return Some((job, false));
            }
        }
    }
}

/// A frame the compositor thread finished, waiting to be settled by its
/// window's [`HostSurface::settle`](crate::HostSurface::settle).
pub struct Completion {
    window: WindowId,
    /// Compared only: the surface empties a slot before giving it up.
    slot: RendererSlot,
    rendered: Rendered,
    replay_failure: Option<Arc<AtomicBool>>,
}

impl std::fmt::Debug for Completion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Completion")
            .field("window", &self.window)
            .field("rendered", &self.rendered)
            .field("replay_failure", &self.replay_failure)
            .finish_non_exhaustive()
    }
}

impl Completion {
    /// The runtime window the frame belongs to.
    #[must_use]
    pub const fn window(&self) -> WindowId {
        self.window
    }

    /// A failed autonomous presentation has no corresponding UI frame.
    /// Successful autonomous presentations do not enqueue completions.
    #[must_use]
    pub fn is_replay_failure(&self) -> bool {
        self.replay_failure.is_some()
    }

    pub(crate) fn renders_into(&self, slot: &RendererSlot) -> bool {
        Arc::ptr_eq(&self.slot, slot)
    }

    pub(crate) fn into_rendered(self) -> Rendered {
        self.rendered
    }
}

/// Renders queued frames for every threaded window on one worker thread.
///
/// Create one per event loop and hand it to
/// [`HostSurface::threaded`](crate::HostSurface::threaded). After each
/// finished UI frame or replay failure the worker schedules a wake (shared
/// by a burst with [`Self::from_env_coalesced`]); the shell then drains
/// [`Self::take_completion`] on its UI thread and passes each completion to
/// its window's surface.
///
/// The worker runs until the compositor and every threaded surface dropped,
/// finishing the frames already queued.
pub struct Compositor {
    jobs: CompositorLink,
    completions: Receiver<Completion>,
    pending: Option<Arc<AtomicBool>>,
    listening: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

// Do not join in Drop. The compositor can be released from a wake callback,
// or the UI may be shutting down while the callback is posting to that UI.
// Dropping the last sender disconnects the worker even during a long delay.
impl Drop for Compositor {
    fn drop(&mut self) {
        // Existing surfaces may still hold links. Disarm autonomous
        // deadlines even when no further submission will arrive.
        self.listening.store(false, Ordering::Release);
        let _ = self.jobs.sender.send(None);
    }
}

impl std::fmt::Debug for Compositor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Compositor").finish_non_exhaustive()
    }
}

/// Calls the wake callback when the worker exits, including by panic, so a
/// shell waiting on completions learns that none will come.
struct WakeOnExit<W: Fn()>(W);

impl<W: Fn()> Drop for WakeOnExit<W> {
    fn drop(&mut self) {
        (self.0)();
    }
}

impl Compositor {
    /// Starts the worker thread. `wake` runs on the worker after every
    /// finished UI frame or replay failure and must only schedule work on
    /// the UI thread, such as posting an event-loop event.
    ///
    /// # Errors
    ///
    /// Returns the operating system's error when the thread cannot start.
    pub fn new(wake: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        Self::start(wake, false)
    }

    fn start(wake: impl Fn() + Send + 'static, coalesce: bool) -> std::io::Result<Self> {
        let pending = coalesce.then(|| Arc::new(AtomicBool::new(false)));
        let posted = pending.clone();
        let (jobs, queue) = mpsc::channel::<Option<Job>>();
        let (done, completions) = mpsc::channel();
        let listening = Arc::new(AtomicBool::new(true));
        let owner = Arc::clone(&listening);
        let jobs = CompositorLink {
            sender: jobs,
            lease: None,
            queued: Arc::new(AtomicUsize::new(0)),
            generation: Arc::new(AtomicUsize::new(0)),
        };
        let queued = Arc::clone(&jobs.queued);
        let generation = Arc::clone(&jobs.generation);
        let worker = std::thread::Builder::new()
            .name("incular-compositor".into())
            .spawn(move || {
                let wake = WakeOnExit(wake);
                // Drop the sender before the exit wake, including on unwind:
                // a shell that immediately drains must see disconnection.
                let finished = done;
                let mut schedule = Schedule::default();
                while let Some((mut job, replay)) = schedule.next(&queue, &owner) {
                    // The active job no longer competes with itself. Count
                    // all windows and retire even jobs for closed surfaces.
                    if !replay {
                        queued.fetch_sub(1, Ordering::Relaxed);
                    }
                    let sample_lower_bound;
                    let (rendered, delegated) = {
                        let mut slot = lock(&job.slot);
                        let Some(renderer) = slot.as_mut() else {
                            // The surface closed after queueing this frame.
                            continue;
                        };
                        if replay && (!job.current() || !owner.load(Ordering::Acquire)) {
                            continue;
                        }
                        sample_lower_bound = Instant::now();
                        let rendered = render_frame(
                            renderer,
                            &job.list,
                            job.scale_factor,
                            job.requests,
                            Some((&queued, &generation, job.submitted)),
                        );
                        (rendered, renderer.native_animation_delegated())
                    };
                    let success = matches!(
                        &rendered.result,
                        Ok(FrameOutcome::Presented(_) | FrameOutcome::Unchanged)
                    );
                    let completion = Completion {
                        window: job.window,
                        slot: Arc::clone(&job.slot),
                        rendered,
                        replay_failure: if replay && !success {
                            job.replay.as_ref().map(|r| r.current.clone())
                        } else {
                            None
                        },
                    };
                    if success
                        && job.current()
                        && job.reschedule(sample_lower_bound, !replay, delegated)
                    {
                        // Never repeat UI captures, exposure requests, or
                        // speculative preparation on autonomous ticks.
                        job.requests = FrameRequests::default();
                        schedule.timed.push(job);
                    }
                    if replay && success {
                        continue;
                    }
                    if finished.send(completion).is_err() {
                        break;
                    }
                    // Publish first. Even a suppressed post releases this
                    // send to the UI thread's drain-to-empty handshake.
                    if posted
                        .as_ref()
                        .is_none_or(|flag| !flag.swap(true, Ordering::Release))
                    {
                        (wake.0)();
                    }
                }
            })?;
        Ok(Self {
            jobs,
            completions,
            pending,
            listening,
            worker: Some(worker),
        })
    }

    /// Starts a compositor unless [`COMPOSITOR_THREAD_ENV`] turns it off.
    ///
    /// Returns `None` when presentation should stay on the UI thread: the
    /// variable is `0`, `false` or `off`, or the thread could not start (the
    /// shell then presents inline, as it would without a compositor).
    #[must_use]
    pub fn from_env(wake: impl Fn() + Send + 'static) -> Option<Self> {
        Self::configured(wake, false)
    }

    /// Like [`Self::from_env`], but one event can cover multiple completions.
    /// The callback must schedule a UI drain that calls [`Self::take_completion`]
    /// until it returns `None`, even when the first result is for a closed
    /// window. A new burst then schedules its own event.
    #[must_use]
    pub fn from_env_coalesced(wake: impl Fn() + Send + 'static) -> Option<Self> {
        Self::configured(wake, true)
    }

    fn configured(wake: impl Fn() + Send + 'static, coalesce: bool) -> Option<Self> {
        let disabled = std::env::var(COMPOSITOR_THREAD_ENV).is_ok_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "off"
            )
        });
        if disabled {
            return None;
        }
        match Self::start(wake, coalesce) {
            Ok(compositor) => Some(compositor),
            Err(error) => {
                incular_core::console_error!(
                    "Incular: presenting on the UI thread; compositor thread failed: {error}"
                );
                None
            }
        }
    }

    /// Takes the next finished frame, in the order frames were queued.
    ///
    /// # Panics
    ///
    /// Re-raises a panic from the worker thread, which is a renderer bug.
    pub fn take_completion(&mut self) -> Option<Completion> {
        self.receive(None)
    }

    /// Like [`Self::take_completion`], but allow a native resize handler to
    /// wait for presentation until an absolute deadline. Completions for
    /// other windows must still be settled in order. A timeout leaves the
    /// frame in the pipeline for the ordinary event-loop wake.
    ///
    /// # Panics
    ///
    /// Re-raises a panic from the worker thread.
    pub fn wait_for_completion(&mut self, deadline: Instant) -> Option<Completion> {
        self.receive(Some(deadline))
    }

    fn receive(&mut self, deadline: Option<Instant>) -> Option<Completion> {
        loop {
            if deadline.is_some_and(|end| Instant::now() >= end) {
                return None;
            }
            let mut next = self.completions.try_recv();
            if matches!(next, Err(TryRecvError::Empty))
                && let Some(pending) = &self.pending
                && pending.swap(false, Ordering::Acquire)
            {
                // A send between the empty read and rearming could have
                // suppressed its wake. Recheck after acquiring that send;
                // a later publisher sees false and posts its own event.
                next = self.completions.try_recv();
            }
            if matches!(next, Err(TryRecvError::Empty))
                && let Some(end) = deadline
            {
                let remaining = end.checked_duration_since(Instant::now())?;
                next = match self.completions.recv_timeout(remaining) {
                    Ok(frame) => Ok(frame),
                    Err(RecvTimeoutError::Timeout) => return None,
                    Err(RecvTimeoutError::Disconnected) => Err(TryRecvError::Disconnected),
                };
            }
            if let Ok(completion) = &next
                && completion
                    .replay_failure
                    .as_ref()
                    .is_some_and(|lease| !lease.load(Ordering::Acquire))
            {
                continue;
            }
            return match next {
                Ok(completion) => Some(completion),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    if let Some(worker) = self.worker.take()
                        && worker.thread().id() != std::thread::current().id()
                        && let Err(panic) = worker.join()
                    {
                        std::panic::resume_unwind(panic);
                    }
                    None
                }
            };
        }
    }

    pub(crate) fn link(&self) -> CompositorLink {
        self.jobs.clone()
    }
}

/// A surface's handle for queueing frames on a [`Compositor`].
#[derive(Clone)]
pub(crate) struct CompositorLink {
    sender: Sender<Option<Job>>,
    lease: Option<Arc<AtomicBool>>,
    queued: Arc<AtomicUsize>,
    generation: Arc<AtomicUsize>,
}

impl CompositorLink {
    pub(crate) fn cancel(&mut self) {
        if let Some(lease) = self.lease.take() {
            lease.store(false, Ordering::Release);
            let _ = self.sender.send(None);
        }
    }

    pub(crate) fn begin_visible_work(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn submit(
        &mut self,
        window: WindowId,
        slot: &RendererSlot,
        list: DisplayList,
        scale_factor: f64,
        requests: FrameRequests,
        cadence: Option<Duration>,
    ) -> Result<(), DisplayList> {
        if let Some(previous) = self.lease.take() {
            previous.store(false, Ordering::Release);
        }
        let replay = cadence.and_then(|cadence| {
            let table = list.slot_table()?;
            let now = Instant::now();
            // A layer image may change underneath a stable list. Require
            // a self-contained retained revision and explicit timing.
            if list.revision().is_none() || list.has_layer_images() || !table.is_animating(now) {
                return None;
            }
            let current = Arc::new(AtomicBool::new(true));
            self.lease = Some(current.clone());
            Some(Replay {
                current,
                cadence,
                due: now,
            })
        });
        // Publish the hint before send so a fast receiver cannot decrement
        // first. The channel synchronizes the jobs, not this advisory count.
        self.queued.fetch_add(1, Ordering::Relaxed);
        self.sender
            .send(Some(Job {
                replay,
                window,
                slot: Arc::clone(slot),
                submitted: self.generation.load(Ordering::Relaxed),
                list,
                scale_factor,
                requests,
            }))
            .map_err(|error| {
                self.queued.fetch_sub(1, Ordering::Relaxed);
                error.0.expect("submitted a frame").list
            })
    }
}

#[cfg(test)]
#[path = "../tests/unit/compositor.rs"]
mod tests;
