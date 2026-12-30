//! Windows: the system installs packages, and only once the app has ended.

use super::{PATIENCE, install_error};
use crate::UpdateError;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use incular_package::{PackageFormat, PackageInfo};
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows::{
    Win32::{Foundation::ERROR_SUCCESS, Storage::Packaging::Appx::GetCurrentPackageFamilyName},
    core::PWSTR,
};

pub const EXTENSION: &str = "msix";
pub const REPLACES_AT_EXIT: bool = true;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Holds why the last installation failed, beside the packages.
const FAILURE: &str = "failure.txt";

/// Waits for the app to end, installs `INCULAR_PACKAGE` in its place, which may
/// be an older version, and starts what is then installed. The values come in
/// variables, so none of them can be read as code.
const INSTALL: &str = r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$app = Get-Process -Id $env:INCULAR_PROCESS -ErrorAction SilentlyContinue
if ($app -and -not $app.WaitForExit($env:INCULAR_PATIENCE)) { exit 1 }
if ($env:INCULAR_PACKAGE) {
    try {
        Add-AppxPackage -Path $env:INCULAR_PACKAGE -ForceUpdateFromAnyVersion -ForceApplicationShutdown
    } catch {
        Set-Content -LiteralPath $env:INCULAR_FAILURE -Value "$_" -Encoding UTF8
    }
}
Start-Process explorer.exe -ArgumentList "shell:AppsFolder\$env:INCULAR_APP"
"#;

/// Waits for the app to end, then starts a program.
const START: &str = r"
$app = Get-Process -Id $env:INCULAR_PROCESS -ErrorAction SilentlyContinue
if ($app -and -not $app.WaitForExit($env:INCULAR_PATIENCE)) { exit 1 }
Start-Process -FilePath $env:INCULAR_APP
";

/// Where a package says what it holds.
pub fn marker(executable: &Path) -> Option<PathBuf> {
    Some(executable.with_file_name(PackageInfo::FILE_NAME))
}

pub struct Place {
    /// The package's name with the publisher's hash, the same in all versions.
    family: String,
}

impl Place {
    pub fn find(_: &Path, info: &PackageInfo) -> Option<Self> {
        (info.format == PackageFormat::Msix).then_some(())?;
        family().map(|family| Self { family })
    }

    /// The package's own directory. Unlike the rest of `AppData`, which a
    /// package sees through a layer of its own, its path is the same outside.
    pub fn data_dir(&self, _: &str) -> Option<PathBuf> {
        let packages = directories::BaseDirs::new()?
            .data_local_dir()
            .join("Packages");
        Some(packages.join(&self.family).join("LocalState"))
    }

    /// The system decides, when it installs the package.
    pub fn check_writable(&self) -> Result<(), UpdateError> {
        Ok(())
    }

    /// Makes `package` of a checked `download`. Windows checks its signature.
    pub fn unpack(
        &self,
        download: &Path,
        package: &Path,
        _: &PackageInfo,
    ) -> Result<(), UpdateError> {
        fs::rename(download, package).map_err(install_error)
    }

    /// Never called: see [`REPLACES_AT_EXIT`].
    pub fn replace(&self, _: &Path, _: Option<&Path>) -> Result<(), UpdateError> {
        Err(UpdateError::Install("Windows installs packages".into()))
    }

    pub fn relaunch(&self, _: &[OsString], package: Option<&Path>) -> io::Result<()> {
        let mut command = powershell(INSTALL)?;
        command.env("INCULAR_APP", format!("{}!App", self.family));
        if let Some(package) = package {
            let failure = package.with_file_name(FAILURE);
            let _ = fs::remove_file(&failure);
            command
                .env("INCULAR_PACKAGE", package)
                .env("INCULAR_FAILURE", failure);
        }
        command.spawn().map(drop)
    }

    /// Why the system refused the waiting package.
    pub fn failure(&self, dir: &Path) -> String {
        let path = dir.join(FAILURE);
        let text = fs::read_to_string(&path).unwrap_or_default();
        let _ = fs::remove_file(path);
        let text = text.trim_start_matches('\u{feff}').trim();
        if text.is_empty() {
            "Windows did not say why".into()
        } else {
            text.into()
        }
    }
}

/// Runs `program` once this process has ended, or never if that takes longer
/// than [`PATIENCE`].
/// `Start-Process` cannot quote arguments, so there are none.
pub fn start_after_exit(program: &OsStr, _: &[OsString]) -> io::Result<()> {
    let mut command = powershell(START)?;
    command.env("INCULAR_APP", program).spawn().map(drop)
}

/// `script` in Windows' own PowerShell, without a window. A program that is not
/// part of the package runs outside it, so the installation does not end it
/// with the app.
fn powershell(script: &str) -> io::Result<Command> {
    let windows = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("SystemRoot is not set"))?;
    let program = windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut command = Command::new(program);
    command
        .args(["-NoProfile", "-NonInteractive"])
        // By default Windows runs no scripts, not even those in the module that
        // installs packages. This holds for the one process.
        .args(["-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(BASE64.encode(script))
        .env("INCULAR_PROCESS", std::process::id().to_string())
        .env("INCULAR_PATIENCE", PATIENCE.as_millis().to_string())
        .env_remove("INCULAR_PACKAGE")
        // Another PowerShell's modules do not load in this one.
        .env_remove("PSModulePath")
        // The app's own directory goes with the old version.
        .current_dir(windows)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

/// The family of the package that this process runs in.
fn family() -> Option<String> {
    // The longest there is has 64 characters.
    let mut buffer = [0_u16; 128];
    let mut length = u32::try_from(buffer.len()).ok()?;
    // SAFETY: `buffer` has room for `length` characters, and both outlive the
    // call.
    let result =
        unsafe { GetCurrentPackageFamilyName(&raw mut length, Some(PWSTR(buffer.as_mut_ptr()))) };
    (result == ERROR_SUCCESS).then_some(())?;
    // The length counts the zero at the end.
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    String::from_utf16(buffer.get(..length)?).ok()
}
