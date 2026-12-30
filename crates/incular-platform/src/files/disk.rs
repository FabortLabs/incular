//! Folders on the disk of a native system.

use super::{
    FileHandle, FolderEntry, FolderRequest, Turn,
    folder::{Guard, UNFINISHED, relative},
    io_error,
};
use crate::device::{DeviceError, DeviceReply, spawn, spawn_blocking};
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) fn answer(root: &Path, guard: &Guard, request: FolderRequest) {
    let guard = guard.clone();
    match request {
        FolderRequest::Open { path, reply } => run(root.join(path), guard, reply, |path, guard| {
            Ok(path
                .is_file()
                .then(|| FileHandle::from_path(path).with_shared_guard(guard)))
        }),
        FolderRequest::Read { path, reply } => run(root.join(path), guard, reply, |path, _| {
            existing(fs::read(path))
        }),
        FolderRequest::Write { path, file, reply } => {
            run(root.join(path), guard, reply, move |path, _| {
                write(path, &file)
            });
        }
        FolderRequest::List { path, reply } => run(root.join(path), guard, reply, |path, _| {
            existing(list(path)).map(Option::unwrap_or_default)
        }),
        FolderRequest::Remove { path, reply } => run(root.join(path), guard, reply, |path, _| {
            existing(remove(path)).map(drop)
        }),
    }
}

/// Runs `work` on a thread that may wait, after the earlier work for `path`.
fn run<T: Send + 'static>(
    path: PathBuf,
    guard: Guard,
    reply: DeviceReply<T>,
    work: impl FnOnce(&Path, Guard) -> Result<T, DeviceError> + Send + 'static,
) {
    let mut turn = Turn::take(path.to_string_lossy());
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
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let folder = path.parent().unwrap_or(Path::new(""));
    fs::create_dir_all(folder).map_err(|error| io_error(&error))?;
    // Another process may write here too.
    let unfinished = folder.join(format!(
        "{UNFINISHED}{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let written = fill(&unfinished, file).and_then(|()| {
        // A file that the user picked may be private or a script.
        if let Ok(earlier) = fs::metadata(path) {
            let _ = fs::set_permissions(&unfinished, earlier.permissions());
        }
        fs::rename(&unfinished, path).map_err(|error| io_error(&error))
    });
    if written.is_err() {
        let _ = fs::remove_file(&unfinished);
    }
    written
}

fn fill(path: &Path, file: &FileHandle) -> Result<(), DeviceError> {
    let mut target = File::create_new(path).map_err(|error| io_error(&error))?;
    file.copy_to(&mut target)?;
    // Otherwise a power cut could leave the new name with no content.
    target.sync_all().map_err(|error| io_error(&error))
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
