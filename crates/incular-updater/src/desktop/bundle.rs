//! macOS: the app is a bundle, a directory that changes places with the new
//! one in one step.

pub use super::unix::start_after_exit;
use super::{Installation, install_error, state::remove, unix};
use crate::UpdateError;
use flate2::read::GzDecoder;
use incular_package::{PackageFormat, PackageInfo, Version};
use std::{
    ffi::{CString, OsStr, OsString},
    fs::{self, File},
    io,
    os::unix::ffi::OsStrExt,
    path::{Component, Path, PathBuf},
    process::Command,
};
use tar::{Archive, EntryType};

pub const EXTENSION: &str = "app";
pub const REPLACES_AT_EXIT: bool = false;
const MARKER: &str = "Contents/Resources";

/// Where a package says what it holds.
pub fn marker(executable: &Path) -> Option<PathBuf> {
    // Notes.app/Contents/MacOS/notes
    let bundle = executable.ancestors().nth(3)?;
    Some(bundle.join(MARKER).join(PackageInfo::FILE_NAME))
}

/// Stores for Linux and macOS bring other packages than these.
pub const fn is_from_store() -> bool {
    false
}

pub struct Place {
    bundle: PathBuf,
}

impl Place {
    pub fn find(executable: &Path, info: &PackageInfo) -> Option<Self> {
        let bundle = executable.ancestors().nth(3)?.canonicalize().ok()?;
        (info.format == PackageFormat::App).then_some(Self { bundle })
    }

    /// Which of the user's copies this is.
    pub fn path(&self) -> Option<&Path> {
        Some(&self.bundle)
    }

    pub fn data_dir(&self, id: &str) -> Option<PathBuf> {
        Some(directories::BaseDirs::new()?.data_local_dir().join(id))
    }

    fn dir(&self) -> &Path {
        self.bundle.parent().unwrap_or(Path::new("/"))
    }

    /// Fails for an app that the user opened from the disk image, or that macOS
    /// runs from a read-only copy because it was never moved after its
    /// download.
    pub fn check_writable(&self) -> Result<(), UpdateError> {
        unix::check_writable(self.dir(), &self.bundle)?;
        // Changing places changes the `..` of the bundle.
        unix::check_writable(&self.bundle, &self.bundle)
    }

    /// Makes `package` of a checked `download`, once it is known to hold the
    /// same app by the same developer.
    pub fn unpack(
        &self,
        download: &Path,
        package: &Path,
        info: &PackageInfo,
        version: Version,
    ) -> Result<(), UpdateError> {
        let dir = package.with_extension("part");
        let _ = remove(&dir);
        let result = self.unpack_in(&dir, download, package, info, version);
        let _ = remove(&dir);
        result
    }

    fn unpack_in(
        &self,
        dir: &Path,
        download: &Path,
        package: &Path,
        info: &PackageInfo,
        version: Version,
    ) -> Result<(), UpdateError> {
        let bundle = extract(download, dir)?;
        let marker = bundle.join(MARKER).join(PackageInfo::FILE_NAME);
        let held: PackageInfo = fs::read(marker)
            .map_err(|error| error.to_string())
            .and_then(|text| serde_json::from_slice(&text).map_err(|error| error.to_string()))
            .map_err(|error| UpdateError::Refused(format!("not a package of Incular: {error}")))?;
        check_held(&held, info, version)?;
        verify_signature(&self.bundle, &bundle)?;
        let _ = remove(package);
        fs::rename(&bundle, package).map_err(install_error)
    }

    /// Puts `package` in the place of the bundle, and that at `keep`.
    pub fn replace(&self, package: &Path, keep: Option<&Path>) -> Result<(), UpdateError> {
        self.try_replace(package, keep).map_err(install_error)
    }

    fn try_replace(&self, package: &Path, keep: Option<&Path>) -> io::Result<()> {
        let old = match exchange(package, &self.bundle) {
            Ok(()) => package.to_owned(),
            // The app is on another disk than the user's data.
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                let next = self.bundle.with_extension("update");
                let _ = remove(&next);
                let copied = copy(package, &next).and_then(|()| exchange(&next, &self.bundle));
                if copied.is_err() {
                    let _ = remove(&next);
                    return copied;
                }
                let _ = remove(package);
                next
            }
            Err(error) => return Err(error),
        };
        // The new version is in place. All that can fail now is keeping the
        // old one.
        if let Some(keep) = keep {
            let _ = remove(keep);
            let kept = fs::rename(&old, keep).or_else(|_| copy(&old, keep));
            if kept.is_err() {
                let _ = remove(keep);
            }
        }
        let _ = remove(&old);
        unix::sync(self.dir());
        Ok(())
    }

    pub fn relaunch(&self, arguments: &[OsString], _: Option<Installation>) -> io::Result<()> {
        let mut open = vec![OsString::from("-n"), self.bundle.clone().into()];
        if !arguments.is_empty() {
            open.push("--args".into());
            open.extend_from_slice(arguments);
        }
        start_after_exit(OsStr::new("/usr/bin/open"), &open)
    }
}

/// Checks that a package holds `version` of the app in `info`. Another version
/// would be offered and installed for ever.
pub fn check_held(
    held: &PackageInfo,
    info: &PackageInfo,
    version: Version,
) -> Result<(), UpdateError> {
    if held.id != info.id {
        return Err(UpdateError::Refused(format!("it holds {}", held.id)));
    }
    if held.version().ok() != Some(version) {
        return Err(UpdateError::Refused(format!(
            "the package holds {}+{}, not {version}",
            held.version, held.build
        )));
    }
    Ok(())
}

/// Unpacks the only bundle of a `.app.tar.gz` into the new directory `dir`.
/// Nothing in the archive reaches out of it.
pub fn extract(archive: &Path, dir: &Path) -> Result<PathBuf, UpdateError> {
    let refuse = |path: &Path| {
        let path = path.display();
        UpdateError::Refused(format!("{path} in the package leaves the package"))
    };
    fs::create_dir_all(dir).map_err(install_error)?;
    let file = File::open(archive).map_err(install_error)?;
    let mut archive = Archive::new(GzDecoder::new(io::BufReader::new(file)));
    for entry in archive.entries().map_err(install_error)? {
        let mut entry = entry.map_err(install_error)?;
        let path = entry.path().map_err(install_error)?.into_owned();
        match entry.header().entry_type() {
            EntryType::Regular | EntryType::Directory => {}
            EntryType::Symlink => {
                let target = entry
                    .link_name()
                    .map_err(install_error)?
                    .ok_or_else(|| refuse(&path))?;
                if !stays_inside(&path, &target) {
                    return Err(refuse(&path));
                }
            }
            // A bundle has no devices, pipes or hard links.
            _ => return Err(refuse(&path)),
        }
        // Skips paths with `..`, and never writes through a link that leads
        // out of `dir`.
        if !entry.unpack_in(dir).map_err(install_error)? {
            return Err(refuse(&path));
        }
    }
    let mut bundles = fs::read_dir(dir)
        .map_err(install_error)?
        .flatten()
        .map(|entry| entry.path());
    match (bundles.next(), bundles.next()) {
        (Some(bundle), None) if bundle.extension().is_some_and(|name| name == EXTENSION) => {
            Ok(bundle)
        }
        _ => Err(UpdateError::Refused(
            "the package is not one app bundle".into(),
        )),
    }
}

/// Whether the link at `path` to `target` stays in the bundle, the first part
/// of `path`.
fn stays_inside(path: &Path, target: &Path) -> bool {
    let named = |component: &Component<'_>| matches!(component, Component::Normal(_));
    // Without the link's own name and the bundle's.
    let Some(mut depth) = path.components().filter(named).count().checked_sub(2) else {
        return false;
    };
    for component in target.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    true
}

/// Checks the seal of `new`, and that the developer who signed `current` signed
/// it too.
fn verify_signature(current: &Path, new: &Path) -> Result<(), UpdateError> {
    let codesign = || Command::new("/usr/bin/codesign");
    let requirement = codesign()
        .args(["--display", "--requirements", "-"])
        .arg(current)
        .output()
        .map_err(install_error)?;
    if !requirement.status.success() {
        // Not the same as an app without a developer's certificate, which has
        // a requirement too.
        let message = String::from_utf8_lossy(&requirement.stderr);
        return Err(UpdateError::Install(format!(
            "the app's own code signature cannot be read: {}",
            message.trim()
        )));
    }
    let mut verify = codesign();
    verify.args(["--verify", "--deep", "--strict"]);
    if let Some(requirement) = designated(&String::from_utf8_lossy(&requirement.stdout)) {
        verify.arg(format!("-R={requirement}"));
    }
    let output = verify.arg(new).output().map_err(install_error)?;
    if output.status.success() {
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&output.stderr);
        Err(UpdateError::Refused(format!(
            "its code signature is not the app's: {}",
            message.trim()
        )))
    }
}

/// What macOS wants of every version of an app, from what `codesign` prints.
/// `None` without a developer's certificate: the requirement then names the one
/// build.
pub fn designated(output: &str) -> Option<&str> {
    output
        .lines()
        .find_map(|line| line.trim_start_matches("# ").strip_prefix("designated => "))
        .filter(|requirement| !requirement.starts_with("cdhash"))
}

/// Lets two directories change names in one step. Where the file system cannot,
/// the app is missing for a moment.
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    let path = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::from);
    let (a_name, b_name) = (path(a)?, path(b)?);
    // SAFETY: both are strings with a zero at the end that outlive the call.
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(a_name.as_ptr(), b_name.as_ptr(), libc::RENAME_SWAP) };
    // SAFETY: as above.
    #[cfg(target_os = "linux")]
    let result = unsafe {
        let here = libc::AT_FDCWD;
        libc::renameat2(
            here,
            a_name.as_ptr(),
            here,
            b_name.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if !matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        return Err(error);
    }
    let aside = b.with_extension("old");
    let _ = remove(&aside);
    fs::rename(b, &aside)?;
    if let Err(error) = fs::rename(a, b) {
        fs::rename(&aside, b)?;
        return Err(error);
    }
    fs::rename(aside, a)
}

/// Copies a bundle with its links and permissions.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let output = Command::new("/bin/cp")
        .arg("-pR")
        .args([from, to])
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&output.stderr);
        Err(io::Error::other(message.trim().to_owned()))
    }
}
