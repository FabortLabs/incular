//! Work that goes on without the user: tasks that run at times the system
//! picks, also while the app is closed where it can start the app, and work the
//! user began that ends after they left.
//!
//! ```no_run
//! use incular_platform::{background::{self, Schedule}, device::DeviceError};
//! use std::time::Duration;
//!
//! async fn sync() -> Result<(), DeviceError> {
//!     Ok(())
//! }
//!
//! // Before the application runs: the system may start it only for the task.
//! background::register("sync", |_task| sync());
//! # let _ =
//! background::schedule(Schedule::new("sync").every(Duration::from_hours(6)).needs_network());
//! ```
//!
//! `tasks = true` and `finish = true` under `[background]` in `Incular.toml`
//! declare the two for phones. Other systems need neither.

mod files;
mod finish;
mod host;
mod scheduler;

#[cfg(not(target_arch = "wasm32"))]
pub use files::{FileStore, is_online};
pub use finish::{Work, finish};
pub use host::{
    BackgroundHost, BackgroundRequest, Clock, Conditions, TaskLock, Waiting, fake, install_host,
};
pub use scheduler::{check, run_due, run_task, stop_all, stop_task};

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, MaybeSend, SpawnedFuture, boxed},
};
use host::HOST;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt::Display,
    future::Future,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
    time::Duration,
};

/// What this system can do in the background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether the system starts the app for a task after it has ended.
    /// Everywhere else tasks run while the app is open, and those whose time
    /// has passed when it opens again.
    pub closed: CapabilitySupport,
    /// Whether a task can wait for [a network](Schedule::needs_network).
    pub network: CapabilitySupport,
    /// Whether a task can wait for [a charger](Schedule::needs_charging).
    pub charging: CapabilitySupport,
    /// Whether what [`finish`] does goes on until it is done once the user has
    /// turned to another app. iOS has this from version 26 on; before, it
    /// leaves the work about half a minute.
    pub finish: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(support: CapabilitySupport) -> Self {
        Self {
            closed: support,
            network: support,
            charging: support,
            finish: support,
        }
    }

    #[must_use]
    pub const fn closed(mut self, support: CapabilitySupport) -> Self {
        self.closed = support;
        self
    }

    #[must_use]
    pub const fn network(mut self, support: CapabilitySupport) -> Self {
        self.network = support;
        self
    }

    #[must_use]
    pub const fn charging(mut self, support: CapabilitySupport) -> Self {
        self.charging = support;
        self
    }

    #[must_use]
    pub const fn finish(mut self, support: CapabilitySupport) -> Self {
        self.finish = support;
        self
    }
}

/// What this system can do in the background. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| BackgroundRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// One run of a [registered](register) task.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Task {
    /// The name it is registered with.
    pub name: String,
    /// How many runs before this one failed or were stopped, since the last
    /// that did not.
    pub failures: u32,
}

type Runner = Arc<dyn Fn(Task) -> SpawnedFuture<Result<(), String>> + Send + Sync>;

static TASKS: Mutex<BTreeMap<String, Runner>> = Mutex::new(BTreeMap::new());

/// Nothing of the app runs under the lock.
fn tasks() -> MutexGuard<'static, BTreeMap<String, Runner>> {
    TASKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says what the task `name` does, in place of an earlier one with this name.
/// Call it in `main` before `incular::run`: the system may start the app only
/// for the task, without a window, and `run` then looks for it.
///
/// An error makes it run again after a while, each time a longer one. A system
/// that needs its time back stops a task by dropping its future, which counts
/// as an error too, and so does an app that ends or crashes meanwhile. So a task
/// may start over: have it save as it goes, and do no harm twice. It never runs
/// twice at the same time.
///
/// Phones leave a task some minutes, and iOS half a minute if it needs neither
/// a network nor a charger.
pub fn register<F, E>(name: impl Into<String>, run: impl Fn(Task) -> F + Send + Sync + 'static)
where
    F: Future<Output = Result<(), E>> + MaybeSend + 'static,
    E: Display,
{
    let runner: Runner = Arc::new(move |task| {
        let run = run(task);
        boxed(async move { run.await.map_err(|error| error.to_string()) })
    });
    let earlier = tasks().insert(name.into(), runner);
    drop(earlier);
}

/// When a [registered](register) task runs; see [`schedule`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
#[must_use = "nothing runs before `schedule`"]
pub struct Schedule {
    pub name: String,
    pub every: Option<Duration>,
    pub after: Option<Duration>,
    pub network: bool,
    pub charging: bool,
}

impl Schedule {
    /// Runs the task `name` once, as soon as the system lets it.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            every: None,
            after: None,
            network: false,
            charging: false,
        }
    }

    /// Runs it again and again, about `interval` after the last time. The first
    /// time comes after one interval too, unless [`after`](Self::after) says
    /// otherwise.
    ///
    /// This is the shortest time between two runs. Phones wait for a moment
    /// that suits them, some hours later for an app that is seldom used, and
    /// iOS takes no interval below about 15 minutes.
    pub fn every(mut self, interval: Duration) -> Self {
        self.every = Some(interval);
        self
    }

    /// Waits at least `delay` before the first time.
    pub fn after(mut self, delay: Duration) -> Self {
        self.after = Some(delay);
        self
    }

    /// Runs only while the device has a network.
    pub fn needs_network(mut self) -> Self {
        self.network = true;
        self
    }

    /// Runs only while the device is on a charger, for work that takes long.
    /// Desktops without a battery always are.
    pub fn needs_charging(mut self) -> Self {
        self.charging = true;
        self
    }

    fn check(&self) -> Result<(), DeviceError> {
        let problem = if self.name.is_empty() || self.name.contains(char::is_control) {
            format!("{:?} cannot be the name of a task", self.name)
        } else if self.every.is_some_and(|every| every.is_zero()) {
            format!("the task {:?} needs an interval above 0", self.name)
        } else {
            return Ok(());
        };
        Err(DeviceError::Platform {
            code: 0,
            message: problem,
        })
    }
}

/// Has a [registered](register) task run as `schedule` says, from now on and
/// in later runs of the app, until [`cancel`]. Call it at each start of the
/// app: a schedule that is the same as before changes nothing, and another one
/// with the same name takes its place. One that runs once is over after that,
/// so the same call runs it again. Made during the run, it has another follow
/// once that one has succeeded.
///
/// Answers when the system knows, or:
///
/// - [`DeviceError::Unsupported`] when the system cannot tell what the task
///   needs: see [`capabilities`].
/// - [`DeviceError::Platform`] when no task has the name.
///
/// A schedule of a task that the app no longer registers is forgotten.
pub fn schedule(schedule: Schedule) -> DeviceFuture<()> {
    if let Err(error) = schedule.check() {
        return DeviceFuture::ready(Err(error));
    }
    HOST.ask(|reply| BackgroundRequest::Schedule { schedule, reply })
}

/// Ends the schedule of the task `name`, and stops it if it runs. It is no
/// error if there is none.
pub fn cancel(name: impl Into<String>) -> DeviceFuture<()> {
    let name = name.into();
    HOST.ask(|reply| BackgroundRequest::Cancel { name, reply })
}

/// Runs the task `name` now, whatever its schedule. For trying it out, and for a
/// button such as "Sync now". If it runs already, this waits for the end of that
/// run instead of starting another. The schedule stays as it is, except that a
/// time which passes meanwhile counts as done.
///
/// Answers what went wrong as [`DeviceError::Platform`], and
/// [`DeviceError::Busy`] when another page or process of the app runs it.
pub fn run_now(name: impl Into<String>) -> DeviceFuture<()> {
    let name = name.into();
    if !is_registered(&name) {
        return DeviceFuture::ready(Err(unknown_task(&name)));
    }
    HOST.ask(|reply| BackgroundRequest::RunNow { name, reply })
}

fn is_registered(name: &str) -> bool {
    tasks().contains_key(name)
}

fn start(name: &str, failures: u32) -> Result<SpawnedFuture<Result<(), String>>, DeviceError> {
    let runner = tasks().get(name).cloned();
    let runner = runner.ok_or_else(|| unknown_task(name))?;
    Ok(runner(Task {
        name: name.to_owned(),
        failures,
    }))
}

fn unknown_task(name: &str) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: format!(
            "no task is named {name:?}: call `background::register` in `main`, before `incular::run`"
        ),
    }
}
