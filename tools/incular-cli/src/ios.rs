//! iOS: cross-compile the app's binary, wrap it in an `.app` bundle with an
//! `Info.plist` generated from `Incular.toml`, sign it ad hoc, and run it on
//! the booted simulator.

use crate::{
    Attach, assets,
    config::{AppConfig, PlistValue},
    permissions::{Location, Precision},
    plist, process,
    project::{Profile, Project},
    shortcuts,
};
use anyhow::{Context, Result, bail};
use incular_assets::AssetManifestFormat;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::Duration,
};

/// What the bundle runs on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Destination {
    Simulator,
    Device,
}

impl Destination {
    const fn triple(self) -> &'static str {
        match self {
            Self::Device => "aarch64-apple-ios",
            // Intel Macs run x86_64 simulators.
            Self::Simulator if cfg!(target_arch = "x86_64") => "x86_64-apple-ios",
            Self::Simulator => "aarch64-apple-ios-sim",
        }
    }

    const fn platform(self) -> &'static str {
        match self {
            Self::Device => "iPhoneOS",
            Self::Simulator => "iPhoneSimulator",
        }
    }
}

/// Builds an ad-hoc-signed `.app` bundle and returns its path.
pub fn build(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    destination: Destination,
) -> Result<PathBuf> {
    let config = &project.config;
    let icon = crate::package::icons::Icon::configured(config, &project.dir)?;
    let files = assets::collect(project)?;
    let name = project.target.name();
    let built = crate::symbols::NativeCapture::new(profile, false, true, None).build(
        project,
        profile,
        None,
        None,
        |capture| compile(project, profile, features, destination, capture, &[]),
        PathBuf::as_path,
    )?;
    let executable = built.shipped;
    let app = project.generated_dir("ios").join(format!("{name}.app"));
    // Signing seals the whole bundle, so it is rebuilt from scratch.
    if app.exists() {
        std::fs::remove_dir_all(&app).with_context(|| format!("cannot clear {}", app.display()))?;
    }
    process::copy_if_changed(&executable, &app.join(name))?;
    assets::package(&files, &app, &[AssetManifestFormat::Binary])?;
    let icon_entries = if let Some(icon) = &icon {
        crate::package::branding::compile_ios(
            icon,
            &project.generated_dir("ios").join("branding"),
            &app,
            &destination.platform().to_ascii_lowercase(),
            &config.ios.deployment_target,
        )?
    } else {
        BTreeMap::new()
    };
    process::write_if_changed(
        &app.join("Info.plist"),
        info_plist_with_icon_entries(config, name, destination, &icon_entries),
    )?;
    let mut sign = Command::new("codesign");
    sign.args(["--force", "--sign", "-"]);
    // Entitlements count only with a provisioning profile, which an ad hoc
    // signature hasn't got. An iPhone build is signed again with one, and can
    // take these over; a simulator build is not.
    if destination == Destination::Device
        && let Some(entitlements) = entitlements(config)
    {
        let path = project.generated_dir("ios").join("App.entitlements");
        process::write_if_changed(&path, entitlements)?;
        sign.arg("--entitlements").arg(path);
    }
    process::run(sign.arg(&app))?;
    Ok(app)
}

/// Builds the app for an iPhone with its function names left in, and returns
/// the program. [`build`] makes the one in the bundle.
pub(crate) fn program_with_names(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
) -> Result<PathBuf> {
    let rustc = ["-C", "strip=none"];
    compile(
        project,
        profile,
        features,
        Destination::Device,
        false,
        &rustc,
    )
}

/// Compiles the app, with arguments for `rustc` if any, and returns the
/// program.
fn compile(
    project: &Project,
    profile: Profile,
    features: Option<&[String]>,
    destination: Destination,
    capture: bool,
    rustc: &[&str],
) -> Result<PathBuf> {
    let config = &project.config;
    let mut features = features.unwrap_or(&config.mobile_features).to_vec();
    features.extend(project.permission_features());
    let triple = destination.triple();
    let mut command = project.cargo(if rustc.is_empty() { "build" } else { "rustc" });
    command
        .args(["--target", triple, "--no-default-features"])
        .args(profile.cargo_args())
        .env("IPHONEOS_DEPLOYMENT_TARGET", &config.ios.deployment_target);
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    if capture {
        crate::symbols::configure(&mut command, profile, false);
    }
    if !rustc.is_empty() {
        command.arg("--").args(rustc);
    }
    process::run(&mut command)?;
    Ok(project
        .target_dir
        .join(triple)
        .join(profile.dir())
        .join(project.target.output_path("")))
}

const ORIENTATIONS: &str = "UISupportedInterfaceOrientations";
const IPAD_ORIENTATIONS: &str = "UISupportedInterfaceOrientations~ipad";

/// The bundle's `Info.plist`: the keys every Incular app needs, then
/// `[ios.info]`, whose entries replace generated ones with the same key.
#[must_use]
pub fn info_plist(config: &AppConfig, executable: &str, destination: Destination) -> String {
    info_plist_with_icon_entries(config, executable, destination, &BTreeMap::new())
}

/// Generated icon metadata from actool, overridden by explicit [ios.info].
#[must_use]
pub fn info_plist_with_icon_entries(
    config: &AppConfig,
    executable: &str,
    destination: Destination,
    icon_entries: &BTreeMap<String, PlistValue>,
) -> String {
    let branded = config.package.icon.is_some()
        && !icon_entries.is_empty()
        && !config.ios.info.contains_key("UILaunchStoryboardName")
        && !config.ios.info.contains_key("UILaunchScreens");
    let launch = if branded {
        format!(
            "<dict><key>UIImageName</key>{}<key>UIColorName</key>{}<key>UIImageRespectsSafeAreaInsets</key><true/></dict>",
            plist::string(crate::package::branding::IOS_LAUNCH_IMAGE),
            plist::string(crate::package::branding::IOS_LAUNCH_COLOR)
        )
    } else {
        "<dict/>".to_owned()
    };
    let mut generated = plist::shared_entries(config, executable);
    generated.extend([
        (
            "CFBundleSupportedPlatforms",
            plist::strings([destination.platform()]),
        ),
        ("LSRequiresIPhoneOS", "<true/>".to_owned()),
        (
            "MinimumOSVersion",
            plist::string(&config.ios.deployment_target),
        ),
        (
            "UIDeviceFamily",
            "<array><integer>1</integer><integer>2</integer></array>".to_owned(),
        ),
        ("UILaunchScreen", launch),
        (
            "UIRequiredDeviceCapabilities",
            "<array><string>arm64</string><string>metal</string></array>".to_owned(),
        ),
        (
            ORIENTATIONS,
            "<array><string>UIInterfaceOrientationPortrait</string>\
             <string>UIInterfaceOrientationLandscapeLeft</string>\
             <string>UIInterfaceOrientationLandscapeRight</string></array>"
                .to_owned(),
        ),
        // An iPad app shares the screen with others, and the App Store takes
        // it, only when it turns every way.
        (
            IPAD_ORIENTATIONS,
            "<array><string>UIInterfaceOrientationPortrait</string>\
             <string>UIInterfaceOrientationPortraitUpsideDown</string>\
             <string>UIInterfaceOrientationLandscapeLeft</string>\
             <string>UIInterfaceOrientationLandscapeRight</string></array>"
                .to_owned(),
        ),
        (
            "UIApplicationSupportsIndirectInputEvents",
            "<true/>".to_owned(),
        ),
        ("CADisableMinimumFrameDurationOnPhone", "<true/>".to_owned()),
        (
            "UIApplicationSceneManifest",
            "<dict>\
             <key>UIApplicationSupportsMultipleScenes</key><false/>\
             <key>UISceneConfigurations</key><dict>\
             <key>UIWindowSceneSessionRoleApplication</key><array><dict>\
             <key>UISceneConfigurationName</key><string>Default Configuration</string>\
             <key>UISceneDelegateClassName</key><string>IncularSceneDelegate</string>\
             </dict></array></dict></dict>"
                .to_owned(),
        ),
    ]);
    generated.extend(shortcuts::ios_entry(&config.shortcuts));
    generated.extend(config.background.ios_entries(&config.ios_bundle_id()));
    let approximate = |location: &Location| location.precision == Precision::Approximate;
    if config
        .permissions
        .location
        .as_ref()
        .is_some_and(approximate)
    {
        generated.push(("NSLocationDefaultAccuracyReduced", "<true/>".to_owned()));
    }
    let info = &config.ios.info;
    let configured = info.iter().map(|(key, value)| {
        let mut xml = String::new();
        plist::write_value(&mut xml, value);
        (key.as_str(), xml)
    });
    let entries = generated
        .into_iter()
        .filter(|(key, _)| {
            // The app's own orientations are for both kinds of device.
            let shadowed = *key == IPAD_ORIENTATIONS && info.contains_key(ORIENTATIONS);
            !shadowed && !info.contains_key(*key)
        })
        .chain(
            icon_entries
                .iter()
                .filter(|(key, _)| !info.contains_key(*key))
                .map(|(key, value)| {
                    let mut xml = String::new();
                    plist::write_value(&mut xml, value);
                    (key.as_str(), xml)
                }),
        )
        .chain(configured);
    plist::document(entries)
}

/// The entitlements `[links] domains` needs, if there are any.
#[must_use]
pub fn entitlements(config: &AppConfig) -> Option<String> {
    let domains = &config.links.domains;
    let domains = || domains.iter().map(|domain| format!("applinks:{domain}"));
    (!config.links.domains.is_empty()).then(|| {
        plist::document([(
            "com.apple.developer.associated-domains",
            plist::strings(domains()),
        )])
    })
}

fn launch_installed_app(launch: &mut Command) -> Result<Output> {
    // simctl install can return before FrontBoard has registered the bundle.
    let mut delays = [1, 2, 4, 8].into_iter();
    loop {
        match process::output(launch) {
            Err(error) if format!("{error:#}").contains("is unknown to FrontBoard") => {
                let Some(delay) = delays.next() else {
                    return Err(error);
                };
                std::thread::sleep(Duration::from_secs(delay));
            }
            result => return result,
        }
    }
}

/// Installs and launches the bundle on the booted simulator, then does what
/// `attach` says.
pub fn run(project: &Project, app: &Path, attach: &Attach) -> Result<()> {
    let id = project.config.ios_bundle_id();
    process::run(
        Command::new("xcrun")
            .args(["simctl", "install", "booted"])
            .arg(app),
    )?;
    let mut launch = Command::new("xcrun");
    launch.args(["simctl", "launch", "--terminate-running-process"]);
    let (path, wait) = match attach {
        // `--console-pty` streams the app's output until it exits or Ctrl-C.
        Attach::Logs => {
            eprintln!("Showing {id}'s output (Ctrl-C to stop)");
            return process::run(launch.args(["--console-pty", "booted", &id]));
        }
        Attach::Detach => return launch_installed_app(launch.args(["booted", &id])).map(drop),
        Attach::Screenshot { path, wait } => (path, *wait),
    };
    let log_path = path.with_extension("log");
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    launch.arg(format!("--stdout={}", log_path.display()));
    launch.arg(format!("--stderr={}", log_path.display()));
    // Prints `<bundle id>: <pid>`; simulator apps are host processes.
    let launched = launch_installed_app(launch.args(["booted", &id]))?;
    let pid = String::from_utf8_lossy(&launched.stdout)
        .rsplit(':')
        .next()
        .map(|pid| pid.trim().to_owned())
        .unwrap_or_default();
    std::thread::sleep(wait);
    let running = !pid.is_empty()
        && Command::new("kill")
            .args(["-0", &pid])
            .status()
            .is_ok_and(|status| status.success());
    process::run(
        Command::new("xcrun")
            .args(["simctl", "io", "booted", "screenshot"])
            .arg(path),
    )?;
    // Best effort: the screenshot is taken either way.
    let _ = Command::new("xcrun")
        .args(["simctl", "terminate", "booted", &id])
        .status();
    if !running {
        bail!(
            "{id} exited before the screenshot; see {}",
            log_path.display()
        );
    }
    Ok(())
}
