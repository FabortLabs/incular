//! Who may have the system install the package that waits, and when.
//!
//! The system replaces a package only while no copy of the app runs, and takes
//! some seconds in which the user sees nothing. Two locks keep the copies and
//! the installer apart. Each is free once its owner's process is gone:
//!
//! - `running.lock` is shared by all running copies.
//! - `installer.lock` belongs to the installer while it works. A copy that
//!   starts then ends at once: the installer starts the app when it is done.

use super::state::{Record, open_lock};
use incular_package::Version;
use std::{
    fs::{self, File, TryLockError},
    io,
    path::Path,
    time::{Duration, Instant},
};

const RUNNING: &str = "running.lock";
const INSTALLER: &str = "installer.lock";
/// The installer's last words, in a file.
pub const OUTCOME: &str = "outcome.txt";

fn taken(result: Result<(), TryLockError>) -> io::Result<bool> {
    match result {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// This process among the running copies, until it is dropped.
#[derive(Debug)]
pub struct Copy {
    running: File,
}

impl Copy {
    /// `None` while the app is being installed.
    pub fn enter(dir: &Path) -> io::Result<Option<Self>> {
        let running = open_lock(dir, RUNNING)?;
        // In this order: an installer that comes now finds this copy.
        if taken(running.try_lock_shared())? || is_installing(dir)? {
            return Ok(None);
        }
        Ok(Some(Self { running }))
    }

    /// Keeps other copies from starting, if none runs. [`share`](Self::share)
    /// lets them in again.
    pub fn alone(&self) -> io::Result<bool> {
        self.running.unlock()?;
        let others = taken(self.running.try_lock())?;
        if others {
            self.run_with_others()?;
        }
        Ok(!others)
    }

    /// Ends what [`alone`](Self::alone) began.
    pub fn share(&self) -> io::Result<()> {
        self.running.unlock()?;
        self.run_with_others()
    }

    /// Windows reports the unlocking of a file without a lock as an error, so
    /// this is for one without.
    fn run_with_others(&self) -> io::Result<()> {
        // Refused only while another copy looks whether it is alone, or an
        // installer begins.
        taken(self.running.try_lock_shared()).map(drop)
    }
}

/// Whether an installer is at work.
pub fn is_installing(dir: &Path) -> io::Result<bool> {
    taken(open_lock(dir, INSTALLER)?.try_lock_shared())
}

/// Waits until an installer is at work. Whether one came in time.
pub fn wait_for_installer(dir: &Path, patience: Duration) -> bool {
    let start = Instant::now();
    loop {
        if is_installing(dir).unwrap_or(false) {
            return true;
        }
        if start.elapsed() > patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// How an installation ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    /// Copies of the app were running, so it was not tried.
    Busy,
    Failed(String),
}

/// Takes what the last installer left, if it got to the end.
pub fn outcome(dir: &Path) -> Option<Outcome> {
    let path = dir.join(OUTCOME);
    let text = fs::read_to_string(&path).ok()?;
    let _ = fs::remove_file(path);
    Some(match text.trim_start_matches('\u{feff}').trim() {
        "installed" => Outcome::Installed,
        "busy" => Outcome::Busy,
        "" => Outcome::Failed(SILENT.into()),
        reason => Outcome::Failed(reason.into()),
    })
}

const SILENT: &str = "the system did not say why";

/// What a start has to do about the package that waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Nothing, or nothing now.
    Run,
    /// Have this version installed, unless other copies run.
    Install(Version),
    /// The installation failed.
    Report(String),
}

/// Brings `record` up to date with the version that runs and the installer's
/// `outcome`.
pub fn settle(record: &mut Record, running: Version, outcome: Option<Outcome>) -> Next {
    let Some(waiting) = &mut record.waiting else {
        return Next::Run;
    };
    if waiting.version == running {
        record.waiting = None;
        return Next::Run;
    }
    let reason = match outcome {
        Some(Outcome::Busy) => {
            // Not at once: what kept the installer out may still be there.
            waiting.tried = false;
            return Next::Run;
        }
        None if !waiting.tried => return Next::Install(waiting.version),
        // The installer was ended before it could say anything.
        None => SILENT.into(),
        Some(Outcome::Failed(reason)) => reason,
        Some(Outcome::Installed) => {
            // It would be offered, and installed, for ever.
            let promised = waiting.version;
            record.refused = record.refused.max(Some(promised));
            // Nor is it a way back.
            record.left = None;
            format!("the package holds {running}, not {promised}")
        }
    };
    record.drop_waiting(running);
    Next::Report(reason)
}
