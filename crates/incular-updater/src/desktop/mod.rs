//! Windows, macOS and Linux: the app downloads its next version and swaps it
//! in.
//!
//! `place` is the installed package on this system. `state` remembers between
//! runs what was installed and whether it works. `turn` keeps an installation by
//! the system away from running copies.

mod download;
mod state;
mod turn;
#[cfg(unix)]
mod unix;

#[cfg_attr(target_os = "linux", path = "appimage.rs")]
#[cfg_attr(target_os = "macos", path = "bundle.rs")]
#[cfg_attr(target_os = "windows", path = "msix.rs")]
mod place;

#[cfg(test)]
#[path = "../../tests/unit/mod.rs"]
mod tests;

use crate::{InstallReply, Progress, Started, Update, UpdateError, UpdateRequest, UpdatedBy};
use incular_package::{Artifact, Feed, PackageFormat, PackageInfo, Version, artifact_key};
use incular_platform::device::{DeviceError, at_quit, request_quit, spawn_blocking};
use place::Place;
use state::{Record, State, Trial, Waiting};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};
use turn::Next;
use url::Url;

/// How often a new version may fail to start before the old one is back.
const MAX_FAILED_STARTS: u32 = 2;
/// How long a new version must run to count as working.
const TRIAL: Duration = Duration::from_secs(10);
/// How long [`restart`](crate::restart) waits for the app to quit.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long the system's installer may take to begin.
const HANDOVER: Duration = Duration::from_secs(30);
/// What a package may weigh. The feed's size is signed; this only stops a
/// mistake in it from filling the disk.
const MAX_PACKAGE: u64 = 8 << 30;

/// Where the package of an [`Update`] is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    version: Version,
    url: Url,
    artifact: Artifact,
    /// The package of the running version, on systems that cannot save it from
    /// the installed app.
    current: Option<(Url, Artifact)>,
}

/// What [`Place::relaunch`] has the system install first, where that installs
/// packages.
#[derive(Debug)]
#[cfg_attr(not(windows), allow(dead_code, reason = "the app replaces itself"))]
pub struct Installation {
    package: PathBuf,
    /// Keep other copies from starting from now on, not only once this process
    /// has ended: it is about to end for sure.
    now: bool,
}

/// This process among the running copies.
static RUNNING: OnceLock<turn::Copy> = OnceLock::new();

/// The package that this process runs from.
struct App {
    info: PackageInfo,
    version: Version,
    place: Place,
    /// Holds [`State`] and the packages of the next and the previous version.
    dir: PathBuf,
}

/// The app, or who updates it instead.
fn app() -> Result<&'static App, UpdateError> {
    static APP: OnceLock<Result<App, UpdatedBy>> = OnceLock::new();
    APP.get_or_init(App::find)
        .as_ref()
        .map_err(|by| UpdateError::UpdatedElsewhere(*by))
}

pub fn updated_by() -> UpdatedBy {
    match app() {
        Err(UpdateError::UpdatedElsewhere(by)) => by,
        Ok(app) if app.info.updates.is_none() => UpdatedBy::Nobody,
        _ => UpdatedBy::App,
    }
}

pub fn current_version() -> Option<String> {
    app().ok().map(|app| app.info.version.clone())
}

pub fn answer(request: UpdateRequest) {
    // The runtime runs the work to its end, so there is no answer to wait for.
    match request {
        UpdateRequest::Check { reply } => background(move || {
            reply.send(app().and_then(App::check));
        }),
        UpdateRequest::Install { update, reply } => background(move || {
            let result = app().and_then(|app| app.install(&update, &reply));
            reply.send(result);
        }),
        UpdateRequest::RollBack { reply } => background(move || {
            reply.send(app().and_then(App::roll_back));
        }),
        UpdateRequest::Restart => {
            background(|| match relaunch() {
                Ok(()) => request_quit(),
                Err(error) => eprintln!("incular-updater: cannot restart: {error}"),
            });
        }
    }
}

fn background(work: impl FnOnce() + Send + 'static) {
    drop(spawn_blocking(move || {
        work();
        Ok(())
    }));
}

/// Starts the installed version once this process has ended.
fn relaunch() -> Result<(), UpdateError> {
    // One start is enough, however often the user presses the button.
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.is_some_and(|last| last.elapsed() < PATIENCE) {
        return Ok(());
    }
    let arguments = arguments();
    let started = match app() {
        Ok(app) => {
            let waiting = app.state()?.waiting.as_ref().map(|next| next.version);
            let installation = waiting.map(|version| Installation {
                package: app.package(version),
                now: false,
            });
            app.place.relaunch(&arguments, installation)
        }
        // Handy while developing.
        Err(_) => std::env::current_exe()
            .and_then(|program| place::start_after_exit(program.as_os_str(), &arguments)),
    };
    started.map_err(install_error)?;
    *last = Some(Instant::now());
    Ok(())
}

pub fn start() -> Started {
    static STARTED: OnceLock<Started> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            let started = app().and_then(App::start);
            started.unwrap_or_else(|error| {
                // A broken updater must not keep the app from running.
                if !matches!(error, UpdateError::UpdatedElsewhere(_)) {
                    eprintln!("incular-updater: {error}");
                }
                Started::Normally
            })
        })
        .clone()
}

pub fn confirm() {
    if let Err(error) = app().and_then(App::confirm)
        && !matches!(error, UpdateError::UpdatedElsewhere(_))
    {
        eprintln!("incular-updater: {error}");
    }
}

impl App {
    fn find() -> Result<Self, UpdatedBy> {
        let nobody = |_| UpdatedBy::Nobody;
        let executable = std::env::current_exe().map_err(nobody)?;
        let marker = place::marker(&executable).ok_or(UpdatedBy::Nobody)?;
        let text = fs::read(marker).map_err(nobody)?;
        let info: PackageInfo = serde_json::from_slice(&text).map_err(|_| UpdatedBy::Nobody)?;
        if info.format == PackageFormat::Flatpak {
            return Err(UpdatedBy::Flatpak);
        }
        if place::is_from_store() {
            return Err(UpdatedBy::Store);
        }
        let version = info.version().map_err(|_| UpdatedBy::Nobody)?;
        let place = Place::find(&executable, &info).ok_or(UpdatedBy::Nobody)?;
        let dir = place.data_dir(&info.id).ok_or(UpdatedBy::Nobody)?;
        Ok(Self {
            info,
            version,
            place,
            dir: dir.join("updates"),
        })
    }

    /// Where the package of a version is kept.
    fn package(&self, version: Version) -> PathBuf {
        self.dir.join(format!("{version}.{}", place::EXTENSION))
    }

    /// What earlier runs left. Other copies of the app wait until the result
    /// is dropped.
    fn state(&self) -> Result<State, UpdateError> {
        State::lock(&self.dir).map_err(install_error)
    }

    /// Keeps every other installation out, also those of other copies of the app,
    /// until the result is dropped.
    fn alone(&self) -> Result<fs::File, UpdateError> {
        let lock = state::lock_file(&self.dir, "install.lock").map_err(install_error)?;
        Ok(lock.ok_or(DeviceError::Busy)?)
    }

    /// Whether `record` is about this copy of the app, not one elsewhere.
    fn is_mine(&self, record: &Record) -> bool {
        record.is_about(self.place.path())
    }

    fn check(&'static self) -> Result<Option<Update>, UpdateError> {
        let source = self
            .info
            .updates
            .as_ref()
            .ok_or(UpdateError::NotConfigured)?;
        let address = download::address(&source.url)?;
        let bytes = download::feed(&address)?;
        let feed = Feed::open(&bytes, &self.info.id, &source.public_keys)
            .map_err(|error| UpdateError::Refused(error.to_string()))?;
        let mut state = self.state()?;
        if feed.signed_at < state.newest_feed {
            return Err(UpdateError::Refused(
                "the feed is older than one that this app has seen".into(),
            ));
        }
        if feed.signed_at > state.newest_feed {
            state.newest_feed = feed.signed_at;
            state.save().map_err(install_error)?;
        }
        let refused = state.refused.filter(|_| self.is_mine(&state));
        drop(state);
        let saved = self.package(self.version).exists();
        newest(
            &feed,
            self.version,
            refused,
            &address,
            self.info.format,
            saved,
        )
    }

    fn install(&self, update: &Update, reply: &InstallReply) -> Result<(), UpdateError> {
        let Some(source) = &update.source else {
            return Err(UpdateError::Refused("it did not come from `check`".into()));
        };
        let _alone = self.alone()?;
        // Who updates has seen this version work.
        self.confirm()?;
        let mut state = self.state()?;
        if !self.is_mine(&state) {
            // Another copy of the app was updated last. One is looked after.
            *state = Record {
                newest_feed: state.newest_feed,
                ..Record::default()
            };
        }
        state.installed = self.place.path().map(Path::to_owned);
        state.save().map_err(install_error)?;
        let installed = self.installed_version(&state);
        if installed == source.version {
            return Ok(());
        }
        if state.left == Some(self.version) {
            return Err(UpdateError::Install(
                "the app went back to an earlier version and must restart first".into(),
            ));
        }
        drop(state);
        self.place.check_writable()?;

        let total = update.size;
        let progress = |downloaded| {
            reply.progress(Progress { downloaded, total });
            !reply.is_abandoned()
        };
        let download = self.dir.join("download");
        let result = download::package(&source.url, &source.artifact, &download, progress)
            .and_then(|()| {
                let package = self.package(source.version);
                self.place
                    .unpack(&download, &package, &self.info, source.version)
            });
        // Unpacking may have moved it.
        let _ = fs::remove_file(&download);
        result?;
        if let Some((url, artifact)) = &source.current {
            let saved = download::package(url, artifact, &download, |downloaded| {
                progress(source.artifact.size + downloaded)
            })
            .and_then(|()| {
                fs::rename(&download, self.package(self.version)).map_err(install_error)
            });
            if let Err(error) = saved {
                let _ = fs::remove_file(&download);
                // Better a new version without a way back than none.
                eprintln!("incular-updater: this version cannot be kept: {error}");
            }
        }
        if reply.is_abandoned() {
            return Err(DeviceError::Stopped.into());
        }

        let mut state = self.state()?;
        let keep = self.package(self.version);
        let before = state.clone();
        state.trial = Some(Trial {
            to: source.version,
            from: self.version,
            starts: 0,
            replaced: false,
        });
        state.left = None;
        if place::REPLACES_AT_EXIT {
            state.previous = keep.exists().then_some(self.version);
            // An installer that came too late may have left something.
            let _ = turn::outcome(&self.dir);
            state.waiting = Some(Waiting::new(source.version));
            return self.finish(state);
        }
        // Without the trial on disk, a version that cannot start would stay.
        state.previous = Some(self.version);
        state.save().map_err(install_error)?;
        // A second update before the restart: the running version is safe.
        let keep = (installed == self.version).then_some(keep.as_path());
        if let Err(error) = self.place.replace(&self.package(source.version), keep) {
            *state = before;
            state.save().map_err(install_error)?;
            return Err(error);
        }
        if let Some(trial) = &mut state.trial {
            trial.replaced = true;
        }
        self.finish(state)
    }

    /// The version that the next start runs, unless the user replaces it.
    fn installed_version(&self, state: &Record) -> Version {
        state
            .trial
            .as_ref()
            .filter(|trial| trial.from == self.version)
            .map_or(self.version, |trial| trial.to)
    }

    fn roll_back(&self) -> Result<(), UpdateError> {
        let _alone = self.alone()?;
        self.confirm()?;
        self.place.check_writable()?;
        let mut state = self.state()?;
        if !self.is_mine(&state) {
            return Err(UpdateError::NoEarlierVersion);
        }
        self.put_back(&mut state)?;
        self.finish(state)
    }

    /// Replaces the installed version with the one before it, or has that wait
    /// for the next start.
    fn put_back(&self, state: &mut Record) -> Result<(), UpdateError> {
        let previous = state.previous.ok_or(UpdateError::NoEarlierVersion)?;
        let package = self.package(previous);
        if !package.exists() {
            return Err(UpdateError::NoEarlierVersion);
        }
        let bad = self.installed_version(state);
        if !place::REPLACES_AT_EXIT {
            self.place.replace(&package, None)?;
        } else if previous == self.version {
            // The new version is still waiting. It never comes.
            state.waiting = None;
        } else {
            state.waiting = Some(Waiting::new(previous));
        }
        state.trial = None;
        state.previous = None;
        state.refused = state.refused.max(Some(bad));
        state.left = Some(bad);
        Ok(())
    }

    /// Saves the state and deletes the packages that it has no use for.
    fn finish(&self, state: State) -> Result<(), UpdateError> {
        state.save().map_err(install_error)?;
        let kept: Vec<_> = [
            state.previous,
            state.waiting.as_ref().map(|next| next.version),
            // Where packages can't be saved from the app, the next update
            // wants this one.
            place::REPLACES_AT_EXIT.then_some(self.version),
        ]
        .into_iter()
        .flatten()
        .map(|version| self.package(version))
        .collect();
        for entry in fs::read_dir(&self.dir).map_err(install_error)?.flatten() {
            let path = entry.path();
            let is_package = path
                .extension()
                .is_some_and(|extension| extension == place::EXTENSION);
            if is_package && !kept.contains(&path) {
                // What stays behind goes next time.
                let _ = state::remove(&path);
            }
        }
        Ok(())
    }

    fn confirm(&self) -> Result<(), UpdateError> {
        // Most starts follow no update, and need no file.
        if !self.dir.exists() {
            return Ok(());
        }
        let mut state = self.state()?;
        let is_tried = |trial: &Trial| trial.to == self.version;
        if state.trial.as_ref().is_some_and(is_tried) && self.is_mine(&state) {
            state.trial = None;
            state.save().map_err(install_error)?;
        }
        Ok(())
    }

    fn start(&'static self) -> Result<Started, UpdateError> {
        if place::REPLACES_AT_EXIT {
            let copy = turn::Copy::enter(&self.dir).map_err(install_error)?;
            let Some(copy) = copy else {
                // The installer starts the app when it is done.
                std::process::exit(0);
            };
            let _ = RUNNING.set(copy);
        } else if !self.dir.exists() {
            return Ok(Started::Normally);
        }
        let mut state = self.state()?;
        if !self.is_mine(&state) {
            return Ok(Started::Normally);
        }
        if state.waiting.is_some() {
            let outcome = turn::outcome(&self.dir);
            match turn::settle(&mut state, self.version, outcome) {
                Next::Run => state.save().map_err(install_error)?,
                Next::Install(version) => return self.hand_over(state, version),
                Next::Report(reason) => {
                    self.finish(state)?;
                    return self.run_after_failure(reason);
                }
            }
            if state.waiting.is_some() {
                // Its turn comes with a later start.
                return Ok(Started::Normally);
            }
        }
        if let Some(trial) = state.trial.clone() {
            if trial.to == self.version {
                return self.try_out(state, &trial);
            }
            if trial.replaced {
                // The package did not hold what the feed said, or the user put
                // another one there. Either way that release is not for here.
                state.refused = state.refused.max(Some(trial.to));
            }
            state.trial = None;
            state.save().map_err(install_error)?;
        }
        if let Some(left) = state.left.take() {
            state.save().map_err(install_error)?;
            if left > self.version {
                let from = left.number();
                return Ok(Started::RolledBack { from });
            }
        }
        Ok(Started::Normally)
    }

    /// Ends this process and has the system install the package of `version`,
    /// or lets the app run when other copies do.
    fn hand_over(&self, mut state: State, version: Version) -> Result<Started, UpdateError> {
        let Some(copy) = RUNNING.get() else {
            return Ok(Started::Normally);
        };
        if !copy.alone().map_err(install_error)? {
            if turn::is_installing(&self.dir).unwrap_or(false) {
                // It came just now, after a restart.
                std::process::exit(0);
            }
            return Ok(Started::Normally);
        }
        // Saved first: whatever happens to the installation, the next start
        // runs the app.
        state.waiting = Some(Waiting {
            version,
            tried: true,
        });
        state.save().map_err(install_error)?;
        drop(state);
        let installation = Installation {
            package: self.package(version),
            now: true,
        };
        let started = self.place.relaunch(&arguments(), Some(installation));
        if started.is_ok() && turn::wait_for_installer(&self.dir, HANDOVER) {
            std::process::exit(0);
        }
        copy.share().map_err(install_error)?;
        let mut state = self.state()?;
        state.drop_waiting(self.version);
        self.finish(state)?;
        self.run_after_failure(started.err().map_or_else(
            || "the installation did not begin".into(),
            |error| error.to_string(),
        ))
    }

    /// Runs this version, as the other could not be installed. If it was given
    /// up, it has another chance to prove itself: a system that keeps refusing
    /// the way back must not keep the user out.
    fn run_after_failure(&self, reason: String) -> Result<Started, UpdateError> {
        if self.state()?.trial.is_some()
            && let Some(trying) = self.lock_trial()?
        {
            watch(trying);
        }
        Ok(Started::UpdateFailed { reason })
    }

    /// The right to judge the version on trial, until the process ends. `None`
    /// when another copy has it.
    fn lock_trial(&self) -> Result<Option<fs::File>, UpdateError> {
        state::lock_file(&self.dir, "trial.lock").map_err(install_error)
    }

    /// Counts this start of a new version, or puts the old one back when it had
    /// its chances.
    fn try_out(&'static self, mut state: State, trial: &Trial) -> Result<Started, UpdateError> {
        let Some(trying) = self.lock_trial()? else {
            // Another copy is running and has not failed.
            return Ok(Started::Normally);
        };
        if trial.starts >= MAX_FAILED_STARTS {
            return self.give_up(state);
        }
        if let Some(trial) = &mut state.trial {
            trial.starts += 1;
        }
        state.save().map_err(install_error)?;
        drop(state);
        watch(trying);
        Ok(if trial.starts == 0 {
            Started::Updated {
                from: trial.from.number(),
            }
        } else {
            Started::Normally
        })
    }

    /// Puts the version before this one back and starts it. Returns when it
    /// cannot, or not now.
    fn give_up(&self, mut state: State) -> Result<Started, UpdateError> {
        let result = self.put_back(&mut state);
        // Without a way back, this version is all there is.
        state.trial = None;
        self.finish(state)?;
        result?;
        let state = self.state()?;
        if let Some(waiting) = state.waiting.clone() {
            return self.hand_over(state, waiting.version);
        }
        drop(state);
        self.place
            .relaunch(&arguments(), None)
            .map_err(install_error)?;
        std::process::exit(0)
    }
}

/// Confirms this version once it has run for a while or ends as it should.
fn watch(trying: fs::File) {
    // Held until the process ends, however it does.
    static TRYING: OnceLock<fs::File> = OnceLock::new();
    let _ = TRYING.set(trying);
    at_quit(confirm);
    std::thread::spawn(|| {
        std::thread::sleep(TRIAL);
        confirm();
    });
}

/// What this process was started with.
fn arguments() -> Vec<OsString> {
    std::env::args_os().skip(1).collect()
}

/// The newest release for this computer that comes after `current` and after
/// any version that was `refused`. Without a `saved` package of the current one,
/// that comes along on systems that need it for the way back.
fn newest(
    feed: &Feed,
    current: Version,
    refused: Option<Version>,
    address: &Url,
    format: PackageFormat,
    saved: bool,
) -> Result<Option<Update>, UpdateError> {
    let key = artifact_key(std::env::consts::ARCH, format);
    let releases = || {
        feed.releases.iter().filter_map(|release| {
            let artifact = release.files.get(&key)?;
            // A later format of versions is not for this one.
            Some((release.version().ok()?, release, artifact))
        })
    };
    let locate = |artifact: &Artifact| {
        let url = address
            .join(&artifact.url)
            .map_err(|error| UpdateError::Refused(format!("{}: {error}", artifact.url)))?;
        download::address(url.as_str())
    };
    let Some((version, release, artifact)) = releases()
        .filter(|(version, ..)| *version > current.max(refused.unwrap_or_default()))
        .max_by_key(|(version, ..)| *version)
    else {
        return Ok(None);
    };
    if artifact.size > MAX_PACKAGE {
        return Err(UpdateError::Refused("the package is too large".into()));
    }
    let wanted = place::REPLACES_AT_EXIT && !saved;
    let running = releases().find(|(version, ..)| wanted && *version == current);
    let current = running
        .map(|(.., artifact)| Ok::<_, UpdateError>((locate(artifact)?, artifact.clone())))
        .transpose()?;
    Ok(Some(Update {
        version: release.version.clone(),
        notes: release.notes.clone(),
        size: artifact.size + current.as_ref().map_or(0, |(_, artifact)| artifact.size),
        source: Some(Arc::new(Source {
            version,
            url: locate(artifact)?,
            artifact: artifact.clone(),
            current,
        })),
    }))
}

fn install_error(error: impl std::fmt::Display) -> UpdateError {
    UpdateError::Install(error.to_string())
}
