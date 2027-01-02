use anyhow::{Context, Result, bail};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

pub fn tool(name: &str) -> PathBuf {
    let variable = format!("INCULAR_{}", name.replace('-', "_").to_ascii_uppercase());
    if let Some(path) = std::env::var_os(variable) {
        return path.into();
    }
    // rustup's llvm-tools component supplies objcopy and strip.
    if matches!(name, "llvm-objcopy" | "llvm-strip")
        && let Ok(output) = Command::new("rustc").args(["--print", "sysroot"]).output()
        && output.status.success()
        && let Ok(root) = String::from_utf8(output.stdout)
        && let Ok(version) = Command::new("rustc").arg("-vV").output()
        && let Ok(version) = String::from_utf8(version.stdout)
        && let Some(host) = version.lines().find_map(|line| line.strip_prefix("host: "))
    {
        let path = Path::new(root.trim())
            .join("lib/rustlib")
            .join(host)
            .join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        if path.is_file() {
            return path;
        }
    }
    name.into()
}

pub fn arg_with(prefix: &str, path: &Path) -> OsString {
    let mut arg = OsString::from(prefix);
    arg.push(path);
    arg
}

/// Missing optional tool, as opposed to a tool that ran and rejected data.
#[derive(Debug, thiserror::Error)]
#[error("cannot run {0}; {1}")]
pub(super) struct MissingTool(String, &'static str);

pub fn installation(name: &str) -> &'static str {
    if name.contains("dsymutil") {
        "install Xcode command-line tools (xcode-select --install)"
    } else {
        "install LLVM tools (rustup component add llvm-tools-preview for objcopy/strip)"
    }
}

pub fn available(program: &Path) -> bool {
    // Check before asking Cargo to build debug information. A failed or
    // missing tool must not alter an ordinary release's profile.
    Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

pub fn output(command: &mut Command) -> Result<String> {
    command
        .env_remove("DEBUGINFOD_URLS")
        .env_remove("LLVM_SYMBOLIZER_OPTS");
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(|error| {
        if matches!(
            error.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
        ) {
            anyhow::Error::new(MissingTool(program.clone(), installation(&program)))
        } else {
            anyhow::Error::new(error).context(format!("could not run {program}"))
        }
    })?;
    if !output.status.success() {
        bail!(
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    String::from_utf8(output.stdout).context("symbol tool returned non-UTF-8 output")
}
