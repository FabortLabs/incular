//! Background work on iOS. The app's own timer runs its tasks while the app
//! does. For the time after that, the task scheduler of iOS is asked to start
//! the app, with one request for each kind of task, because iOS keeps few: light
//! tasks, those that need a network, and those that need a charger.

use block2::RcBlock;
use incular_core::time::{SystemTime, UNIX_EPOCH};
use incular_platform::{
    CapabilitySupport, application_data_local_directory,
    background::{
        self, BackgroundHost, Capabilities, Clock, Conditions, FileStore, TaskLock, Waiting, Work,
        install_host, is_online,
    },
    device::{DeviceError, DeviceFuture, post_to_ui_thread, spawn},
};
use objc2::{AnyThread, rc::Retained};
use objc2_background_tasks::{
    BGAppRefreshTaskRequest, BGContinuedProcessingTask, BGContinuedProcessingTaskRequest,
    BGProcessingTaskRequest, BGTask, BGTaskRequest, BGTaskScheduler, BGTaskSchedulerErrorCode,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSBundle, NSDate, NSNotification, NSNotificationCenter,
    NSProgressReporting as _, NSString, ns_string,
};
use objc2_ui_kit::{
    UIApplication, UIBackgroundTaskIdentifier, UIBackgroundTaskInvalid, UIDevice,
    UIDeviceBatteryState, UIDeviceBatteryStateDidChangeNotification,
};
use std::{
    ptr::NonNull,
    sync::{
        Arc, Mutex, MutexGuard, Once, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

/// The simulator refuses all requests.
const IS_SIMULATOR: bool = cfg!(target_abi = "sim");

/// Call it before the app has finished launching: iOS ends an app that
/// registers a task later.
pub(super) fn install() {
    let bundle_id = NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|id| id.to_string())
        .unwrap_or_default();
    let declared = declared_identifiers();
    let is_declared = |name: &str| declared.contains(&format!("{bundle_id}.incular.{name}"));
    let mut host = IosBackground {
        store: FileStore::new(application_data_local_directory(&bundle_id)),
        // The app is ended for registering what it did not declare.
        starts_app: ["refresh", "process", "charge"]
            .into_iter()
            .all(is_declared),
        shows_work: objc2::available!(ios = 26.0) && is_declared("finish.*"),
        bundle_id,
    };
    if host.starts_app {
        let refresh = register(&host.identifier("refresh"), |task| run_due(task, true));
        let process = register(&host.identifier("process"), |task| run_due(task, false));
        let charge = register(&host.identifier("charge"), |task| {
            // iOS waited for the charger. The app reads it later, maybe too late.
            IS_CHARGING.store(true, Ordering::Relaxed);
            run_due(task, false);
        });
        host.starts_app = refresh && process && charge;
    }
    let on_device = |supported| CapabilitySupport::from_supported(supported && !IS_SIMULATOR);
    let capabilities = Capabilities::new(CapabilitySupport::Supported)
        .closed(on_device(host.starts_app))
        .finish(on_device(host.shows_work));
    install_host(capabilities, Clock::App, host);
}

/// What `[background]` in `Incular.toml` made of the app's `Info.plist`.
fn declared_identifiers() -> Vec<String> {
    let declared = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(ns_string!("BGTaskSchedulerPermittedIdentifiers"))
        .and_then(|value| value.downcast::<NSArray>().ok());
    declared.map_or_else(Vec::new, |identifiers| {
        identifiers
            .iter()
            .filter_map(|identifier| identifier.downcast::<NSString>().ok())
            .map(|identifier| identifier.to_string())
            .collect()
    })
}

fn scheduler() -> Retained<BGTaskScheduler> {
    // SAFETY: no requirements; it may be used on any thread.
    unsafe { BGTaskScheduler::sharedScheduler() }
}

/// Has iOS call `launch` on a thread of its own when it runs the task. Only once
/// for each identifier. False if the app does not declare it; a request for it
/// would then end the app.
fn register(identifier: &str, launch: impl Fn(StartedTask) + Send + Sync + 'static) -> bool {
    let launch = RcBlock::new(move |task: NonNull<BGTask>| {
        // SAFETY: iOS passes a live task.
        if let Some(task) = unsafe { Retained::retain(task.as_ptr()) } {
            launch(StartedTask(task));
        }
    });
    // SAFETY: without a queue iOS uses one in the background, and the block may
    // run on any thread.
    unsafe {
        scheduler().registerForTaskWithIdentifier_usingQueue_launchHandler(
            &NSString::from_str(identifier),
            None,
            &launch,
        )
    }
}

/// A task that iOS runs now and keeps the app going for.
struct StartedTask(Retained<BGTask>);

// SAFETY: tasks are handed out on a background queue and may be updated and
// completed from any thread.
unsafe impl Send for StartedTask {}

impl StartedTask {
    /// Calls `stop` when iOS wants its time back, or the user stopped the task.
    /// [`Self::complete`] has to follow soon, or iOS ends the app.
    fn on_expiration(&self, stop: impl Fn() + Send + Sync + 'static) {
        // SAFETY: the block may run on any thread. The task copies it.
        unsafe { self.0.setExpirationHandler(Some(&RcBlock::new(stop))) };
    }

    fn complete(self, went_well: bool) {
        // SAFETY: a live task, completed once because this takes it.
        unsafe { self.0.setTaskCompletedWithSuccess(went_well) };
    }
}

/// Whether iOS keeps the app going for light tasks only, which leaves them half
/// a minute.
static IS_REFRESH: AtomicBool = AtomicBool::new(false);

/// iOS started or woke the app for its tasks.
fn run_due(task: StartedTask, is_refresh: bool) {
    IS_REFRESH.store(is_refresh, Ordering::Relaxed);
    task.on_expiration(background::stop_all);
    let done = background::run_due();
    drop(spawn(async move {
        let result = done.await;
        IS_REFRESH.store(false, Ordering::Relaxed);
        // Those that failed have a new time already.
        task.complete(result.is_ok());
        Ok(())
    }));
}

struct IosBackground {
    store: FileStore,
    bundle_id: String,
    /// iOS starts the app for tasks.
    starts_app: bool,
    /// iOS shows what `finish` does and lets it go on.
    shows_work: bool,
}

impl IosBackground {
    /// As `cargo incular` lists it in the `Info.plist`.
    fn identifier(&self, name: &str) -> String {
        format!("{}.incular.{name}", self.bundle_id)
    }
}

impl BackgroundHost for IosBackground {
    fn load(&self) -> DeviceFuture<Vec<String>> {
        self.store.load()
    }

    fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()> {
        self.store.save(name, record)
    }

    fn lock(&self, name: &str) -> DeviceFuture<Option<TaskLock>> {
        self.store.lock(name)
    }

    /// Asked only for heavy tasks, which wait for the other request rather than
    /// be stopped halfway.
    fn conditions(&self) -> Conditions {
        let has_time = !IS_REFRESH.load(Ordering::Relaxed);
        Conditions {
            network: has_time && is_online(),
            charging: has_time && IS_CHARGING.load(Ordering::Relaxed),
        }
    }

    fn arrange(&self, tasks: &[Waiting]) -> Result<(), DeviceError> {
        if tasks.iter().any(|task| task.schedule.charging) {
            watch_charger();
        }
        if !self.starts_app {
            return Ok(());
        }
        let (charge, rest): (Vec<_>, Vec<_>) =
            tasks.iter().partition(|task| task.schedule.charging);
        let (process, refresh): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|task| task.schedule.network);
        self.request("refresh", &refresh, |identifier, _| {
            // SAFETY: a new request with an identifier.
            unsafe {
                BGAppRefreshTaskRequest::initWithIdentifier(
                    BGAppRefreshTaskRequest::alloc(),
                    identifier,
                )
            }
            .into_super()
        });
        // What a request waits for is enough for all its tasks. If it were not,
        // one that cannot run yet could use the request up for the others.
        for (name, tasks, charging) in [("process", process, false), ("charge", charge, true)] {
            self.request(name, &tasks, |identifier, waiting| {
                let network = waiting.iter().any(|task| task.schedule.network);
                // SAFETY: a new request with an identifier, still unknown to iOS.
                unsafe {
                    let request = BGProcessingTaskRequest::initWithIdentifier(
                        BGProcessingTaskRequest::alloc(),
                        identifier,
                    );
                    request.setRequiresNetworkConnectivity(network);
                    request.setRequiresExternalPower(charging);
                    request.into_super()
                }
            });
        }
        Ok(())
    }

    fn finish(&self, work: &Work) -> Result<(), DeviceError> {
        let kept = Arc::new(KeptWork {
            identifier: self
                .shows_work
                .then(|| self.identifier(&format!("finish.{}", work.id()))),
            started: Mutex::default(),
            grace: Mutex::default(),
        });
        kept.clone().begin_grace(work);
        if let Some(identifier) = &kept.identifier {
            kept.clone().show(identifier, work);
        }
        work.watch(move |work| kept.update(work));
        Ok(())
    }
}

impl IosBackground {
    /// Asks iOS to start the app for the first of `tasks`, in place of the last
    /// request for `name`.
    fn request(
        &self,
        name: &str,
        tasks: &[&Waiting],
        make: impl FnOnce(&NSString, &[&Waiting]) -> Retained<BGTaskRequest>,
    ) {
        let identifier = NSString::from_str(&self.identifier(name));
        // The others get their next time when they end.
        let waiting: Vec<_> = tasks.iter().filter(|task| !task.running).copied().collect();
        let Some(due) = waiting.iter().map(|task| task.due).min() else {
            if tasks.is_empty() {
                // SAFETY: a declared identifier.
                unsafe { scheduler().cancelTaskRequestWithIdentifier(&identifier) };
            }
            return;
        };
        let request = make(&identifier, &waiting);
        // SAFETY: a request iOS does not know yet.
        unsafe { request.setEarliestBeginDate(Some(&date(due))) };
        submit(&request);
    }
}

fn date(time: SystemTime) -> Retained<NSDate> {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    NSDate::dateWithTimeIntervalSince1970(since.as_secs_f64())
}

/// Tasks run while the app does even if iOS refuses, so the app only hears of
/// what it can change.
fn submit(request: &BGTaskRequest) {
    // SAFETY: the identifier is declared and its handler registered.
    if let Err(error) = unsafe { scheduler().submitTaskRequest_error(request) } {
        // The simulator, or a user who turned background refresh off.
        if error.code() != BGTaskSchedulerErrorCode::Unavailable.0 {
            eprintln!(
                "Incular: iOS does not take the background task: {}",
                error.localizedDescription()
            );
        }
    }
}

/// How iOS keeps the app going for some work.
struct KeptWork {
    /// For iOS 26 and later.
    identifier: Option<String>,
    started: Mutex<Option<StartedTask>>,
    /// The half minute that every app may ask for. It bridges the time until
    /// iOS runs the task, and is all there is before iOS 26.
    grace: Mutex<Option<UIBackgroundTaskIdentifier>>,
}

impl KeptWork {
    fn begin_grace(self: Arc<Self>, work: &Work) {
        let work = work.clone();
        post_to_ui_thread(move || {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            if work.ended().is_some() {
                return;
            }
            let expiring = self.clone();
            // iOS ends an app that does not end this in time. It holds the app
            // still after that, and the work goes on when the user is back.
            let expire = RcBlock::new(move || expiring.end_grace());
            let grace = UIApplication::sharedApplication(mtm)
                .beginBackgroundTaskWithName_expirationHandler(
                    Some(&NSString::from_str(work.title())),
                    Some(&expire),
                );
            // SAFETY: a constant of UIKit.
            if grace != unsafe { UIBackgroundTaskInvalid } {
                *lock(&self.grace) = Some(grace);
            }
        });
    }

    /// On the main thread.
    fn end_grace(&self) {
        let grace = lock(&self.grace).take();
        if let (Some(grace), Some(mtm)) = (grace, MainThreadMarker::new()) {
            UIApplication::sharedApplication(mtm).endBackgroundTask(grace);
        }
    }

    /// Asks iOS to show the work and let it go on. The work does not wait for
    /// that.
    fn show(self: Arc<Self>, identifier: &str, work: &Work) {
        let shown = work.clone();
        // The wildcard of the `Info.plist` allows the identifiers, but each
        // needs a handler of its own.
        let registered = register(identifier, move |task| {
            let stopped = shown.clone();
            task.on_expiration(move || stopped.stop());
            *lock(&self.started) = Some(task);
            // The work may have ended before iOS ran the task.
            self.update(&shown);
        });
        if !registered {
            return;
        }
        // SAFETY: a new request with an identifier.
        let request = unsafe {
            BGContinuedProcessingTaskRequest::initWithIdentifier_title_subtitle(
                BGContinuedProcessingTaskRequest::alloc(),
                &NSString::from_str(identifier),
                &NSString::from_str(work.title()),
                &NSString::from_str(&work.line()),
            )
        };
        submit(&request);
    }

    /// Shows how far the work is, or lets iOS go once it has ended.
    fn update(self: &Arc<Self>, work: &Work) {
        let mut started = lock(&self.started);
        let Some(went_well) = work.ended() else {
            let task = started
                .as_ref()
                .and_then(|task| task.0.downcast_ref::<BGContinuedProcessingTask>());
            if let Some(task) = task {
                let progress = task.progress();
                progress.setTotalUnitCount(100);
                progress.setCompletedUnitCount(work.percent().unwrap_or(0).into());
                // SAFETY: a live task, which may be updated on any thread.
                unsafe {
                    task.updateTitle_subtitle(
                        &NSString::from_str(work.title()),
                        &NSString::from_str(&work.line()),
                    );
                }
            }
            return;
        };
        match (started.take(), &self.identifier) {
            (Some(task), _) => task.complete(went_well),
            (None, Some(identifier)) => {
                // SAFETY: a declared identifier.
                unsafe {
                    scheduler().cancelTaskRequestWithIdentifier(&NSString::from_str(identifier));
                }
            }
            (None, None) => {}
        }
        drop(started);
        let kept = self.clone();
        post_to_ui_thread(move || kept.end_grace());
    }
}

/// Nothing panics under these locks.
fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the device is on a charger, once [`watch_charger`] looks.
static IS_CHARGING: AtomicBool = AtomicBool::new(false);

/// The user came to the app, which now has all the time.
pub(super) fn enter_foreground() {
    IS_REFRESH.store(false, Ordering::Relaxed);
    // Timers stood still while iOS held the app.
    background::check();
}

/// Follows the charger from now on, for apps with a task that needs it.
fn watch_charger() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        post_to_ui_thread(|| {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            UIDevice::currentDevice(mtm).setBatteryMonitoringEnabled(true);
            let changed = RcBlock::new(|_: NonNull<NSNotification>| read_charger());
            // SAFETY: UIKit posts it on the main thread, where the block then
            // runs. The center keeps the observer.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(UIDeviceBatteryStateDidChangeNotification),
                    None,
                    None,
                    &changed,
                );
            }
            read_charger();
        });
    });
}

fn read_charger() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let state = UIDevice::currentDevice(mtm).batteryState();
    let is_charging =
        state == UIDeviceBatteryState::Charging || state == UIDeviceBatteryState::Full;
    if !IS_CHARGING.swap(is_charging, Ordering::Relaxed) && is_charging {
        background::check();
    }
}
