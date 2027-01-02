//! Recovery journal for a native Vulkan startup operation. Only code inside
//! the GPU driver path owns a live marker; app builders, idle time and normal
//! shutdown never do. A stale, complete record is consumed once on launch.
//! File locking distinguishes another live app process from a crashed one.
use std::{
    fs::{self, File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Write},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    sync::OnceLock,
};

const MAGIC: &[u8] = b"incular-vulkan-startup-v1\n";
const OPT_OUT: &str = "INCULAR_GPU_STARTUP_RECOVERY";

#[derive(Debug)]
struct Journal {
    dir: PathBuf,
    key: u64,
}

impl Journal {
    fn new(dir: PathBuf, key: u64) -> Option<Self> {
        // The dedicated directory belongs only to this application's cache.
        // Refuse a symlink, non-directory or unexpectedly shared directory.
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return None,
        }
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::symlink_metadata(&dir).ok()?;
        if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
            return None;
        }
        Some(Self { dir, key })
    }

    fn lock(&self) -> Option<File> {
        let path = self.dir.join("lock");
        if let Ok(meta) = fs::symlink_metadata(&path)
            && !meta.is_file()
        {
            return None;
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .ok()?;
        // Do not modify data through a possibly replaced path; this handle
        // only holds an advisory exclusive lock, released by the OS on exit.
        if !lock.metadata().ok()?.is_file() || lock.try_lock().is_err() {
            return None;
        }
        Some(lock)
    }

    fn marker(&self) -> PathBuf {
        self.dir.join("pending")
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&self.key.to_le_bytes());
        bytes
    }

    /// Consume only a valid record for this app/driver configuration. A lock
    /// held by another process is not evidence of an interrupted startup.
    fn take_interrupted(&self) -> bool {
        let Some(_lock) = self.lock() else {
            return false;
        };
        let path = self.marker();
        let expected = self.bytes();
        let valid = fs::symlink_metadata(&path)
            .ok()
            .filter(|meta| meta.is_file() && meta.len() == expected.len() as u64)
            .and_then(|_| File::open(&path).ok())
            .and_then(|file| {
                let mut data = Vec::new();
                file.take(expected.len() as u64 + 1)
                    .read_to_end(&mut data)
                    .ok()?;
                Some(data == expected)
            })
            .unwrap_or(false);
        // Delete stale, wrong-version or malformed records, never follow a link.
        let cleared = fs::remove_file(path).is_ok();
        valid && cleared
    }

    fn arm(&self) -> Option<Guard> {
        let lock = self.lock()?;
        let path = self.marker();
        let temp = self.dir.join("pending.tmp");
        let _ = fs::remove_file(&temp);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .ok()?;
        // A recovery hint only needs to survive termination of this
        // process. A complete write followed by atomic rename leaves a
        // coherent record in the kernel cache without forcing the disk to
        // flush on the startup/UI path. Power loss or a kernel crash may
        // lose the hint; that is intentionally not a durability promise.
        let published = file.write_all(&self.bytes()).is_ok() && fs::rename(&temp, &path).is_ok();
        if !published {
            let _ = fs::remove_file(&temp);
            return None;
        }
        Some(Guard {
            marker: path,
            _lock: lock,
        })
    }
}

pub(crate) struct Guard {
    marker: PathBuf,
    _lock: File,
}

impl Drop for Guard {
    fn drop(&mut self) {
        // Success, a normal error, cancellation, or unwinding all clear the
        // record. Fatal termination *during this operation* leaves a record;
        // it is a recovery hint, not proof the graphics driver caused it.
        let _ = fs::remove_file(&self.marker);
    }
}

#[cfg(target_os = "linux")]
fn hash_file_value(hasher: &mut DefaultHasher, path: &std::path::Path) {
    // Public kernel/driver metadata only; never read arbitrary files or device
    // serial numbers. Bound the reads even for a broken sysfs provider.
    if let Ok(file) = File::open(path) {
        let mut bytes = Vec::new();
        if file.take(4096).read_to_end(&mut bytes).is_ok() {
            bytes.hash(hasher);
        }
    }
}

fn identity() -> Option<(String, u64)> {
    let mut hasher = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut hasher);
    #[cfg(target_os = "linux")]
    let app = {
        let exe = std::env::current_exe().ok()?;
        let mut app_hash = DefaultHasher::new();
        exe.hash(&mut app_hash);
        let metadata = exe.metadata().ok()?;
        metadata.len().hash(&mut hasher);
        metadata.modified().ok()?.hash(&mut hasher);
        hash_file_value(
            &mut hasher,
            std::path::Path::new("/proc/sys/kernel/osrelease"),
        );
        // Include the public PCI vendor/device and bound driver's version
        // when exposed. Stable ordering, no UUIDs or hardware serials.
        let mut cards: Vec<_> = fs::read_dir("/sys/class/drm")
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| {
                let name = entry.file_name();
                name.to_str().is_some_and(|name| {
                    name.strip_prefix("card").is_some_and(|suffix| {
                        !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                    })
                })
            })
            .take(64)
            .map(|entry| entry.path())
            .collect();
        cards.sort();
        for card in cards {
            for field in ["vendor", "device", "driver/module/version"] {
                hash_file_value(&mut hasher, &card.join("device").join(field));
            }
        }
        for name in [
            "VK_ICD_FILENAMES",
            "VK_DRIVER_FILES",
            "MESA_LOADER_DRIVER_OVERRIDE",
        ] {
            std::env::var_os(name).hash(&mut hasher);
        }
        format!("gpu-startup-{:016x}", app_hash.finish())
    };
    #[cfg(target_os = "android")]
    let app = {
        // The shell installs Android's package-private cache root before an
        // app runs; OS/vendor build and public board/API identify the driver.
        // Values are hashed, never written or logged in plaintext.
        use crate::backend_policy::android_property;
        for name in [
            "ro.build.fingerprint",
            "ro.vendor.build.fingerprint",
            "ro.build.version.sdk",
            "ro.vendor.build.version.sdk",
            "ro.build.version.incremental",
            "ro.vendor.build.version.incremental",
            "ro.product.board",
            "ro.hardware",
        ] {
            android_property(name).hash(&mut hasher);
        }
        "gpu-startup".to_owned()
    };
    Some((app, hasher.finish()))
}

fn journal() -> Option<&'static Journal> {
    if std::env::var_os(OPT_OUT).is_some_and(|value| value == "0") {
        return None;
    }
    static JOURNAL: OnceLock<Option<Journal>> = OnceLock::new();
    JOURNAL
        .get_or_init(|| {
            let (app, key) = identity()?;
            let cache = incular_platform::application_cache_directory(&app)?;
            fs::create_dir_all(&cache).ok()?;
            Journal::new(cache.join("vulkan-startup-v1"), key)
        })
        .as_ref()
}

pub(crate) fn interrupted() -> bool {
    let interrupted = journal().is_some_and(Journal::take_interrupted);
    // A developer can explicitly discard a stale hint without deleting
    // other application cache files.
    interrupted && !std::env::var_os(OPT_OUT).is_some_and(|value| value == "clear")
}

pub(crate) fn arm() -> Option<Guard> {
    journal()?.arm()
}

#[cfg(test)]
#[path = "../tests/unit/gpu_startup.rs"]
mod tests;
