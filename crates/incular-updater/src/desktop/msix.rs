//! Windows: the system installs packages, and only once the app has ended.

use super::{Installation, PATIENCE, install_error, turn::OUTCOME};
use crate::UpdateError;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use incular_package::{PackageFormat, PackageInfo, Version};
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows::{
    ApplicationModel::{Package, PackageSignatureKind},
    Win32::{Foundation::ERROR_SUCCESS, Storage::Packaging::Appx::GetCurrentPackageFamilyName},
    core::PWSTR,
};

pub const EXTENSION: &str = "msix";
pub const REPLACES_AT_EXIT: bool = true;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Waits for the app to end, installs `INCULAR_PACKAGE` in its place, which may
/// be an older version, and starts what is then installed. The values come in
/// variables, so none of them can be read as code.
///
/// The locks are those of `turn`. With `INCULAR_NOW` the installer's is taken
/// before the app ends, which waits for it. Copies that run all the same are
/// never closed: the package waits on.
const INSTALL: &str = r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
function Lock($name) {
    $path = Join-Path $env:INCULAR_DIR $name
    # Copies look at the locks for a moment, and Windows frees those of an ended
    # process a little later.
    for ($left = 50; $left -gt 0; $left--) {
        $file = [IO.File]::Open($path, 'OpenOrCreate', 'ReadWrite', 'ReadWrite, Delete')
        try {
            $file.Lock(0, [long]::MaxValue)
            return $file
        } catch {
            $file.Dispose()
        }
        Start-Sleep -Milliseconds 100
    }
}
$installer = $null
if ($env:INCULAR_NOW) {
    $installer = Lock 'installer.lock'
    # Another one is at work.
    if (-not $installer) { exit 1 }
}
$app = Get-Process -Id $env:INCULAR_PROCESS -ErrorAction SilentlyContinue
if ($app -and -not $app.WaitForExit($env:INCULAR_PATIENCE)) { exit 1 }
if ($env:INCULAR_PACKAGE) {
    if (-not $installer) { $installer = Lock 'installer.lock' }
    if (-not $installer) { exit 1 }
    $outcome = 'busy'
    $running = Lock 'running.lock'
    if ($running) {
        for ($left = 20; ; $left--) {
            try {
                Add-AppxPackage -Path $env:INCULAR_PACKAGE -ForceUpdateFromAnyVersion
                $outcome = 'installed'
                break
            } catch {
                $outcome = "$_"
                # In use: the process that just ended counts for a moment.
                if ($left -le 0 -or $outcome -notmatch '0x80073D02') { break }
            }
            Start-Sleep -Milliseconds 500
        }
    }
    [IO.File]::WriteAllText((Join-Path $env:INCULAR_DIR 'outcome.txt'), $outcome)
    if ($running) { $running.Dispose() }
    $installer.Dispose()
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

/// Whether the Microsoft Store signed this process' package. The store updates
/// it then, and Windows refuses packages with another signature.
pub fn is_from_store() -> bool {
    Package::Current()
        .and_then(|package| package.SignatureKind())
        .is_ok_and(|kind| kind == PackageSignatureKind::Store)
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

    /// Windows has one copy of a package.
    pub fn path(&self) -> Option<&Path> {
        None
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
        _: Version,
    ) -> Result<(), UpdateError> {
        fs::rename(download, package).map_err(install_error)
    }

    /// Never called: see [`REPLACES_AT_EXIT`].
    pub fn replace(&self, _: &Path, _: Option<&Path>) -> Result<(), UpdateError> {
        Err(UpdateError::Install("Windows installs packages".into()))
    }

    pub fn relaunch(&self, _: &[OsString], installation: Option<Installation>) -> io::Result<()> {
        let mut command = powershell(INSTALL)?;
        command.env("INCULAR_APP", format!("{}!App", self.family));
        if let Some(Installation { package, now }) = installation {
            let dir = package.parent().unwrap_or(&package);
            // What an earlier installer said is not about this one.
            let _ = fs::remove_file(dir.join(OUTCOME));
            command
                .env("INCULAR_DIR", dir)
                .env("INCULAR_PACKAGE", &package);
            if now {
                command.env("INCULAR_NOW", "1");
            }
        }
        command.spawn().map(drop)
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
        .env_remove("INCULAR_NOW")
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
