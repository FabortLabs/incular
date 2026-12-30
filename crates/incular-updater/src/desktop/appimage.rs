//! Linux: the app is one AppImage file, which a rename replaces while it runs.

pub use super::unix::start_after_exit;
use super::{Installation, install_error, unix};
use crate::UpdateError;
use incular_package::{PackageFormat, PackageInfo, Version};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

pub const EXTENSION: &str = "AppImage";
pub const REPLACES_AT_EXIT: bool = false;

/// Where a package says what it holds.
pub fn marker(executable: &Path) -> Option<PathBuf> {
    Some(executable.with_file_name(PackageInfo::FILE_NAME))
}

/// Stores for Linux and macOS bring other packages than these.
pub const fn is_from_store() -> bool {
    false
}

pub struct Place {
    file: PathBuf,
}

impl Place {
    pub fn find(executable: &Path, info: &PackageInfo) -> Option<Self> {
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        Self::new(
            executable,
            info,
            &variable("APPIMAGE")?,
            &variable("APPDIR")?,
        )
    }

    /// `file` is the AppImage that is mounted at `mounted`. An AppImage passes
    /// both on to what it starts, so they may belong to another app.
    pub fn new(executable: &Path, info: &PackageInfo, file: &Path, mounted: &Path) -> Option<Self> {
        let inside = executable.starts_with(mounted.canonicalize().ok()?);
        (info.format == PackageFormat::AppImage && inside).then_some(())?;
        // A link to the file stays one.
        let file = file.canonicalize().ok()?;
        Some(Self { file })
    }

    /// Which of the user's copies this is.
    pub fn path(&self) -> Option<&Path> {
        Some(&self.file)
    }

    pub fn data_dir(&self, id: &str) -> Option<PathBuf> {
        Some(directories::BaseDirs::new()?.data_local_dir().join(id))
    }

    fn dir(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("/"))
    }

    pub fn check_writable(&self) -> Result<(), UpdateError> {
        unix::check_writable(self.dir(), &self.file)
    }

    /// Makes `package` of a checked `download`.
    pub fn unpack(
        &self,
        download: &Path,
        package: &Path,
        _: &PackageInfo,
        _: Version,
    ) -> Result<(), UpdateError> {
        fs::rename(download, package).map_err(install_error)
    }

    /// Puts `package` in the place of the AppImage, and that at `keep`.
    /// Whenever this is cut short, the file is the old one or the new one.
    pub fn replace(&self, package: &Path, keep: Option<&Path>) -> Result<(), UpdateError> {
        self.try_replace(package, keep).map_err(install_error)
    }

    fn try_replace(&self, package: &Path, keep: Option<&Path>) -> io::Result<()> {
        if let Some(keep) = keep {
            let next = keep.with_extension("part");
            let _ = fs::remove_file(&next);
            copy(&self.file, &next)?;
            fs::rename(next, keep)?;
        }
        let mode = fs::metadata(&self.file)?.permissions().mode();
        let mut name = OsString::from(".");
        name.push(self.file.file_name().unwrap_or(OsStr::new("app")));
        name.push(".update");
        let next = self.file.with_file_name(name);
        let _ = fs::remove_file(&next);
        let result = copy(package, &next)
            .and_then(|()| {
                fs::set_permissions(&next, fs::Permissions::from_mode(mode | 0o100))?;
                fs::rename(&next, &self.file)
            })
            .inspect_err(|_| {
                let _ = fs::remove_file(&next);
            });
        unix::sync(self.dir());
        result
    }

    pub fn relaunch(&self, arguments: &[OsString], _: Option<Installation>) -> io::Result<()> {
        start_after_exit(self.file.as_os_str(), arguments)
    }
}

/// Copies to a new file, or gives the same file a second name when it can.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    File::open(to)?.sync_all()
}
