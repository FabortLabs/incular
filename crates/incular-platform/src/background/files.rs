//! What native systems keep and look up the same way.

#![cfg(not(target_arch = "wasm32"))]

use crate::device::{DeviceError, DeviceFuture, spawn_blocking};
use std::{
    collections::BTreeMap,
    fs, io,
    net::{Ipv4Addr, Ipv6Addr, UdpSocket},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

/// Keeps the records of [`BackgroundHost`](super::BackgroundHost) in a file.
#[derive(Clone, Debug)]
pub struct FileStore {
    /// Without a place of the app's own, they last as long as it runs.
    path: Option<PathBuf>,
    /// The records, once read.
    records: Arc<Mutex<Option<BTreeMap<String, String>>>>,
}

impl FileStore {
    /// A store in `directory`, which is made when needed.
    #[must_use]
    pub fn new(directory: Option<PathBuf>) -> Self {
        Self {
            path: directory.map(|directory| directory.join("background-tasks.json")),
            records: Arc::default(),
        }
    }

    pub fn load(&self) -> DeviceFuture<Vec<String>> {
        self.with(|_, records| Ok(records.values().cloned().collect()))
    }

    pub fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()> {
        let name = name.to_owned();
        self.with(move |path, records| {
            match record {
                Some(record) => drop(records.insert(name, record)),
                None => drop(records.remove(&name)),
            }
            path.map_or(Ok(()), |path| write(path, records))
        })
    }

    fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(Option<&Path>, &mut BTreeMap<String, String>) -> io::Result<T>
        + Send
        + 'static,
    ) -> DeviceFuture<T> {
        let store = self.clone();
        spawn_blocking(move || {
            let mut records = store.records.lock().unwrap_or_else(PoisonError::into_inner);
            let path = store.path.as_deref();
            let records = match &mut *records {
                Some(records) => records,
                none => none.insert(
                    path.map(read)
                        .transpose()
                        .map_err(error)?
                        .unwrap_or_default(),
                ),
            };
            work(path, records).map_err(error)
        })
    }
}

/// A file that something else has damaged counts as empty: the app schedules
/// its tasks again at its next start.
fn read(path: &Path) -> io::Result<BTreeMap<String, String>> {
    match fs::read(path) {
        Ok(json) => Ok(serde_json::from_slice(&json).unwrap_or_default()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error),
    }
}

/// Never leaves half a file.
fn write(path: &Path, records: &BTreeMap<String, String>) -> io::Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let new = path.with_extension("new");
    fs::write(&new, serde_json::to_vec(records)?)?;
    fs::rename(new, path)
}

fn error(error: io::Error) -> DeviceError {
    DeviceError::Platform {
        code: error.raw_os_error().unwrap_or(0).into(),
        message: format!("cannot keep the background tasks: {error}"),
    }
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
