//! Android: cross-compile the app's binary as a shared object per ABI,
//! generate a Gradle project around the Kotlin shell shipped in
//! `incular-android`, and build an APK. `run` installs it with `adb`,
//! launches it and shows its log.

use crate::{
    Attach,
    config::{Abi, AppConfig},
    process,
    project::{Profile, Project},
};
use anyhow::{Context, Result, bail};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

const COMPILE_SDK: u32 = 35;
const TARGET_SDK: u32 = 35;
const AGP_VERSION: &str = "8.7.3";
const KOTLIN_VERSION: &str = "2.1.0";
/// rustls-platform-verifier's Maven repository, served from its GitHub
/// archive branch (see that crate's README, "Android").
const RUSTLS_VERIFIER_MAVEN: &str = "https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/";
/// The name the activity loads the app's library under
/// (`dev.incular.lib_name` in the manifest).
const LIBRARY: &str = "libincular_app.so";

/// The Android SDK and NDK a build uses.
#[derive(Debug)]
pub struct Sdk {
    pub root: PathBuf,
    pub ndk: PathBuf,
}

impl Sdk {
    /// From `ANDROID_HOME` (or `ANDROID_SDK_ROOT`, or Android Studio's
    /// default on Windows) and the newest NDK under it, unless
    /// `ANDROID_NDK_HOME` names one.
    pub fn find() -> Result<Self> {
        let root = sdk_dir().context("set ANDROID_HOME to the Android SDK")?;
        let ndk = ndk_dir(&root).context(
            "no Android NDK found; install one with `sdkmanager \"ndk;28.2.13676358\"` or set \
             ANDROID_NDK_HOME",
        )?;
        Ok(Self { root, ndk })
    }

    #[must_use]
    pub fn adb(&self) -> PathBuf {
        self.root
            .join("platform-tools")
            .join(format!("adb{}", std::env::consts::EXE_SUFFIX))
    }
}

/// The SDK directory from the environment, if any.
#[must_use]
pub fn sdk_dir() -> Option<PathBuf> {
    ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(|local| PathBuf::from(local).join("Android").join("Sdk"))
        })
        .filter(|path| path.is_dir())
}

/// The NDK: `ANDROID_NDK_HOME` (or its aliases), else the newest under
/// `<sdk>/ndk`.
#[must_use]
pub fn ndk_dir(sdk: &Path) -> Option<PathBuf> {
    if let Some(ndk) = [
        "ANDROID_NDK_HOME",
        "ANDROID_NDK_ROOT",
        "ANDROID_NDK_LATEST_HOME",
    ]
    .iter()
    .find_map(std::env::var_os)
    {
        return Some(PathBuf::from(ndk));
    }
    newest_version_dir(&sdk.join("ndk"))
}

/// The subdirectory with the highest dotted version number. Version
/// directories sort numerically only segment by segment.
fn newest_version_dir(parent: &Path) -> Option<PathBuf> {
    std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .max_by_key(|path| {
            path.file_name().and_then(|name| name.to_str()).map(|name| {
                name.split('.')
                    .map(|part| part.parse::<u32>().unwrap_or(0))
                    .collect::<Vec<_>>()
            })
        })
}

const fn host_tag() -> &'static str {
    if cfg!(windows) {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    }
}

/// Builds a debug-signed APK holding `abis` and returns its path.
pub fn build(
    project: &Project,
    sdk: &Sdk,
    profile: Profile,
    features: Option<&[String]>,
    abis: &[Abi],
) -> Result<PathBuf> {
    let features = features.unwrap_or(&project.config.mobile_features);
    let gradle_project = project.generated_dir("android");
    let jni_libs = gradle_project.join("app").join("jniLibs");
    for &abi in abis {
        let library = build_library(project, sdk, profile, features, abi)?;
        process::copy_if_changed(&library, &jni_libs.join(abi.name()).join(LIBRARY))?;
    }
    remove_other_abis(&jni_libs, abis)?;
    let shell = project
        .dependency_dir("incular-android")?
        .join("android")
        .join("src")
        .join("main")
        .join("kotlin");
    // rustls-platform-verifier calls a small Kotlin component that ships as
    // a Maven artifact versioned with its `-android` shim crate.
    let verifier = project.dependency_version("rustls-platform-verifier-android");
    let mut sources = vec![shell];
    for source in &project.config.android.sources {
        let dir = project.dir.join(source);
        if !dir.is_dir() {
            bail!(
                "android.sources: {} is not a directory",
                process::portable(&dir)
            );
        }
        sources.push(dir);
    }
    let files = gradle_files(
        &project.config,
        project.target.name(),
        &sources,
        &sdk.root,
        verifier,
    );
    for (path, contents) in files {
        process::write_if_changed(&gradle_project.join(path), contents)?;
    }
    let gradle = std::env::var_os("INCULAR_GRADLE").unwrap_or_else(|| {
        if cfg!(windows) {
            "gradle.bat"
        } else {
            "gradle"
        }
        .into()
    });
    process::run(
        Command::new(gradle)
            .arg("-p")
            .arg(&gradle_project)
            .args(["assembleDebug", "--quiet"]),
    )?;
    Ok(gradle_project
        .join("app")
        .join("build")
        .join("outputs")
        .join("apk")
        .join("debug")
        .join("app-debug.apk"))
}

/// Deletes libraries of ABIs this build didn't make, which would otherwise
/// ship stale code from an earlier build.
fn remove_other_abis(jni_libs: &Path, abis: &[Abi]) -> Result<()> {
    for entry in std::fs::read_dir(jni_libs)
        .with_context(|| format!("cannot read {}", jni_libs.display()))?
    {
        let path = entry?.path();
        let built = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(Abi::from_name)
            .is_some_and(|abi| abis.contains(&abi));
        if !built {
            std::fs::remove_dir_all(&path)
                .with_context(|| format!("cannot remove {}", path.display()))?;
        }
    }
    Ok(())
}

/// Cross-compiles the app's binary into a shared object. Its C `main` runs
/// the app's `main` when the activity starts (see `incular-android`).
fn build_library(
    project: &Project,
    sdk: &Sdk,
    profile: Profile,
    features: &[String],
    abi: Abi,
) -> Result<PathBuf> {
    let min_sdk = project.config.android.min_sdk;
    let bin = sdk
        .ndk
        .join("toolchains")
        .join("llvm")
        .join("prebuilt")
        .join(host_tag())
        .join("bin");
    let script = if cfg!(windows) { ".cmd" } else { "" };
    let clang = bin.join(format!("{}{min_sdk}-clang{script}", abi.clang_prefix()));
    let clangxx = bin.join(format!("{}{min_sdk}-clang++{script}", abi.clang_prefix()));
    let ar = bin.join(format!("llvm-ar{}", std::env::consts::EXE_SUFFIX));
    let env_triple = abi.triple().replace('-', "_");
    let mut command = project.cargo("rustc");
    command
        .args(["--target", abi.triple(), "--no-default-features"])
        .args(profile.cargo_args())
        .env(format!("CC_{env_triple}"), &clang)
        .env(format!("CXX_{env_triple}"), &clangxx)
        .env(format!("AR_{env_triple}"), &ar)
        .env(
            format!("CARGO_TARGET_{}_LINKER", env_triple.to_uppercase()),
            &clang,
        )
        // Build scripts that drive the NDK themselves (CMake toolchain
        // files, `ndk-build`) look for it here.
        .env("ANDROID_NDK_HOME", &sdk.ndk)
        .env("ANDROID_NDK_ROOT", &sdk.ndk);
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    cmake_env(&mut command, &sdk.root, min_sdk);
    // Link the binary as a shared object the activity can load, keep the
    // JNI entry point, and leave debug info out of the APK.
    command.args([
        "--",
        "-C",
        "link-arg=-shared",
        "-C",
        "link-arg=-Wl,-u,JNI_OnLoad",
        "-C",
        "strip=debuginfo",
    ]);
    process::run(&mut command)?;
    Ok(project
        .target_dir
        .join(abi.triple())
        .join(profile.dir())
        .join(project.target.output_path("")))
}

/// Points `cmake`-crate build scripts (opus, aws-lc, …) at the SDK's newest
/// CMake package and its bundled Ninja. Without this, CMake on Windows picks
/// the Visual Studio generator, which cannot target Android. The NDK's
/// `android.toolchain.cmake` reads `ANDROID_PLATFORM` for the API level.
/// Variables the caller already set win.
fn cmake_env(command: &mut Command, sdk: &Path, min_sdk: u32) {
    let set = |name: &str| std::env::var_os(name).is_some();
    if !set("ANDROID_PLATFORM") {
        command.env("ANDROID_PLATFORM", format!("android-{min_sdk}"));
    }
    if set("CMAKE") || set("CMAKE_GENERATOR") {
        return;
    }
    let exe = std::env::consts::EXE_SUFFIX;
    let Some(bin) = newest_version_dir(&sdk.join("cmake"))
        .map(|version| version.join("bin"))
        .filter(|bin| bin.join(format!("ninja{exe}")).is_file())
    else {
        return;
    };
    // CMake finds the Ninja generator's program on `PATH`.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&path)))
            .unwrap_or(path);
    command
        .env("CMAKE", bin.join(format!("cmake{exe}")))
        .env("CMAKE_GENERATOR", "Ninja")
        .env("PATH", path);
}

/// The generated Gradle project's files, by path relative to its root.
/// `sources` are directories of Kotlin and Java, Incular's own included.
/// `verifier` is the rustls-platform-verifier Maven version, when the app
/// uses it.
#[must_use]
pub fn gradle_files(
    config: &AppConfig,
    project_name: &str,
    sources: &[PathBuf],
    sdk: &Path,
    verifier: Option<&str>,
) -> Vec<(PathBuf, String)> {
    let AppConfig {
        id, version, build, ..
    } = config;
    let min_sdk = config.android.min_sdk;
    let verifier_repository = verifier.map_or_else(String::new, |_| {
        format!("; maven {{ url = uri(\"{RUSTLS_VERIFIER_MAVEN}\") }}")
    });
    let mut dependencies = String::new();
    let verifier = verifier.map(|version| format!("org.rustls:rustls-platform-verifier:{version}"));
    for artifact in verifier.iter().chain(&config.android.dependencies) {
        // Writing to a `String` can't fail.
        let _ = writeln!(
            dependencies,
            "    implementation(\"{}\")",
            process::kotlin_string(artifact)
        );
    }
    if !dependencies.is_empty() {
        dependencies = format!("\ndependencies {{\n{dependencies}}}\n");
    }
    // Most published artifacts are AndroidX ones.
    let android_x = !config.android.dependencies.is_empty();
    let project_name = process::kotlin_string(project_name);
    let sources = sources
        .iter()
        .map(|dir| format!("\"{}\"", process::kotlin_string(&process::portable(dir))))
        .collect::<Vec<_>>()
        .join(", ");
    let version = process::kotlin_string(version);
    let mut permissions = String::new();
    for permission in std::iter::once("android.permission.INTERNET").chain(
        config
            .android
            .permissions
            .iter()
            .map(String::as_str)
            .filter(|permission| *permission != "android.permission.INTERNET"),
    ) {
        // Writing to a `String` can't fail.
        let _ = writeln!(
            permissions,
            "    <uses-permission android:name=\"{}\" />",
            process::xml_escape(permission)
        );
    }
    let label = process::xml_escape(&config.name);
    vec![
        (
            "local.properties".into(),
            // A properties file: `\` and `:` need escaping.
            format!("sdk.dir={}\n", process::portable(sdk).replace(':', "\\:")),
        ),
        (
            "gradle.properties".into(),
            format!(
                "org.gradle.jvmargs=-Xmx4g\nandroid.useAndroidX={android_x}\nkotlin.code.style=official\n"
            ),
        ),
        (
            "settings.gradle.kts".into(),
            format!(
                r#"pluginManagement {{
    repositories {{ google(); mavenCentral(); gradlePluginPortal() }}
}}
dependencyResolutionManagement {{
    repositories {{ google(); mavenCentral(){verifier_repository} }}
}}
rootProject.name = "{project_name}"
include(":app")
"#
            ),
        ),
        (
            "build.gradle.kts".into(),
            format!(
                r#"plugins {{
    id("com.android.application") version "{AGP_VERSION}" apply false
    id("org.jetbrains.kotlin.android") version "{KOTLIN_VERSION}" apply false
}}
"#
            ),
        ),
        (
            Path::new("app").join("build.gradle.kts"),
            format!(
                r#"// Generated by `cargo incular` from Incular.toml; edits are overwritten.
plugins {{
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}}

android {{
    namespace = "{id}"
    compileSdk = {COMPILE_SDK}
    defaultConfig {{
        applicationId = "{id}"
        minSdk = {min_sdk}
        targetSdk = {TARGET_SDK}
        versionCode = {build}
        versionName = "{version}"
    }}
    sourceSets.getByName("main") {{
        java.srcDirs({sources})
        jniLibs.srcDirs("jniLibs")
    }}
    compileOptions {{
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }}
    kotlinOptions {{ jvmTarget = "17" }}
    packaging {{ jniLibs {{ useLegacyPackaging = false }} }}
}}
{dependencies}"#
            ),
        ),
        (
            Path::new("app")
                .join("src")
                .join("main")
                .join("AndroidManifest.xml"),
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generated by `cargo incular` from Incular.toml; edits are overwritten. -->
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
{permissions}    <queries>
        <!-- Other apps' actions for selected text. -->
        <intent>
            <action android:name="android.intent.action.PROCESS_TEXT" />
            <data android:mimeType="text/plain" />
        </intent>
    </queries>
    <application
        android:label="{label}"
        android:hasCode="true"
        android:enableOnBackInvokedCallback="true">
        <activity
            android:name="dev.incular.IncularActivity"
            android:exported="true"
            android:launchMode="singleTop"
            android:taskAffinity=""
            android:hardwareAccelerated="true"
            android:windowSoftInputMode="adjustResize"
            android:configChanges="orientation|screenSize|smallestScreenSize|screenLayout|density|uiMode|keyboard|keyboardHidden|navigation|fontScale|layoutDirection|locale"
            android:theme="@android:style/Theme.Material.Light.NoActionBar">
            <meta-data android:name="dev.incular.lib_name" android:value="incular_app" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
        <!-- Reports folds and hinges, on devices that have them. -->
        <uses-library
            android:name="androidx.window.extensions"
            android:required="false" />
    </application>
</manifest>
"#
            ),
        ),
    ]
}

/// A device or emulator `adb` sees.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Device {
    pub serial: String,
    /// The first ABI on the device's list that Incular builds.
    pub abi: Abi,
}

impl Device {
    /// The device with `serial`, else the only one connected.
    pub fn find(sdk: &Sdk, serial: Option<&str>) -> Result<Self> {
        let adb = sdk.adb();
        let listing = process::output(Command::new(&adb).arg("devices"))?;
        let serial = pick_device(&String::from_utf8_lossy(&listing.stdout), serial)?;
        let abis = process::output(Command::new(&adb).args([
            "-s",
            &serial,
            "shell",
            "getprop",
            "ro.product.cpu.abilist",
        ]))?;
        let abis = String::from_utf8_lossy(&abis.stdout);
        let abi = abis
            .trim()
            .split(',')
            .find_map(Abi::from_name)
            .with_context(|| {
                format!(
                    "{serial} runs none of the ABIs Incular builds ({})",
                    abis.trim()
                )
            })?;
        Ok(Self { serial, abi })
    }
}

/// The `(serial, state)` pairs of `adb devices` output; a state of
/// `device` means ready.
#[must_use]
pub fn devices(listing: &str) -> Vec<(&str, &str)> {
    listing
        .lines()
        .skip_while(|line| !line.starts_with("List of devices"))
        .skip(1)
        .filter_map(|line| line.split_once('\t'))
        .map(|(serial, state)| (serial.trim(), state.trim()))
        .collect()
}

/// Picks a device serial from `adb devices` output.
pub fn pick_device(listing: &str, wanted: Option<&str>) -> Result<String> {
    let devices = devices(listing);
    let ready = |(serial, state): &(&str, &str)| -> Result<String> {
        match *state {
            "device" => Ok((*serial).to_owned()),
            "unauthorized" => bail!("{serial} is unauthorized: accept the debugging prompt on it"),
            other => bail!("{serial} is {other}"),
        }
    };
    match (wanted, devices.as_slice()) {
        (Some(wanted), _) => devices
            .iter()
            .find(|(serial, _)| *serial == wanted)
            .with_context(|| format!("no device {wanted} in `adb devices`"))
            .and_then(ready),
        (None, [only]) => ready(only),
        (None, []) => bail!(
            "no Android device or emulator is connected; start an emulator or plug in a phone \
             with USB debugging on"
        ),
        (None, several) => bail!(
            "several devices are connected ({}); pick one with --device <serial>",
            several
                .iter()
                .map(|(serial, _)| *serial)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Installs and launches the APK on `device`, then does what `attach` says.
pub fn run(
    project: &Project,
    sdk: &Sdk,
    device: &Device,
    apk: &Path,
    attach: &Attach,
) -> Result<()> {
    let id = &project.config.id;
    let adb = || {
        let mut command = Command::new(sdk.adb());
        command.args(["-s", &device.serial]);
        command
    };
    process::run(adb().arg("install").arg("-r").arg(apk))?;
    // Only this launch's lines in the log.
    process::run(adb().args(["logcat", "-c"]))?;
    process::run(adb().args([
        "shell",
        "am",
        "start",
        "-W",
        "-n",
        &format!("{id}/dev.incular.IncularActivity"),
    ]))?;
    let pid = || {
        process::probe(adb().args(["shell", "pidof", id]))
            .map(|pid| pid.trim().to_owned())
            .filter(|pid| !pid.is_empty())
    };
    // The shell's and the app's lines, and crash reports.
    let crash_log = || {
        process::output(adb().args([
            "logcat",
            "-d",
            "-s",
            "Incular:*",
            "AndroidRuntime:*",
            "DEBUG:*",
            "libc:*",
        ]))
        .map(|log| log.stdout)
    };
    match attach {
        Attach::Detach => Ok(()),
        Attach::Logs => {
            let Some(pid) = pid() else {
                std::io::Write::write_all(&mut std::io::stderr(), &crash_log()?)?;
                bail!("{id} exited right after starting; its log is above");
            };
            eprintln!("Showing {id}'s log (Ctrl-C to stop)");
            process::run(adb().arg("logcat").arg(format!("--pid={pid}")))
        }
        Attach::Screenshot { path, wait } => {
            std::thread::sleep(*wait);
            // Checked before the screenshot so a crash is reported even when
            // the launcher is what ends up on screen.
            let running = pid().is_some();
            let image = process::output(adb().args(["exec-out", "screencap", "-p"]))?;
            process::write_if_changed(path, image.stdout)?;
            let log_path = path.with_extension("log");
            process::write_if_changed(&log_path, crash_log()?)?;
            // Best effort: the screenshot is taken either way.
            let _ = adb().args(["shell", "am", "force-stop", id]).status();
            if !running {
                bail!(
                    "{id} exited before the screenshot; see {}",
                    log_path.display()
                );
            }
            Ok(())
        }
    }
}
