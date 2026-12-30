//! `cargo incular doctor`: what each platform's builds still need, and how
//! to install it.

use crate::{android, package, process, web};
use std::{path::Path, process::Command};

/// One check's result.
#[derive(Debug)]
enum Status {
    /// Found, with what was found.
    Ok(String),
    /// Missing, with how to install it. Counts as a failure.
    Missing(String),
    /// Missing but optional, with what it would add and how to install it.
    Optional(String),
}

struct Report {
    failed: bool,
}

impl Report {
    fn section(&self, title: &str) {
        println!("\n{title}");
    }

    fn check(&mut self, name: &str, status: Status) {
        let (mark, detail) = match &status {
            Status::Ok(found) => ("ok", found),
            Status::Missing(fix) => {
                self.failed = true;
                ("missing", fix)
            }
            Status::Optional(fix) => ("optional", fix),
        };
        println!("  {mark:>8}  {name}: {detail}");
    }
}

/// Prints every check; false when something a platform needs is missing.
#[must_use]
pub fn run() -> bool {
    let mut report = Report { failed: false };
    let installed_targets =
        process::probe(Command::new("rustup").args(["target", "list", "--installed"]));
    let target = |triple: &str| match &installed_targets {
        Some(list) if list.lines().any(|line| line.trim() == triple) => {
            Status::Ok("installed".into())
        }
        Some(_) => Status::Missing(format!("rustup target add {triple}")),
        None => Status::Missing(format!("install rustup, then `rustup target add {triple}`")),
    };

    report.section("Desktop");
    report.check(
        "cargo",
        version_of(
            Command::new("cargo").arg("--version"),
            "cargo",
            "install Rust from https://rustup.rs",
        ),
    );
    report.check(
        "dx (hot reload)",
        match process::probe(Command::new("dx").arg("--version")) {
            Some(version) => Status::Ok(line_starting(&version, "dx")),
            None => Status::Optional(
                "`cargo install dioxus-cli --locked` adds hot reload to `cargo incular run`".into(),
            ),
        },
    );

    report.section("Installers");
    for (tool, found, fix) in installer_tools() {
        report.check(
            tool,
            if found {
                Status::Ok("found".into())
            } else {
                Status::Optional(fix.into())
            },
        );
    }

    report.section("Android");
    let sdk = android::sdk_dir();
    report.check(
        "SDK",
        match &sdk {
            Some(sdk) => Status::Ok(sdk.display().to_string()),
            None => Status::Missing(
                "install Android Studio (or the command-line tools) and set ANDROID_HOME".into(),
            ),
        },
    );
    if let Some(sdk) = &sdk {
        report.check(
            "NDK",
            match android::ndk_dir(sdk) {
                Some(ndk) => Status::Ok(ndk.display().to_string()),
                None => Status::Missing("sdkmanager \"ndk;28.2.13676358\"".into()),
            },
        );
        let adb = sdk
            .join("platform-tools")
            .join(format!("adb{}", std::env::consts::EXE_SUFFIX));
        report.check(
            "adb",
            if adb.is_file() {
                Status::Ok(adb.display().to_string())
            } else {
                Status::Missing("sdkmanager platform-tools".into())
            },
        );
    }
    report.check("JDK 17+", java());
    let gradle = std::env::var_os("INCULAR_GRADLE").unwrap_or_else(|| {
        if cfg!(windows) {
            "gradle.bat"
        } else {
            "gradle"
        }
        .into()
    });
    report.check(
        "Gradle",
        version_of(
            Command::new(&gradle).arg("--version"),
            "Gradle",
            "install Gradle 8.9 or newer, or point INCULAR_GRADLE at one",
        ),
    );
    for triple in ["aarch64-linux-android", "x86_64-linux-android"] {
        report.check(triple, target(triple));
    }

    report.section("iOS");
    if cfg!(target_os = "macos") {
        report.check(
            "Xcode",
            version_of(
                Command::new("xcodebuild").arg("-version"),
                "Xcode",
                "install Xcode from the App Store, then `sudo xcode-select -s /Applications/Xcode.app`",
            ),
        );
        report.check(
            "booted simulator",
            match process::probe(
                Command::new("xcrun").args(["simctl", "list", "devices", "booted"]),
            ) {
                Some(list) if list.contains("(Booted)") => Status::Ok("found".into()),
                _ => Status::Optional(
                    "`run ios` needs one: open Simulator, or `xcrun simctl boot <device>`".into(),
                ),
            },
        );
        let simulator = if cfg!(target_arch = "x86_64") {
            "x86_64-apple-ios"
        } else {
            "aarch64-apple-ios-sim"
        };
        for triple in [simulator, "aarch64-apple-ios"] {
            report.check(triple, target(triple));
        }
    } else {
        println!("  iOS builds need macOS with Xcode; this computer can't make them.");
    }

    report.section("Web");
    report.check(web::TRIPLE, target(web::TRIPLE));
    report.check(
        "wasm-bindgen",
        match process::probe(Command::new("wasm-bindgen").arg("--version")) {
            Some(version) => Status::Ok(format!(
                "{}; an app that needs another version gets its own",
                version.trim()
            )),
            None => {
                Status::Optional("the first web build installs the version the app needs".into())
            }
        },
    );
    report.check(
        "wasm-opt",
        match process::probe(Command::new("wasm-opt").arg("--version")) {
            Some(version) => Status::Ok(version.trim().to_owned()),
            None => Status::Optional("install Binaryen for smaller release builds".into()),
        },
    );
    report.check(
        "Chrome",
        match web::browser::chrome() {
            Some(chrome) => Status::Ok(chrome.display().to_string()),
            None => Status::Optional(
                "`run web --screenshot` needs Chrome, Chromium or Edge; set CHROME_EXECUTABLE \
                 to one in another place"
                    .into(),
            ),
        },
    );
    !report.failed
}

/// The tools `cargo incular package` runs on this system: whether each is
/// there, and how to install it.
fn installer_tools() -> Vec<(&'static str, bool, &'static str)> {
    if cfg!(windows) {
        let sdk =
            "`package msix` needs the Windows SDK: winget install Microsoft.WindowsSDK.10.0.26100";
        ["makeappx.exe", "makepri.exe", "signtool.exe"]
            .map(|tool| (tool, package::windows::sdk_tool(tool).is_ok(), sdk))
            .to_vec()
    } else if cfg!(target_os = "macos") {
        // `hdiutil` and `codesign` are part of macOS.
        let notarytool = Command::new("xcrun")
            .args(["--find", "notarytool"])
            .output();
        vec![(
            "notarytool",
            notarytool.is_ok_and(|output| output.status.success()),
            "notarizing needs Xcode or its command line tools: xcode-select --install",
        )]
    } else {
        let starts = |tool: &str, flag: &str| Command::new(tool).arg(flag).output().is_ok();
        vec![
            (
                "mksquashfs",
                starts("mksquashfs", "-version"),
                "`package appimage` needs the squashfs-tools package",
            ),
            (
                "flatpak",
                starts("flatpak", "--version"),
                "`package flatpak` needs the flatpak package",
            ),
        ]
    }
}

/// The command's output line that starts with `prefix` (tools print
/// banners and notes around their version), else its first line.
fn version_of(command: &mut Command, prefix: &str, fix: &str) -> Status {
    process::probe(command).map_or_else(
        || Status::Missing(fix.into()),
        |output| Status::Ok(line_starting(&output, prefix)),
    )
}

fn line_starting(text: &str, prefix: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.clone().next().unwrap_or_default();
    lines
        .find(|line| line.starts_with(prefix))
        .unwrap_or(first)
        .to_owned()
}

/// `java -version` prints `openjdk version "17.0.12" …` to standard error.
fn java() -> Status {
    let java = std::env::var_os("JAVA_HOME").map_or_else(
        || Path::new("java").to_path_buf(),
        |home| Path::new(&home).join("bin").join("java"),
    );
    let fix = "install JDK 17 or newer (Temurin, or the one in Android Studio) and set JAVA_HOME";
    let Ok(output) = Command::new(&java).arg("-version").output() else {
        return Status::Missing(fix.into());
    };
    // `JAVA_TOOL_OPTIONS` adds a "Picked up …" line before the version.
    let text = String::from_utf8_lossy(&output.stderr);
    let line = text
        .lines()
        .find(|line| line.contains(" version \""))
        .unwrap_or_default();
    let major = line
        .split('"')
        .nth(1)
        .and_then(|version| version.split('.').next())
        .and_then(|major| major.parse::<u32>().ok());
    match major {
        Some(major) if major >= 17 => Status::Ok(line.trim().to_owned()),
        Some(_) => Status::Missing(format!("{} is too old; {fix}", line.trim())),
        None => Status::Missing(fix.into()),
    }
}
