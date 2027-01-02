//! Android: cross-compile the app's binary as a shared object per ABI,
//! generate a Gradle project around the Kotlin shell shipped in
//! `incular-android`, and build an APK or app bundle. `run` installs the APK
//! with `adb`, launches it and shows its log.

use crate::{
    Attach, assets,
    config::{Abi, AndroidSigning, AppConfig, FILE_NAME, NetworkConfig},
    links::Links,
    process,
    project::{AndroidPlugins, AndroidService, Profile, Project},
    shortcuts,
};
use anyhow::{Context, Result, bail};
use incular_assets::AssetManifestFormat;
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

const COMPILE_SDK: u32 = 36;
const TARGET_SDK: u32 = 36;
const AGP_VERSION: &str = "8.10.1";
const KOTLIN_VERSION: &str = "2.1.0";
/// rustls-platform-verifier's Maven repository, served from its GitHub
/// archive branch (see that crate's README, "Android").
const RUSTLS_VERIFIER_MAVEN: &str = "https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/";
/// The name the activity loads the app's library under
/// (`dev.incular.lib_name` in the manifest).
const LIBRARY: &str = "libincular_app.so";

/// Where the generated build script reads the keystore's password.
const KEYSTORE_PASSWORD: &str = "INCULAR_ANDROID_KEYSTORE_PASSWORD";
/// Where it reads the key's, when that is another one.
const KEY_PASSWORD: &str = "INCULAR_ANDROID_KEY_PASSWORD";

/// The symbols Android looks up in the app's library. A binary linked as a
/// shared object would export every public function, and the linker has to keep
/// what is exported: without this list a small app is three times as large.
const EXPORTS: &str = "{ global: JNI_OnLoad; Java_*; main; local: *; };\n";

/// What a build makes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageKind {
    /// What devices install.
    Apk,
    /// An `.aab`, which Google Play takes and makes APKs from.
    Bundle,
}

/// Debug builds are debuggable, which makes Android check every JNI call and
/// run the Kotlin shell unoptimized. Every other profile gets the release
/// build type.
const fn is_release(profile: Profile) -> bool {
    !matches!(profile, Profile::Debug)
}

/// The Gradle task that builds `package`, and its output relative to
/// `app/build/outputs`.
#[must_use]
pub fn gradle_task(profile: Profile, package: PackageKind) -> (&'static str, &'static str) {
    match (package, is_release(profile)) {
        (PackageKind::Apk, false) => ("assembleDebug", "apk/debug/app-debug.apk"),
        (PackageKind::Apk, true) => ("assembleRelease", "apk/release/app-release.apk"),
        (PackageKind::Bundle, false) => ("bundleDebug", "bundle/debug/app-debug.aab"),
        (PackageKind::Bundle, true) => ("bundleRelease", "bundle/release/app-release.aab"),
    }
}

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
    newest_version_dir(&sdk.join("ndk"), |_| true)
}

/// The subdirectory with the highest dotted version number. Version
/// directories sort numerically only segment by segment.
pub(crate) fn newest_version_dir(parent: &Path, usable: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && usable(path))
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

/// Builds a package holding `abis` and returns its path.
pub fn build(
    project: &Project,
    sdk: &Sdk,
    profile: Profile,
    features: Option<&[String]>,
    abis: &[Abi],
    package: PackageKind,
) -> Result<PathBuf> {
    let config = &project.config.android;
    let icon = crate::package::icons::Icon::configured(&project.config, &project.dir)?;
    let files = assets::collect(project)?;
    let signing = config
        .signing
        .as_ref()
        .filter(|_| is_release(profile))
        .map(|signing| Signing::resolve(signing, &project.dir))
        .transpose()?;
    let features = features.unwrap_or(&project.config.mobile_features);
    let gradle_project = project.generated_dir("android");
    let jni_libs = gradle_project.join("app").join("jniLibs");
    let mut bundle_outputs = Vec::new();
    let objcopy = sdk
        .ndk
        .join("toolchains/llvm/prebuilt")
        .join(host_tag())
        .join("bin")
        .join(format!("llvm-objcopy{}", std::env::consts::EXE_SUFFIX));
    let mut capture = crate::symbols::NativeCapture::new(
        profile,
        package == PackageKind::Bundle,
        false,
        Some(&objcopy),
    );
    for &abi in abis {
        let built = capture.build(
            project,
            profile,
            Some(&objcopy),
            Some(crate::symbols::Strip::Symbols),
            |capture| build_library(project, sdk, profile, features, abi, false, capture),
            PathBuf::as_path,
        )?;
        let source = if package == PackageKind::Bundle {
            let captured = built.id.is_some();
            let id = match built.id.as_ref() {
                Some(id) => Some(id.clone()),
                None => crate::symbols::optional_build_id(&built.original)?,
            };
            bundle_outputs.push((abi.name().to_owned(), id, captured));
            // Only if we actually captured symbols, let AGP extract Play
            // metadata from the original linked image and strip base/lib.
            if captured {
                &built.original
            } else {
                &built.shipped
            }
        } else {
            &built.shipped
        };
        if crate::symbols::enabled(profile, package == PackageKind::Bundle) {
            crate::symbols::copy_native_if_changed(
                source,
                &jni_libs.join(abi.name()).join(LIBRARY),
            )?;
        } else {
            process::copy_if_changed(source, &jni_libs.join(abi.name()).join(LIBRARY))?;
        }
    }
    remove_other_abis(&jni_libs, abis)?;
    let packaged = gradle_project.join("app").join("assets");
    assets::package(&files, &packaged, &[AssetManifestFormat::Binary])?;
    let graph = project.build_graph(abis[0].triple(), features)?;
    if graph.version("incular-android").is_none() {
        bail!(
            "incular-android is not in the app's dependency graph; enable incular's `mobile` \
             feature (build.mobile-features in {FILE_NAME})"
        );
    }
    // Incular's own shell is one of these.
    let AndroidPlugins {
        mut sources,
        mut dependencies,
        permissions,
        services,
    } = graph.android_plugins();
    // rustls-platform-verifier calls a small Kotlin component that ships as
    // a Maven artifact versioned with its `-android` shim crate.
    let verifier = graph.version("rustls-platform-verifier-android");
    dependencies.extend(config.dependencies.iter().cloned());
    let mut packages = BTreeSet::new();
    for source in &config.sources {
        let dir = project.dir.join(source);
        if !dir.is_dir() {
            bail!(
                "android.sources: {} is not a directory",
                process::portable(&dir)
            );
        }
        sources.push(dir);
    }
    for source in &sources {
        source_packages(source, &mut packages)?;
    }
    let overlay = project.dir.join("platform").join("android");
    let overlay = |name: &str| Some(overlay.join(name)).filter(|path| path.exists());
    let gradle = GradleProject {
        config: &project.config,
        name: project.target.name(),
        sources: &sources,
        packages: &packages,
        dependencies: &dependencies,
        permissions: &permissions,
        services: &services,
        sdk: &sdk.root,
        verifier,
        signing: signing.as_ref(),
        manifest: overlay("AndroidManifest.xml"),
        resources: overlay("res"),
        keep_rules: overlay("proguard-rules.pro"),
    };
    if let Some(icon) = &icon {
        crate::package::branding::android_resources(
            icon,
            &gradle_project
                .join("app")
                .join(crate::package::branding::ANDROID_DIR),
        )?;
    }
    for (path, contents) in gradle.files() {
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
    let (task, output) = gradle_task(profile, package);
    process::run(
        Command::new(gradle)
            .arg("-p")
            .arg(&gradle_project)
            .args([task, "--quiet"]),
    )?;
    if is_release(profile) && signing.is_none() {
        eprintln!(
            "note: signed with Android's debug key, which stores refuse; set android.signing in \
             {FILE_NAME} to ship this build"
        );
    }
    let reviewed = project.config.permissions.play_reviewed();
    if package == PackageKind::Bundle && !reviewed.is_empty() {
        eprintln!(
            "note: Google Play asks in its console why an app needs {}, and refuses apps that can \
             do without",
            reviewed.join(" and ")
        );
    }
    if package == PackageKind::Bundle && project.config.background.finish {
        eprintln!(
            "note: Google Play asks in its console what the app does in its foreground service, \
             which `finish` under [background] declares"
        );
    }
    let built = gradle_project
        .join("app")
        .join("build")
        .join("outputs")
        .join(output);
    if package == PackageKind::Bundle {
        crate::symbols::verify_android_bundle_outputs(&built, LIBRARY, &bundle_outputs)?;
    }
    Ok(built)
}

/// A release key with its environment variables read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signing {
    pub keystore: PathBuf,
    pub alias: String,
}

impl Signing {
    /// Reads `signing`'s variables and checks that its keystore, beside
    /// `Incular.toml` in `dir`, and the password exist.
    fn resolve(signing: &AndroidSigning, dir: &Path) -> Result<Self> {
        let keystore = dir.join(&*process::expand_variable(
            &signing.keystore,
            "android.signing",
        )?);
        if !keystore.is_file() {
            bail!(
                "android.signing: there is no keystore {}; make one with `keytool -genkeypair \
                 -keystore <file> -alias <alias> -keyalg RSA -keysize 2048 -validity 10000`",
                process::portable(&keystore)
            );
        }
        if std::env::var_os(KEYSTORE_PASSWORD).is_none() {
            bail!("android.signing: put the keystore's password in {KEYSTORE_PASSWORD}");
        }
        Ok(Self {
            keystore,
            alias: process::expand_variable(&signing.alias, "android.signing")?.into_owned(),
        })
    }
}

/// Adds the packages of the Kotlin and Java files under `dir`.
fn source_packages(dir: &Path, packages: &mut BTreeSet<String>) -> Result<()> {
    let read = |path: &Path| format!("cannot read {}", path.display());
    for entry in std::fs::read_dir(dir).with_context(|| read(dir))? {
        let path = entry?.path();
        if path.is_dir() {
            source_packages(&path, packages)?;
        } else if path
            .extension()
            .is_some_and(|extension| extension == "kt" || extension == "java")
        {
            let text = std::fs::read_to_string(&path).with_context(|| read(&path))?;
            packages.extend(package_of(&text).map(str::to_owned));
        }
    }
    Ok(())
}

/// The package a Kotlin or Java file declares.
#[must_use]
pub fn package_of(source: &str) -> Option<&str> {
    source.lines().find_map(|line| {
        let name = line.trim_start().strip_prefix("package ")?;
        let end = name.find([';', '/']).unwrap_or(name.len());
        Some(name[..end].trim()).filter(|name| !name.is_empty())
    })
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

/// Leaves debug info out of the package. Debug builds keep the symbol table,
/// which names the functions of a backtrace.
const fn strip(profile: Profile) -> &'static str {
    if is_release(profile) {
        "strip=symbols"
    } else {
        "strip=debuginfo"
    }
}

/// Builds the app's library for `abi` with its function names left in, and
/// returns its path. [`build`] makes the one for the package.
pub(crate) fn library_with_names(
    project: &Project,
    sdk: &Sdk,
    profile: Profile,
    features: Option<&[String]>,
    abi: Abi,
) -> Result<PathBuf> {
    let features = features.unwrap_or(&project.config.mobile_features);
    build_library(project, sdk, profile, features, abi, true, false)
}

/// Cross-compiles the app's binary into a shared object. Its C `main` runs
/// the app's `main` when the activity starts (see `incular-android`).
fn build_library(
    project: &Project,
    sdk: &Sdk,
    profile: Profile,
    features: &[String],
    abi: Abi,
    with_names: bool,
    capture: bool,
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
    // JNI entry point, and leave out what the package does not need.
    let strip = if with_names {
        "strip=none"
    } else if capture {
        crate::symbols::configure(&mut command, profile, false);
        "strip=none"
    } else {
        strip(profile)
    };
    let exports = project.generated_dir("android").join("exports.map");
    process::write_if_changed(&exports, EXPORTS)?;
    let mut exports_argument = std::ffi::OsString::from("link-arg=-Wl,--version-script=");
    exports_argument.push(&exports);
    command.args([
        "--",
        "-C",
        "link-arg=-shared",
        "-C",
        "link-arg=-Wl,-u,JNI_OnLoad",
        "-C",
        strip,
        // rustc links binaries with `-pie`, which `-shared` overrides.
        "-C",
        "link-arg=-Wno-unused-command-line-argument",
        "-C",
    ]);
    command.arg(exports_argument);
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
    let Some(bin) = newest_version_dir(&sdk.join("cmake"), |_| true)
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

/// What the generated Gradle project is made from.
#[derive(Clone, Debug)]
pub struct GradleProject<'a> {
    pub config: &'a AppConfig,
    pub name: &'a str,
    /// Directories of Kotlin and Java, Incular's own included.
    pub sources: &'a [PathBuf],
    /// The packages of the app's own classes. Release builds keep these whole:
    /// Rust code and `AndroidView` look classes up by name, which R8, the
    /// step that drops unused code, can't see.
    pub packages: &'a BTreeSet<String>,
    /// Maven artifacts of the app and of the crates it uses.
    pub dependencies: &'a BTreeSet<String>,
    /// The permissions that the crates the app uses need, by full name.
    pub permissions: &'a BTreeSet<String>,
    /// The services of those crates.
    pub services: &'a BTreeSet<AndroidService>,
    pub sdk: &'a Path,
    /// The rustls-platform-verifier Maven version, when the app uses it.
    pub verifier: Option<&'a str>,
    /// The release key; Android's debug key without one.
    pub signing: Option<&'a Signing>,
    /// `platform/android/AndroidManifest.xml`, merged over the generated one.
    pub manifest: Option<PathBuf>,
    /// `platform/android/res`, the app's own resources.
    pub resources: Option<PathBuf>,
    /// `platform/android/proguard-rules.pro`, the app's own R8 rules.
    pub keep_rules: Option<PathBuf>,
}

impl GradleProject<'_> {
    /// The project's files, by path relative to its root.
    #[must_use]
    pub fn files(&self) -> Vec<(PathBuf, String)> {
        gradle_files(self)
    }
}

fn gradle_files(project: &GradleProject<'_>) -> Vec<(PathBuf, String)> {
    let &GradleProject {
        config,
        name: project_name,
        sources,
        dependencies: artifacts,
        sdk,
        verifier,
        ..
    } = project;
    let AppConfig {
        id, version, build, ..
    } = config;
    let min_sdk = config.android.min_sdk;
    let verifier_repository = verifier.map_or_else(String::new, |_| {
        format!("; maven {{ url = uri(\"{RUSTLS_VERIFIER_MAVEN}\") }}")
    });
    let mut dependencies = String::new();
    let verifier = verifier.map(|version| format!("org.rustls:rustls-platform-verifier:{version}"));
    for artifact in verifier.iter().chain(artifacts) {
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
    let android_x = !artifacts.is_empty();
    let project_name = process::kotlin_string(project_name);
    let sources = sources
        .iter()
        .map(|dir| format!("\"{}\"", process::kotlin_string(&process::portable(dir))))
        .collect::<Vec<_>>()
        .join(", ");
    let version = process::kotlin_string(version);
    let permissions = uses_permissions(config, project.permissions);
    let link_filters = link_filters(&config.links);
    let shortcut_resources = shortcuts::android_resources(config);
    let shortcuts = if shortcut_resources.is_some() {
        "            <meta-data android:name=\"android.app.shortcuts\" android:resource=\"@xml/incular_shortcuts\" />\n"
    } else {
        ""
    };
    let notifies = config.permissions.notifications.is_some();
    let receiver = if notifies { NOTIFICATION_RECEIVER } else { "" };
    let label = process::xml_escape(&config.name);
    let kotlin_path = |path: &Path| process::kotlin_string(&process::portable(path));
    let services = config.background.android_services() + &services(project.services);
    let mut source_sets = String::new();
    if let Some(manifest) = &project.manifest {
        // A build type's manifest is merged over the main one.
        for build_type in ["debug", "release"] {
            let _ = writeln!(
                source_sets,
                "    sourceSets.getByName(\"{build_type}\").manifest.srcFile(\"{}\")",
                kotlin_path(manifest)
            );
        }
    }
    if let Some(resources) = &project.resources {
        let _ = writeln!(
            source_sets,
            "    sourceSets.getByName(\"main\").res.srcDir(\"{}\")",
            kotlin_path(resources)
        );
    }
    let (app_icon, launch_theme, runtime_theme) = if config.package.icon.is_some() {
        let _ = writeln!(
            source_sets,
            "    sourceSets.getByName(\"main\").res.srcDir(\"{}\")",
            crate::package::branding::ANDROID_DIR
        );
        (
            "\n        android:icon=\"@mipmap/incular_app_icon\"\n        android:roundIcon=\"@mipmap/incular_app_icon\"",
            "@style/Incular_Launch",
            "            <meta-data android:name=\"dev.incular.launch_theme\" android:resource=\"@style/Incular_Launch\" />\n            <meta-data android:name=\"dev.incular.runtime_theme\" android:resource=\"@android:style/Theme.Material.Light.NoActionBar\" />\n",
        )
    } else {
        ("", "@android:style/Theme.Material.Light.NoActionBar", "")
    };
    let (signing_config, signing_name) = project.signing.map_or_else(
        || (String::new(), "debug"),
        |signing| {
            let config = format!(
                r#"    signingConfigs {{
        create("release") {{
            storeFile = file("{}")
            keyAlias = "{}"
            storePassword = System.getenv("{KEYSTORE_PASSWORD}")
            keyPassword = System.getenv("{KEY_PASSWORD}") ?: storePassword
        }}
    }}
"#,
                kotlin_path(&signing.keystore),
                process::kotlin_string(&signing.alias)
            );
            (config, "release")
        },
    );
    let app_rules = project
        .keep_rules
        .as_deref()
        .map_or_else(String::new, |path| format!(", \"{}\"", kotlin_path(path)));
    let mut keep_rules = String::from(KEEP_RULES);
    for package in project.packages {
        let _ = writeln!(keep_rules, "-keep class {package}.** {{ *; }}");
    }
    let network = &config.network;
    let network_security = network_security_config(network);
    let network_attributes = if network.cleartext {
        "\n        android:usesCleartextTraffic=\"true\""
    } else if network_security.is_some() {
        "\n        android:networkSecurityConfig=\"@xml/incular_network_security\""
    } else {
        ""
    };
    let mut files = vec![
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
        assets.srcDirs("assets")
        jniLibs.srcDirs("jniLibs")
    }}
{source_sets}{signing_config}    buildTypes.getByName("release") {{
        ndk.debugSymbolLevel = "FULL"
        isMinifyEnabled = true
        isShrinkResources = true
        proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "incular-rules.pro"{app_rules})
        signingConfig = signingConfigs.getByName("{signing_name}")
    }}
    androidResources {{
        // The app maps its fonts from the package.
        noCompress += listOf("ttf", "otf", "ttc", "otc")
        // The default without the rules that drop files other platforms ship:
        // `_*`, `*.scc`, `CVS` and `*~`.
        ignoreAssetsPattern = "!.svn:!.git:!.ds_store:.*:!thumbs.db:!picasa.ini"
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
        android:hasCode="true"{network_attributes}{app_icon}
        android:enableOnBackInvokedCallback="true">
        <activity
            android:name="dev.incular.IncularActivity"
            android:exported="true"
            android:launchMode="singleTop"
            android:taskAffinity=""
            android:hardwareAccelerated="true"
            android:windowSoftInputMode="adjustResize"
            android:configChanges="orientation|screenSize|smallestScreenSize|screenLayout|density|uiMode|keyboard|keyboardHidden|navigation|fontScale|layoutDirection|locale"
            android:theme="{launch_theme}">
{runtime_theme}            <meta-data android:name="dev.incular.lib_name" android:value="incular_app" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
{link_filters}{shortcuts}        </activity>
{receiver}{services}        <!-- Images and files that the app copied, for the app they are pasted into. -->
        <provider
            android:name="dev.incular.ClipboardProvider"
            android:authorities="${{applicationId}}.incular.clipboard"
            android:exported="false"
            android:grantUriPermissions="true" />
        <!-- Reports folds and hinges, on devices that have them. -->
        <uses-library
            android:name="androidx.window.extensions"
            android:required="false" />
    </application>
</manifest>
"#
            ),
        ),
        (Path::new("app").join("incular-rules.pro"), keep_rules),
    ];
    let resources = Path::new("app").join("src").join("main").join("res");
    if let Some(xml) = network_security {
        let path = resources.join("xml").join("incular_network_security.xml");
        files.push((path, xml));
    }
    if let Some((list, strings)) = shortcut_resources {
        files.push((resources.join("xml").join("incular_shortcuts.xml"), list));
        files.push((
            resources.join("values").join("incular_shortcuts.xml"),
            strings,
        ));
    }
    if notifies {
        let path = resources.join("raw").join("incular_keep.xml");
        files.push((path, KEPT_RESOURCES.to_owned()));
    }
    files
}

/// The manifest's `<uses-permission>`s, and the hardware they would otherwise
/// make the app require.
fn uses_permissions(config: &AppConfig, of_crates: &BTreeSet<String>) -> String {
    let mut xml = String::new();
    let mut extra: Vec<_> = config
        .android
        .permissions
        .iter()
        .chain(of_crates)
        .cloned()
        .collect();
    // Writing to a `String` can't fail.
    extra.extend(config.background.android_permissions());
    for (name, permission) in config.permissions.android(&extra) {
        let _ = write!(
            xml,
            "    <uses-permission android:name=\"{}\"",
            process::xml_escape(&name)
        );
        if let Some(sdk) = permission.max_sdk {
            let _ = write!(xml, " android:maxSdkVersion=\"{sdk}\"");
        }
        if permission.never_for_location {
            xml.push_str(" android:usesPermissionFlags=\"neverForLocation\"");
        }
        xml.push_str(" />\n");
    }
    for feature in config.permissions.android_features() {
        let _ = writeln!(
            xml,
            "    <uses-feature android:name=\"{feature}\" android:required=\"false\" />"
        );
    }
    xml
}

/// The manifest's `<service>`s.
fn services(services: &BTreeSet<AndroidService>) -> String {
    let mut xml = String::new();
    for service in services {
        // Writing to a `String` can't fail.
        let _ = write!(
            xml,
            "        <service\n            android:name=\"{}\"",
            process::xml_escape(&service.name)
        );
        if let Some(kind) = &service.foreground_service_type {
            let kind = process::xml_escape(kind);
            let _ = write!(
                xml,
                "\n            android:foregroundServiceType=\"{kind}\""
            );
        }
        xml.push_str("\n            android:exported=\"false\" />\n");
    }
    xml
}

/// The activity's intent filters for `[links]`.
fn link_filters(links: &Links) -> String {
    let filter = |attributes: &str, data: &str| {
        format!(
            r#"            <intent-filter{attributes}>
                <action android:name="android.intent.action.VIEW" />
                <category android:name="android.intent.category.DEFAULT" />
                <category android:name="android.intent.category.BROWSABLE" />
{data}            </intent-filter>
"#
        )
    };
    let data = |attribute: &str, values: &[String]| -> String {
        values
            .iter()
            .map(|value| {
                let value = process::xml_escape(value);
                format!("                <data android:{attribute}=\"{value}\" />\n")
            })
            .collect()
    };
    let mut filters = String::new();
    // Android combines every scheme of a filter with every host, so the two
    // kinds need filters of their own.
    if !links.schemes.is_empty() {
        filters += &filter("", &data("scheme", &links.schemes));
    }
    if !links.domains.is_empty() {
        let hosts = data("host", &links.domains);
        let https = "                <data android:scheme=\"https\" />\n";
        filters += &filter(" android:autoVerify=\"true\"", &format!("{https}{hosts}"));
    }
    filters
}

/// Shows notifications at their time, also after a restart of the device or an
/// update of the app.
const NOTIFICATION_RECEIVER: &str = r#"        <receiver
            android:name="dev.incular.NotificationReceiver"
            android:exported="false">
            <intent-filter>
                <action android:name="android.intent.action.BOOT_COMPLETED" />
                <action android:name="android.intent.action.MY_PACKAGE_REPLACED" />
                <action android:name="android.app.action.SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED" />
            </intent-filter>
        </receiver>
"#;

/// Notifications look their icon up by name, which the step that drops unused
/// resources from release builds can't see.
const KEPT_RESOURCES: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generated by `cargo incular` from Incular.toml; edits are overwritten. -->
<resources xmlns:tools="http://schemas.android.com/tools" tools:keep="@drawable/ic_notification*" />
"#;

/// R8 rules every app needs: native code finds these classes by name.
const KEEP_RULES: &str = "\
# Generated by `cargo incular`; edits are overwritten.
-keep class org.rustls.platformverifier.** { *; }
-dontwarn org.rustls.platformverifier.**
";

/// The hosts `[network] cleartext-domains` allows plain HTTP to, as Android's
/// network security configuration.
fn network_security_config(network: &NetworkConfig) -> Option<String> {
    if network.cleartext || network.cleartext_domains.is_empty() {
        return None;
    }
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <!-- Generated by `cargo incular` from Incular.toml; edits are overwritten. -->\n\
         <network-security-config>\n    <domain-config cleartextTrafficPermitted=\"true\">\n",
    );
    for domain in &network.cleartext_domains {
        // Writing to a `String` can't fail.
        let _ = writeln!(
            xml,
            "        <domain includeSubdomains=\"true\">{}</domain>",
            process::xml_escape(domain)
        );
    }
    xml.push_str("    </domain-config>\n</network-security-config>\n");
    Some(xml)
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
    let install = || process::output(adb().arg("install").arg("-r").arg(apk));
    if let Err(error) = install() {
        // Android keeps an app to the key it was first signed with, and every
        // computer has a debug key of its own.
        if !format!("{error:#}").contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") {
            return Err(error);
        }
        eprintln!(
            "note: the device has a copy of {id} signed with another key; uninstalling it, with \
             its data"
        );
        process::run(adb().args(["uninstall", id]))?;
        install()?;
    }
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
