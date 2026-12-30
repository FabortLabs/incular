//! Work the user began, which goes on after they turn to another app.

use super::host::{BackgroundRequest, HOST};
use crate::device::{DeviceError, DeviceFuture, DeviceReply, MaybeSend, boxed, spawn};
use std::{
    fmt,
    future::{Future, poll_fn},
    pin::pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::Poll,
};

/// Does what the user just asked for, such as an upload, and keeps the app
/// going for it when they turn to another one. Call it while they use the app.
///
/// ```no_run
/// use incular_platform::{background, device::DeviceError};
///
/// # async fn upload(_photo: &str) -> Result<(), DeviceError> { Ok(()) }
/// # let photos = ["a", "b"];
/// # let _ =
/// background::finish("Uploading photos", move |work| async move {
///     for (index, photo) in photos.iter().enumerate() {
///         upload(photo).await?;
///         work.progress((index + 1) as f32 / photos.len() as f32);
///     }
///     Ok(())
/// });
/// ```
///
/// Phones show `title` and the progress meanwhile. Android has a notification,
/// and iOS shows an activity from version 26 on, where work that reports no
/// progress for a while is stopped.
///
/// Answers what `run` returns, also if nobody waits for it, or
/// [`DeviceError::Stopped`] when the user or the system stopped it, which drops
/// the future.
pub fn finish<T, F>(title: impl Into<String>, run: impl FnOnce(Work) -> F) -> DeviceFuture<T>
where
    T: Send + 'static,
    F: Future<Output = Result<T, DeviceError>> + MaybeSend + 'static,
{
    let (stop, stopped) = DeviceFuture::channel();
    let work = Work::new(title.into(), stop);
    let started = HOST.ask(|reply| BackgroundRequest::Finish {
        work: work.clone(),
        reply,
    });
    let run = boxed(run(work.clone()));
    let end = End(work);
    spawn(async move {
        let end = end;
        started.await?;
        let result = until(stopped, run)
            .await
            .unwrap_or(Err(DeviceError::Stopped));
        end.0.end(result.is_ok());
        result
    })
}

/// What `work` returns, or `None` once `stopped` has an answer.
pub(super) async fn until<T>(
    stopped: DeviceFuture<()>,
    work: impl Future<Output = T>,
) -> Option<T> {
    let (mut stopped, mut work) = (pin!(stopped), pin!(work));
    poll_fn(|context| {
        // First, so that work which never waits for long can be stopped.
        if stopped.as_mut().poll(context).is_ready() {
            return Poll::Ready(None);
        }
        work.as_mut().poll(context).map(Some)
    })
    .await
}

/// The way of [`finish`] to tell the user how far it is. For hosts, also what
/// to show and the way to stop it.
#[derive(Clone)]
pub struct Work(Arc<Shared>);

struct Shared {
    id: u64,
    title: String,
    state: Mutex<State>,
}

type Watcher = Arc<dyn Fn(&Work) + Send + Sync>;

struct State {
    /// In percent, which is as fine as anyone shows it.
    percent: Option<u8>,
    message: String,
    ended: Option<bool>,
    /// Dropping it stops the work.
    stop: Option<DeviceReply<()>>,
    watcher: Option<Watcher>,
}

impl Work {
    fn new(title: String, stop: DeviceReply<()>) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(1);
        Self(Arc::new(Shared {
            id: COUNT.fetch_add(1, Ordering::Relaxed),
            title,
            state: Mutex::new(State {
                percent: None,
                message: String::new(),
                ended: None,
                stop: Some(stop),
                watcher: None,
            }),
        }))
    }

    /// Shows how much is done, from 0 to 1. Cheap enough to call for each
    /// piece.
    pub fn progress(&self, done: f32) {
        // A cast takes NaN to 0.
        let percent = (done.clamp(0.0, 1.0) * 100.0) as u8;
        self.update(|state| state.percent.replace(percent) != Some(percent));
    }

    /// Shows a line under the title, such as "3 of 10".
    pub fn message(&self, message: impl Into<String>) {
        let message = message.into();
        self.update(|state| {
            let changed = state.message != message;
            state.message = message;
            changed
        });
    }

    /// Different for each piece of work while the app runs.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.0.id
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.0.title
    }

    /// The percentage that is done, once the work has said so.
    #[must_use]
    pub fn percent(&self) -> Option<u8> {
        self.lock().percent
    }

    /// The line to show under the title. It may be empty.
    #[must_use]
    pub fn line(&self) -> String {
        self.lock().message.clone()
    }

    /// Whether the work is over, and if so, whether it went well.
    #[must_use]
    pub fn ended(&self) -> Option<bool> {
        self.lock().ended
    }

    /// Stops the work, for hosts.
    pub fn stop(&self) {
        let stop = self.lock().stop.take();
        drop(stop);
    }

    /// Calls `watcher` after each change of the progress, the line or the end,
    /// on the thread of the work, for hosts. It is dropped after the end, and
    /// called at once if that has come.
    pub fn watch(&self, watcher: impl Fn(&Self) + Send + Sync + 'static) {
        let watcher: Watcher = Arc::new(watcher);
        let has_ended = {
            let mut state = self.lock();
            if state.ended.is_none() {
                state.watcher = Some(watcher.clone());
            }
            state.ended.is_some()
        };
        if has_ended {
            watcher(self);
        }
    }

    fn end(&self, went_well: bool) {
        self.update(|state| {
            let ends = state.ended.is_none();
            state.ended.get_or_insert(went_well);
            ends
        });
        // They may hold this.
        let (watcher, stop) = {
            let mut state = self.lock();
            (state.watcher.take(), state.stop.take())
        };
        drop((watcher, stop));
    }

    fn update(&self, change: impl FnOnce(&mut State) -> bool) {
        let watcher = {
            let mut state = self.lock();
            change(&mut state).then(|| state.watcher.clone()).flatten()
        };
        if let Some(watcher) = watcher {
            watcher(self);
        }
    }

    /// Watchers never run under the lock.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for Work {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Work")
            .field("id", &self.0.id)
            .field("title", &self.0.title)
            .finish_non_exhaustive()
    }
}

/// Ends the work also when its future is dropped or panics.
struct End(Work);

impl Drop for End {
    fn drop(&mut self) {
        self.0.end(false);
    }
}
