//! What a system does for the scheduler, and the way of the app's calls to it.

use super::{Capabilities, Schedule, Work, scheduler};
use crate::device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost};
use incular_core::time::SystemTime;

/// What an application asks of its host.
#[derive(Debug)]
pub enum BackgroundRequest {
    /// To answer before the handler returns.
    Capabilities { reply: DeviceReply<Capabilities> },
    Schedule {
        schedule: Schedule,
        reply: DeviceReply<()>,
    },
    Cancel {
        name: String,
        reply: DeviceReply<()>,
    },
    /// Runs the task at once, and answers when it has ended.
    RunNow {
        name: String,
        reply: DeviceReply<()>,
    },
    /// Work has begun. Answering starts it, and an error ends it.
    Finish { work: Work, reply: DeviceReply<()> },
}

/// Who starts tasks when their time comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    /// The scheduler, for as long as the app runs.
    App,
    /// The system, which calls [`run_task`](super::run_task) or
    /// [`run_due`](super::run_due).
    System,
}

/// The state of the device that tasks may wait for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conditions {
    pub network: bool,
    pub charging: bool,
}

/// A task with a schedule, for a host to arrange.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Waiting {
    pub schedule: Schedule,
    /// Not before this.
    pub due: SystemTime,
    /// It runs now, and gets a new time after that. Leave what the system has
    /// for it alone.
    pub running: bool,
}

/// Keeps other processes and pages of the app from running a task until it is
/// dropped.
pub type TaskLock = Box<dyn Send>;

/// A system's part in background work, for shells. Calls come from any thread.
pub trait BackgroundHost: Send + Sync {
    /// Everything that [`save`](Self::save) kept, also in earlier runs of the
    /// app.
    fn load(&self) -> DeviceFuture<Vec<String>>;

    /// Keeps `record` under the name of its task, or forgets it for `None`.
    fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()>;

    /// Answers `None` when another process or page of the app runs `name` now.
    fn lock(&self, name: &str) -> DeviceFuture<Option<TaskLock>>;

    /// Not asked for tasks that the system starts by name.
    fn conditions(&self) -> Conditions;

    /// Has the system start the app for `tasks`, which are all there are, in
    /// place of what it had for earlier ones. Called after each change.
    ///
    /// # Errors
    ///
    /// Why the system refuses, for whoever schedules.
    fn arrange(&self, _tasks: &[Waiting]) -> Result<(), DeviceError> {
        Ok(())
    }

    /// Keeps the app going until `work` ends, and shows its progress, both of
    /// which [`Work::watch`] reports.
    ///
    /// # Errors
    ///
    /// What the app has to change first. The work does not start then.
    fn finish(&self, _work: &Work) -> Result<(), DeviceError> {
        Ok(())
    }

    /// Tells the developer that a task failed.
    fn report(&self, name: &str, error: &str) {
        eprintln!("Incular: the background task {name:?} failed: {error}");
    }
}

pub(super) static HOST: DeviceHost<BackgroundRequest> = DeviceHost::new();

/// Installs the system's background work, for shells, in place of any earlier.
/// Tasks from earlier runs of the app go on from here.
pub fn install_host(capabilities: Capabilities, clock: Clock, host: impl BackgroundHost + 'static) {
    scheduler::install(capabilities, clock, host);
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::background::{self, BackgroundRequest};
///
/// let _background = background::fake(|request| match request {
///     BackgroundRequest::Capabilities { reply } => {
///         reply.send(Ok(background::Capabilities::default()));
///     }
///     BackgroundRequest::Schedule { schedule, reply } => {
///         println!("{} runs every {:?}", schedule.name, schedule.every);
///         reply.send(Ok(()));
///     }
///     BackgroundRequest::Cancel { reply, .. }
///     | BackgroundRequest::RunNow { reply, .. } => reply.send(Ok(())),
///     // The user leaves, and the system stops it.
///     BackgroundRequest::Finish { work, reply } => {
///         reply.send(Ok(()));
///         work.stop();
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(BackgroundRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
