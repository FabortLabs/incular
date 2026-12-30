//! Keeps the schedules of an app and runs its tasks when their time comes, the
//! same way on every system. One task, the [`Scheduler`], owns all of it and
//! takes one [`Command`] after the other.

use super::{
    BackgroundHost, BackgroundRequest, Capabilities, Clock, Conditions, Schedule, TaskLock,
    Waiting, finish::until, host::HOST, is_registered, start, unknown_task,
};
use crate::{
    CapabilitySupport,
    device::{
        DeviceError, DeviceEventSender, DeviceEvents, DeviceFuture, DeviceHost, DeviceReply, spawn,
    },
};
use futures_core::Stream as _;
use incular_core::time::{Duration, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    future::{Future as _, poll_fn},
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::Poll,
};

/// How long to wait before a task that failed runs again: the first time, and
/// at most. The same as Android's.
const RETRY: Duration = Duration::from_secs(30);
const LONGEST_RETRY: Duration = Duration::from_hours(5);
/// When to look again for a network, a charger or a lock.
const RECHECK: Duration = Duration::from_mins(1);
/// Timers stand still while a computer sleeps, so none is longer.
const LONGEST_SLEEP: Duration = Duration::from_mins(15);

/// What the system tells the scheduler, and what its tasks do.
enum Command {
    Schedule {
        schedule: Schedule,
        reply: DeviceReply<()>,
    },
    Cancel {
        name: String,
        reply: DeviceReply<()>,
    },
    Run {
        name: String,
        reply: DeviceReply<()>,
    },
    RunDue {
        reply: DeviceReply<()>,
    },
    /// All for `None`.
    Stop {
        name: Option<String>,
    },
    Check,
    Ended {
        name: String,
        /// `None` for a task that was stopped or panicked.
        result: Option<Result<(), String>>,
        /// Kept until the scheduler has noted the end.
        lock: Option<TaskLock>,
    },
}

static SYSTEM: DeviceHost<Command> = DeviceHost::new();

/// Runs the task `name` for the system, which waited for what it needs. Answers
/// once it has ended and the next time is [arranged](BackgroundHost::arrange),
/// with what went wrong. A task without a schedule does not run, and answers at
/// once.
pub fn run_task(name: impl Into<String>) -> DeviceFuture<()> {
    let name = name.into();
    SYSTEM.ask(|reply| Command::Run { name, reply })
}

/// Runs the tasks whose time has passed, for systems that start the app without
/// saying what for. Answers when no task runs any more.
pub fn run_due() -> DeviceFuture<()> {
    SYSTEM.ask(|reply| Command::RunDue { reply })
}

/// Stops the task `name` if it runs, because the system wants its time back.
pub fn stop_task(name: impl Into<String>) {
    let name = Some(name.into());
    SYSTEM.send(Command::Stop { name });
}

/// Stops all tasks that run.
pub fn stop_all() {
    SYSTEM.send(Command::Stop { name: None });
}

/// Looks at once for tasks that can run now, such as after the network came
/// back or the app came to the front. Otherwise that takes up to a minute.
pub fn check() {
    // Shells call this often, and an app without tasks needs no scheduler.
    if !super::tasks().is_empty() {
        SYSTEM.send(Command::Check);
    }
}

pub(super) fn install(
    capabilities: Capabilities,
    clock: Clock,
    host: impl BackgroundHost + 'static,
) {
    let (sender, commands) = DeviceEvents::channel(usize::MAX);
    let shared = Arc::new(Shared {
        host,
        sender,
        commands: Mutex::new(Some(commands)),
    });
    let app = shared.clone();
    HOST.install(move |request| match request {
        BackgroundRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        BackgroundRequest::Schedule { schedule, reply } => {
            let unsupported = |needed, support| needed && support == CapabilitySupport::Unsupported;
            if !is_registered(&schedule.name) {
                reply.send(Err(unknown_task(&schedule.name)));
            } else if unsupported(schedule.network, capabilities.network)
                || unsupported(schedule.charging, capabilities.charging)
            {
                reply.send(Err(DeviceError::Unsupported));
            } else {
                app.send(clock, Command::Schedule { schedule, reply });
            }
        }
        BackgroundRequest::Cancel { name, reply } => {
            app.send(clock, Command::Cancel { name, reply });
        }
        BackgroundRequest::Finish { work, reply } => reply.send(app.host.finish(&work)),
    });
    // Those from earlier runs of the app go on. An app without tasks needs no
    // scheduler.
    if !super::tasks().is_empty() {
        shared.send(clock, Command::Check);
    }
    SYSTEM.install(move |command| shared.send(clock, command));
}

struct Shared<H> {
    host: H,
    sender: DeviceEventSender<Command>,
    /// For the scheduler, until it starts.
    commands: Mutex<Option<DeviceEvents<Command>>>,
}

impl<H: BackgroundHost + 'static> Shared<H> {
    fn send(self: &Arc<Self>, clock: Clock, command: Command) {
        self.sender.send(command);
        let commands = self
            .commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(commands) = commands {
            let scheduler = Scheduler {
                shared: self.clone(),
                clock,
                commands,
                running: BTreeMap::new(),
                due_waiters: Vec::new(),
                arranged: None,
                timer: None,
            };
            drop(spawn(scheduler.work()));
        }
    }

    async fn forget_unregistered(&self) -> Result<(), DeviceError> {
        for name in self.records().await?.into_keys() {
            if !is_registered(&name) {
                self.save(&name, None).await?;
            }
        }
        Ok(())
    }

    /// Not kept between calls, because other pages of the app write them too.
    async fn records(&self) -> Result<Records, DeviceError> {
        let records = self.host.load().await?;
        // One that an older version wrote is scheduled anew when the app starts.
        let records = records
            .iter()
            .filter_map(|record| serde_json::from_str::<Record>(record).ok());
        Ok(records
            .map(|record| (record.schedule.name.clone(), record))
            .collect())
    }

    async fn save(&self, name: &str, record: Option<&Record>) -> Result<(), DeviceError> {
        let record = record
            .map(|record| serde_json::to_string(record).expect("strings and numbers become JSON"));
        self.host.save(name, record).await
    }
}

/// What a host keeps of a task, as JSON.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Record {
    schedule: Schedule,
    /// In milliseconds since 1970.
    due: u64,
    failures: u32,
}

impl Record {
    fn new(schedule: Schedule, now: SystemTime) -> Self {
        let wait = schedule.after.or(schedule.every).unwrap_or_default();
        Self {
            schedule,
            due: millis(now, wait),
            failures: 0,
        }
    }

    /// Not later than it can be, should someone have set the clock back.
    fn due(&self, now: SystemTime) -> SystemTime {
        let Schedule { every, after, .. } = self.schedule;
        let longest = every.max(after).unwrap_or_default().max(LONGEST_RETRY);
        let due = self.due.min(millis(now, longest));
        UNIX_EPOCH + Duration::from_millis(due)
    }

    /// After a run that began at `began`. `None` when there is no other.
    fn after_success(self, began: SystemTime) -> Option<Self> {
        let every = self.schedule.every?;
        Some(Self {
            due: millis(began, every),
            failures: 0,
            schedule: self.schedule,
        })
    }

    fn after_failure(self, now: SystemTime) -> Self {
        let retry = RETRY.saturating_mul(1 << self.failures.min(16));
        let longest = self.schedule.every.unwrap_or(LONGEST_RETRY);
        Self {
            due: millis(now, retry.min(LONGEST_RETRY).min(longest)),
            failures: self.failures.saturating_add(1),
            schedule: self.schedule,
        }
    }
}

/// The time `wait` after `time`, small enough for any [`SystemTime`].
fn millis(time: SystemTime, wait: Duration) -> u64 {
    const LAST: u64 = 1 << 52;
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.saturating_add(wait).as_millis())
        .unwrap_or(LAST)
        .min(LAST)
}

type Records = BTreeMap<String, Record>;

struct Running {
    schedule: Schedule,
    began: SystemTime,
    /// Dropping it stops the task.
    stop: DeviceReply<()>,
    waiters: Vec<DeviceReply<()>>,
}

struct Scheduler<H> {
    shared: Arc<Shared<H>>,
    clock: Clock,
    commands: DeviceEvents<Command>,
    running: BTreeMap<String, Running>,
    /// Who waits for the end of all tasks that were due.
    due_waiters: Vec<DeviceReply<()>>,
    arranged: Option<Vec<Waiting>>,
    /// Goes off at this time.
    timer: Option<(SystemTime, DeviceFuture<()>)>,
}

impl<H: BackgroundHost + 'static> Scheduler<H> {
    async fn work(mut self) -> Result<(), DeviceError> {
        let shared = self.shared.clone();
        let report = |done: Result<(), DeviceError>| {
            if let Err(error) = done {
                shared.host.report("all", &error.to_string());
            }
        };
        report(shared.forget_unregistered().await);
        loop {
            if self.clock == Clock::App || !self.due_waiters.is_empty() {
                report(self.start_due().await);
            }
            // `start_due` met the same error, if there is one.
            let records = shared.records().await.unwrap_or_default();
            // Whoever schedules hears of errors.
            let _ = self.arrange(&records);
            if self.running.is_empty() {
                for waiter in self.due_waiters.drain(..) {
                    waiter.send(Ok(()));
                }
            }
            self.set_timer(&records);
            match self.next().await {
                Some(command) => report(self.follow(command).await),
                None if self.timer.is_some() => {}
                // The application has ended.
                None => return Ok(()),
            }
        }
    }

    /// The next command, or `None` when the timer goes off.
    async fn next(&mut self) -> Option<Command> {
        poll_fn(|context| {
            if let Poll::Ready(command) = Pin::new(&mut self.commands).poll_next(context) {
                self.timer = self.timer.take().filter(|_| command.is_some());
                return Poll::Ready(command.and_then(Result::ok));
            }
            match &mut self.timer {
                Some((at, timer)) => match Pin::new(&mut *timer).poll(context) {
                    Poll::Ready(_) => {
                        // It must not be polled again.
                        *timer = DeviceFuture::ready(Ok(()));
                        *at = UNIX_EPOCH;
                        Poll::Ready(None)
                    }
                    Poll::Pending => Poll::Pending,
                },
                None => Poll::Pending,
            }
        })
        .await
    }

    async fn follow(&mut self, command: Command) -> Result<(), DeviceError> {
        match command {
            Command::Schedule { schedule, reply } => {
                let done = self.schedule(schedule).await;
                reply.send(done);
            }
            Command::Cancel { name, reply } => {
                // Its end finds no record.
                let cancelled = self.shared.host.save(&name, None).await;
                self.stop(Some(&name));
                reply.send(cancelled);
            }
            Command::Run { name, reply } => {
                if let Some(running) = self.running.get_mut(&name) {
                    running.waiters.push(reply);
                } else {
                    let record = self.shared.records().await?.remove(&name);
                    let started = match record {
                        Some(record) => self.start(&name, &record).await?,
                        None => false,
                    };
                    match self.running.get_mut(&name) {
                        Some(running) if started => running.waiters.push(reply),
                        _ => reply.send(Ok(())),
                    }
                }
            }
            Command::RunDue { reply } => self.due_waiters.push(reply),
            Command::Stop { name } => self.stop(name.as_deref()),
            Command::Check => {}
            Command::Ended { name, result, lock } => {
                self.end(&name, result).await?;
                drop(lock);
            }
        }
        Ok(())
    }

    async fn schedule(&mut self, schedule: Schedule) -> Result<(), DeviceError> {
        let mut records = self.shared.records().await?;
        let name = schedule.name.clone();
        let is_same = records
            .get(&name)
            .is_some_and(|record| record.schedule == schedule);
        if !is_same {
            let record = Record::new(schedule, SystemTime::now());
            self.shared.save(&name, Some(&record)).await?;
            records.insert(name, record);
        }
        self.arrange(&records)
    }

    /// Starts the tasks whose time has come, if the device has what they need.
    async fn start_due(&mut self) -> Result<(), DeviceError> {
        let now = SystemTime::now();
        let mut conditions: Option<Conditions> = None;
        for (name, record) in self.shared.records().await? {
            if record.due(now) > now || self.running.contains_key(&name) {
                continue;
            }
            let Schedule {
                network, charging, ..
            } = record.schedule;
            if network || charging {
                let now = conditions.get_or_insert_with(|| self.shared.host.conditions());
                if (network && !now.network) || (charging && !now.charging) {
                    continue;
                }
            }
            self.start(&name, &record).await?;
        }
        Ok(())
    }

    /// Whether the task runs now. It does not if another page of the app got to
    /// it first.
    async fn start(&mut self, name: &str, record: &Record) -> Result<bool, DeviceError> {
        let Some(lock) = self.shared.host.lock(name).await? else {
            return Ok(false);
        };
        // The other page may be done by now.
        let is_current = self
            .shared
            .records()
            .await?
            .get(name)
            .is_some_and(|now| now.due == record.due && now.schedule == record.schedule);
        if !is_current || !is_registered(name) {
            return Ok(false);
        }
        let (stop, stopped) = DeviceFuture::channel();
        self.running.insert(
            name.to_owned(),
            Running {
                schedule: record.schedule.clone(),
                began: SystemTime::now(),
                stop,
                waiters: Vec::new(),
            },
        );
        let end = End {
            shared: self.shared.clone(),
            name: name.to_owned(),
            result: None,
            lock: Some(lock),
        };
        let failures = record.failures;
        drop(spawn(async move {
            let end = end;
            let result = match start(&end.name, failures) {
                Ok(run) => until(stopped, run).await,
                Err(error) => Some(Err(error.to_string())),
            };
            end.finish(result);
            Ok(())
        }));
        Ok(true)
    }

    /// Their ends arrive as commands.
    fn stop(&mut self, name: Option<&str>) {
        for (running, task) in &mut self.running {
            if name.is_none_or(|name| name == running) {
                let (stop, _) = DeviceFuture::channel();
                drop(std::mem::replace(&mut task.stop, stop));
            }
        }
    }

    async fn end(
        &mut self,
        name: &str,
        result: Option<Result<(), String>>,
    ) -> Result<(), DeviceError> {
        let Some(running) = self.running.remove(name) else {
            return Ok(());
        };
        if let Some(Err(error)) = &result {
            self.shared.host.report(name, error);
        }
        let mut records = self.shared.records().await?;
        // It may have been cancelled or have got another schedule meanwhile.
        if let Some(record) = records.remove(name) {
            let next = if record.schedule != running.schedule {
                Some(record)
            } else {
                let next = match &result {
                    Some(Ok(())) => record.after_success(running.began),
                    _ => Some(record.after_failure(SystemTime::now())),
                };
                self.shared.save(name, next.as_ref()).await?;
                next
            };
            records.extend(next.map(|next| (name.to_owned(), next)));
        }
        let _ = self.arrange(&records);
        let answer = match result {
            Some(Ok(())) => Ok(()),
            Some(Err(message)) => Err(DeviceError::Platform { code: 0, message }),
            None => Err(DeviceError::Stopped),
        };
        for waiter in running.waiters {
            waiter.send(answer.clone());
        }
        Ok(())
    }

    fn arrange(&mut self, records: &Records) -> Result<(), DeviceError> {
        let now = SystemTime::now();
        let tasks: Vec<_> = records
            .iter()
            .filter(|(name, _)| is_registered(name))
            .map(|(name, record)| Waiting {
                schedule: record.schedule.clone(),
                due: record.due(now),
                running: self.running.contains_key(name),
            })
            .collect();
        if self.arranged.as_ref() != Some(&tasks) {
            self.arranged = None;
            self.shared.host.arrange(&tasks)?;
            self.arranged = Some(tasks);
        }
        Ok(())
    }

    fn set_timer(&mut self, records: &Records) {
        let now = SystemTime::now();
        let next = records
            .iter()
            .filter(|(name, _)| !self.running.contains_key(*name))
            .map(|(_, record)| match record.due(now) {
                due if due > now => due,
                _ => now + RECHECK,
            })
            .min();
        let Some(next) = next.filter(|_| self.clock == Clock::App) else {
            self.timer = None;
            return;
        };
        let next = next.min(now + LONGEST_SLEEP);
        // One that goes off sooner stays: it is not worth another.
        let stays = self
            .timer
            .as_ref()
            .is_some_and(|(at, _)| *at > now && *at <= next);
        if !stays {
            let wait = next.duration_since(now).unwrap_or_default();
            self.timer = Some((next, crate::device::sleep(wait)));
        }
    }
}

/// Tells the scheduler of the end of a task, also of one that is dropped or
/// panics.
struct End<H: BackgroundHost + 'static> {
    shared: Arc<Shared<H>>,
    name: String,
    result: Option<Result<(), String>>,
    lock: Option<TaskLock>,
}

impl<H: BackgroundHost + 'static> End<H> {
    fn finish(mut self, result: Option<Result<(), String>>) {
        // The drop sends it.
        self.result = result;
    }
}

impl<H: BackgroundHost + 'static> Drop for End<H> {
    fn drop(&mut self) {
        self.shared.sender.send(Command::Ended {
            name: std::mem::take(&mut self.name),
            result: self.result.take(),
            lock: self.lock.take(),
        });
    }
}
