//! What native systems keep and look up the same way.

#![cfg(not(target_arch = "wasm32"))]

use super::TaskLock;
use crate::device::{DeviceError, DeviceFuture, spawn_blocking};
use std::{
    collections::BTreeMap,
    fs::{self, File, TryLockError},
    hash::{DefaultHasher, Hash as _, Hasher as _},
    io,
    net::{Ipv4Addr, Ipv6Addr, UdpSocket},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Once, PoisonError},
};

type Records = BTreeMap<String, String>;

/// Keeps the records of [`BackgroundHost`](super::BackgroundHost) in a file,
/// which several processes of the app may share.
#[derive(Clone, Debug)]
pub struct FileStore(Arc<Place>);

#[derive(Debug)]
enum Place {
    Directory(PathBuf),
    /// Without a place of the app's own, they last as long as it runs.
    Memory(Mutex<Records>),
}

impl FileStore {
    /// A store in `directory`, which is made when needed.
    #[must_use]
    pub fn new(directory: Option<PathBuf>) -> Self {
        Self(Arc::new(directory.map_or_else(
            || Place::Memory(Mutex::default()),
            Place::Directory,
        )))
    }

    pub fn load(&self) -> DeviceFuture<Vec<String>> {
        self.with(|place| {
            Ok(match place {
                Place::Directory(directory) => {
                    let _turn = turn(directory)?;
                    read(directory)?.into_values().collect()
                }
                Place::Memory(records) => {
                    let records = records.lock().unwrap_or_else(PoisonError::into_inner);
                    records.values().cloned().collect()
                }
            })
        })
    }

    pub fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()> {
        let name = name.to_owned();
        let change = move |records: &mut Records| match record {
            Some(record) => drop(records.insert(name, record)),
            None => drop(records.remove(&name)),
        };
        self.with(move |place| match place {
            Place::Directory(directory) => {
                // Another process may have changed the others since.
                let _turn = turn(directory)?;
                let mut records = read(directory)?;
                change(&mut records);
                write(directory, &records)
            }
            Place::Memory(records) => {
                static WARNING: Once = Once::new();
                WARNING.call_once(|| {
                    eprintln!(
                        "Incular: background tasks are forgotten when the app ends, because it \
                         has no ID; build it with `cargo incular`, or set INCULAR_APP_ID"
                    );
                });
                change(&mut records.lock().unwrap_or_else(PoisonError::into_inner));
                Ok(())
            }
        })
    }

    /// Keeps other processes from running the task `name`. The system lets go of
    /// it if this one ends.
    pub fn lock(&self, name: &str) -> DeviceFuture<Option<TaskLock>> {
        // A name may hold what a file's cannot. Two with the same number only
        // wait for each other.
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        let file = format!("background-task-{:016x}.lock", hasher.finish());
        self.with(move |place| {
            let Place::Directory(directory) = place else {
                return Ok(Some(Box::new(()) as TaskLock));
            };
            let file = open(directory, &file)?;
            match file.try_lock() {
                Err(TryLockError::WouldBlock) => Ok(None),
                Err(TryLockError::Error(error)) if error.kind() != io::ErrorKind::Unsupported => {
                    Err(error)
                }
                // Not all file systems have locks, and few apps run twice.
                _ => Ok(Some(Box::new(file) as TaskLock)),
            }
        })
    }

    fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Place) -> io::Result<T> + Send + 'static,
    ) -> DeviceFuture<T> {
        let place = self.0.clone();
        spawn_blocking(move || {
            work(&place).map_err(|error| DeviceError::Platform {
                code: error.raw_os_error().unwrap_or(0).into(),
                message: format!("cannot keep the background tasks: {error}"),
            })
        })
    }
}

/// Waits until no other process uses the records, and keeps them away until the
/// result is dropped.
fn turn(directory: &Path) -> io::Result<File> {
    let file = open(directory, "background-tasks.lock")?;
    match file.lock() {
        Err(error) if error.kind() != io::ErrorKind::Unsupported => Err(error),
        _ => Ok(file),
    }
}

/// A file that is only there to be locked.
fn open(directory: &Path, name: &str) -> io::Result<File> {
    fs::create_dir_all(directory)?;
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory.join(name))
}

const FILE: &str = "background-tasks.json";

/// A file that something else has damaged counts as empty: the app schedules
/// its tasks again at its next start.
fn read(directory: &Path) -> io::Result<Records> {
    match fs::read(directory.join(FILE)) {
        Ok(json) => Ok(serde_json::from_slice(&json).unwrap_or_default()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Records::new()),
        Err(error) => Err(error),
    }
}

/// Never leaves half a file.
fn write(directory: &Path, records: &Records) -> io::Result<()> {
    let new = directory.join("background-tasks.new");
    fs::write(&new, serde_json::to_vec(records)?)?;
    fs::rename(new, directory.join(FILE))
}

/// Whether the device has a way to other networks. Asks the system for a route
/// to an address that nobody has, which sends nothing.
#[must_use]
pub fn is_online() -> bool {
    let routes = |local: UdpSocket, remote: (std::net::IpAddr, u16)| local.connect(remote).is_ok();
    let v4 = Ipv4Addr::new(192, 0, 2, 1);
    let v6 = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1);
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).is_ok_and(|local| routes(local, (v4.into(), 9)))
        || UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))
            .is_ok_and(|local| routes(local, (v6.into(), 9)))
}
