//! Files and processes on Linux and macOS.

use super::PATIENCE;
use crate::UpdateError;
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

/// Waits for the end of its input, then becomes `$@`. A line of input tells it
/// to give up.
const WAIT: &str = r#"read -r _ && exit 1; exec "$@" </dev/null"#;

/// Runs `program` once this process has ended, or never if that takes longer
/// than [`PATIENCE`].
pub fn start_after_exit(program: &OsStr, arguments: &[OsString]) -> io::Result<()> {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", WAIT, "sh"])
        .arg(program)
        .args(arguments)
        .stdin(Stdio::piped())
        // Closing the terminal's job must not take the new version with it.
        .process_group(0);
    // An AppImage sets these for the version it holds.
    for name in ["APPDIR", "APPIMAGE", "ARGV0"] {
        command.env_remove(name);
    }
    if let Some(dir) = std::env::var_os("OWD") {
        command.current_dir(dir).env_remove("OWD");
    }
    let mut child = command.spawn()?;
    // The system closes the pipe however this process ends.
    let pipe = child.stdin.take();
    std::thread::spawn(move || {
        std::thread::sleep(PATIENCE);
        if let Some(mut pipe) = pipe {
            let _ = pipe.write_all(b"stay\n");
        }
        let _ = child.wait();
    });
    Ok(())
}

/// Whether files can be made in `dir`, which is what replacing one takes.
pub fn check_writable(dir: &Path, app: &Path) -> Result<(), UpdateError> {
    let probe = dir.join(format!(".incular-update-{}", std::process::id()));
    File::create_new(&probe)
        .and_then(|_| fs::remove_file(&probe))
        .map_err(|_| UpdateError::ReadOnly(app.to_owned()))
}

/// Makes a rename in `dir` outlast a power cut. Not every file system can.
pub fn sync(dir: &Path) {
    let _ = File::open(dir).and_then(|dir| dir.sync_all());
}
