//! The compositor thread: renders and presents every threaded window off the
//! UI thread.
//!
//! Presenting blocks until the swapchain hands back an image, which on a
//! vsync-paced surface is most of a frame. A shell that presents inline
//! spends that wait on the UI thread, where input, layout and the next
//! frame's build could run instead. A [`Compositor`] owns one worker thread
//! that renders queued frames in submission order, so the UI thread only
//! hands over a finished [`DisplayList`] and later settles the result.
//!
//! Each [`HostSurface`](crate::HostSurface) keeps its renderer in a shared
//! slot. The worker locks a window's slot only while rendering one of its
//! frames; the UI thread locks it for resizes, trimming, reclamation and
//! diagnostics. The renderer is always dropped on the UI thread: a closing
//! surface empties its slot, and frames still queued for it are discarded.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;

use incular_platform::WindowId;
use incular_rendering::DisplayList;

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
}

/// A frame the compositor thread finished, waiting to be settled by its
/// window's [`HostSurface::settle`](crate::HostSurface::settle).
#[derive(Debug)]
pub struct Completion {
    window: WindowId,
    rendered: Rendered,
}

impl Completion {
    /// The runtime window the frame belongs to.
    #[must_use]
    pub const fn window(&self) -> WindowId {
        self.window
    }

    pub(crate) fn into_rendered(self) -> Rendered {
        self.rendered
    }
}

/// Renders queued frames for every threaded window on one worker thread.
///
/// Create one per event loop and hand it to
/// [`HostSurface::threaded`](crate::HostSurface::threaded). After each
/// finished frame the worker schedules a wake (shared by a burst with
/// [`Self::from_env_coalesced`]); the shell then drains
/// [`Self::take_completion`] on its UI thread and passes each completion to
/// its window's surface.
///
/// The worker runs until the compositor and every threaded surface dropped,
/// finishing the frames already queued.
pub struct Compositor {
    jobs: CompositorLink,
    completions: Receiver<Completion>,
    pending: Option<Arc<AtomicBool>>,
    worker: Option<JoinHandle<()>>,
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
    /// finished frame and must only schedule work on the UI thread, such as
    /// posting an event-loop event.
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
        let (jobs, queue) = mpsc::channel::<Job>();
        let (done, completions) = mpsc::channel();
        let jobs = CompositorLink {
            sender: jobs,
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
                for job in queue {
                    // The active job no longer competes with itself. Count
                    // all windows and retire even jobs for closed surfaces.
                    queued.fetch_sub(1, Ordering::Relaxed);
                    let rendered = {
                        let mut slot = lock(&job.slot);
                        let Some(renderer) = slot.as_mut() else {
                            // The surface closed after queueing this frame.
                            continue;
                        };
                        render_frame(
                            renderer,
                            &job.list,
                            job.scale_factor,
                            job.requests,
                            Some((&queued, &generation, job.submitted)),
                        )
                    };
                    let completion = Completion {
                        window: job.window,
                        rendered,
                    };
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
                eprintln!(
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
        match next {
            Ok(completion) => Some(completion),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                if let Some(worker) = self.worker.take()
                    && let Err(panic) = worker.join()
                {
                    std::panic::resume_unwind(panic);
                }
                None
            }
        }
    }

    pub(crate) fn link(&self) -> CompositorLink {
        self.jobs.clone()
    }
}

/// A surface's handle for queueing frames on a [`Compositor`].
#[derive(Clone)]
pub(crate) struct CompositorLink {
    sender: Sender<Job>,
    queued: Arc<AtomicUsize>,
    generation: Arc<AtomicUsize>,
}

impl CompositorLink {
    pub(crate) fn begin_visible_work(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn submit(
        &self,
        window: WindowId,
        slot: &RendererSlot,
        list: DisplayList,
        scale_factor: f64,
        requests: FrameRequests,
    ) -> Result<(), DisplayList> {
        // Publish the hint before send so a fast receiver cannot decrement
        // first. The channel synchronizes the jobs, not this advisory count.
        self.queued.fetch_add(1, Ordering::Relaxed);
        self.sender
            .send(Job {
                window,
                slot: Arc::clone(slot),
                submitted: self.generation.load(Ordering::Relaxed),
                list,
                scale_factor,
                requests,
            })
            .map_err(|error| {
                self.queued.fetch_sub(1, Ordering::Relaxed);
                error.0.list
            })
    }
}
