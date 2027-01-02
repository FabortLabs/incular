//! Folders on the disk of a native system.

use super::{
    FileHandle, FolderEntry, FolderRequest, Turn,
    folder::{Guard, UNFINISHED, relative},
    io_error,
};
use crate::device::{DeviceError, DeviceReply, spawn, spawn_blocking};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions, Permissions},
    hash::{BuildHasher as _, Hasher as _, RandomState},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Duration,
};

/// After this long, nobody works on an unfinished file any more.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) fn answer(root: &Path, guard: &Guard, request: FolderRequest) {
    let guard = guard.clone();
    match request {
        FolderRequest::Open { path, reply } => run(root.join(path), guard, reply, |path, guard| {
            Ok(path
                .is_file()
                .then(|| FileHandle::from_path(path).with_shared_guard(guard)))
        }),
        FolderRequest::Read { path, reply } => run(root.join(path), guard, reply, |path, _| {
            existing(fs::read(path)).or_else(|error| {
                // Each system has its own error for a folder.
                if path.is_dir() { Ok(None) } else { Err(error) }
            })
        }),
        FolderRequest::Write { path, file, reply } => {
            run(root.join(path), guard, reply, move |path, _| {
                write(path, &file)
            });
        }
        FolderRequest::List { path, reply } => run(root.join(path), guard, reply, |path, _| {
            existing(list(path)).map(Option::unwrap_or_default)
        }),
        FolderRequest::Remove { path, reply } => {
            let path = root.join(path);
            let turn = Turn::take_folder(turn_key(&path));
            run_in(turn, path, guard, reply, |path, _| {
                existing(remove(path)).map(drop)
            });
        }
    }
}

/// These systems take `A` and `a` for the same file.
fn turn_key(path: &Path) -> String {
    let key = path.to_string_lossy();
    if cfg!(any(windows, target_os = "macos")) {
        key.to_lowercase()
    } else {
        key.into_owned()
    }
}

/// Runs `work` on a thread that may wait, after the earlier work for `path`.
fn run<T: Send + 'static>(
    path: PathBuf,
    guard: Guard,
    reply: DeviceReply<T>,
    work: impl FnOnce(&Path, Guard) -> Result<T, DeviceError> + Send + 'static,
) {
    run_in(Turn::take(turn_key(&path)), path, guard, reply, work);
}

fn run_in<T: Send + 'static>(
    mut turn: Turn,
    path: PathBuf,
    guard: Guard,
    reply: DeviceReply<T>,
    work: impl FnOnce(&Path, Guard) -> Result<T, DeviceError> + Send + 'static,
) {
    drop(spawn(async move {
        turn.ready().await;
        let kept = guard.clone();
        reply.send(spawn_blocking(move || work(&path, kept)).await);
        drop((turn, guard));
        Ok(())
    }));
}

/// `None` for a file that is not there.
fn existing<T>(result: io::Result<T>) -> Result<Option<T>, DeviceError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(io_error(&error)),
    }
}

/// Writes beside the file and then takes its place, so that nobody ever sees a
/// part of it.
fn write(path: &Path, file: &FileHandle) -> Result<(), DeviceError> {
    let folder = path.parent().unwrap_or(Path::new(""));
    fs::create_dir_all(folder).map_err(|error| io_error(&error))?;
    remove_abandoned(folder);
    let earlier = fs::metadata(path).ok().map(|file| file.permissions());
    let (unfinished, target) =
        create_beside(path, earlier.as_ref()).map_err(|error| io_error(&error))?;
    fill(&unfinished, target, earlier, file)?;
    fs::rename(&unfinished, path).map_err(|error| {
        let _ = fs::remove_file(&unfinished);
        io_error(&error)
    })
}

/// Writes `file` to `path`, which the user chose in a save dialog, for native
/// hosts. An earlier file stays whole until all of the new one is on the disk,
/// unless the system lets the app write only that one file.
///
/// # Errors
///
/// Those of the disk and of `file`.
pub fn replace_file(path: &Path, file: &FileHandle) -> Result<(), DeviceError> {
    let in_place = || {
        let target = File::create(path).map_err(|error| io_error(&error))?;
        copy(target, file)
    };
    let target = if path.is_symlink() {
        // The user means the file, so the link stays.
        let Ok(target) = fs::canonicalize(path) else {
            return in_place();
        };
        target
    } else {
        path.to_owned()
    };
    let earlier = match fs::metadata(&target) {
        Ok(earlier) if earlier.is_file() => {
            // Renaming would also replace a file that is protected.
            OpenOptions::new()
                .write(true)
                .open(&target)
                .map_err(|error| io_error(&error))?;
            Some(earlier.permissions())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        _ => return in_place(),
    };
    // A sandbox may allow nothing beside the file.
    let Ok((unfinished, beside)) = create_beside(&target, earlier.as_ref()) else {
        return in_place();
    };
    fill(&unfinished, beside, earlier, file)?;
    if fs::rename(&unfinished, &target).is_err() {
        let _ = fs::remove_file(&unfinished);
        return in_place();
    }
    Ok(())
}

/// The name is random because process IDs repeat, in a container even at each
/// start, and copies of the app in different containers can share a folder.
fn create_beside(path: &Path, earlier: Option<&Permissions>) -> io::Result<(PathBuf, File)> {
    let random = RandomState::new().build_hasher().finish();
    let unfinished = path.with_file_name(format!("{UNFINISHED}{random:016x}"));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // The new content of a private file is private from the start.
    #[cfg(unix)]
    if let Some(earlier) = earlier {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        options.mode(earlier.mode() & 0o777);
    }
    #[cfg(not(unix))]
    let _ = earlier;
    let file = options.open(&unfinished)?;
    Ok((unfinished, file))
}

/// Writes all of an unfinished file, or removes it.
fn fill(
    unfinished: &Path,
    target: File,
    earlier: Option<Permissions>,
    file: &FileHandle,
) -> Result<(), DeviceError> {
    let copied = copy(target, file);
    if copied.is_err() {
        let _ = fs::remove_file(unfinished);
    } else if let Some(earlier) = earlier {
        // It may be a script.
        let _ = fs::set_permissions(unfinished, earlier);
    }
    copied
}

fn copy(mut target: File, file: &FileHandle) -> Result<(), DeviceError> {
    file.copy_to(&mut target)?;
    // Otherwise a power cut could leave the new name with no content.
    match target.sync_all() {
        Err(error) if !cannot_sync(&error) => Err(io_error(&error)),
        _ => Ok(()),
    }
}

/// Some network and USB drives do not offer to sync.
fn cannot_sync(error: &io::Error) -> bool {
    const ENOTTY: i32 = 25;
    const ENOTSUP: i32 = 45;
    matches!(
        error.kind(),
        ErrorKind::InvalidInput | ErrorKind::Unsupported
    ) || (cfg!(target_vendor = "apple") && matches!(error.raw_os_error(), Some(ENOTTY | ENOTSUP)))
}

/// Removes what a crash left behind, at the first write to each folder.
fn remove_abandoned(folder: &Path) {
    static SEEN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    let is_first = seen.insert(folder.to_owned());
    drop(seen);
    if !is_first {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        // Another process may still write a recent one.
        let is_old = || {
            let changed = entry.metadata().and_then(|file| file.modified()).ok()?;
            Some(changed.elapsed().ok()? > ABANDONED)
        };
        if entry
            .file_name()
            .to_str()
            .is_some_and(FolderEntry::is_unfinished)
            && is_old() == Some(true)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn list(path: &Path) -> io::Result<Vec<FolderEntry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        // The app could not name the others.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if FolderEntry::is_unfinished(&name) || relative(&name).is_err() {
            continue;
        }
        // Follows links. One that leads nowhere, or was just removed, is left out.
        let Ok(metadata) = fs::metadata(entry.path()) else {
            continue;
        };
        entries.push(if metadata.is_dir() {
            FolderEntry::folder(name)
        } else {
            FolderEntry::file(name, Some(metadata.len()))
        });
    }
    entries.sort();
    Ok(entries)
}

fn remove(path: &Path) -> io::Result<()> {
    // Does not follow a link: what it leads to is not in the folder.
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}
