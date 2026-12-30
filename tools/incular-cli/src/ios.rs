//! iOS: cross-compile the app's binary, wrap it in an `.app` bundle with an
//! `Info.plist` generated from `Incular.toml`, sign it ad hoc, and run it on
//! the booted simulator.

use crate::{
    Attach, assets,
    config::{AppConfig, NetworkConfig, PlistValue},
    process,
    project::{Profile, Project},
};
use anyhow::{Context, Result, bail};
use incular_assets::AssetManifestFormat;
use std::{
    fmt::Write as _,
    net::Ipv4Addr,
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
    let files = assets::collect(project)?;
    let features = features.unwrap_or(&config.mobile_features);
    let triple = destination.triple();
    let mut command = project.cargo("build");
    command
        .args(["--target", triple, "--no-default-features"])
        .args(profile.cargo_args())
        .env("IPHONEOS_DEPLOYMENT_TARGET", &config.ios.deployment_target);
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    process::run(&mut command)?;
    let name = project.target.name();
    let executable = project
        .target_dir
        .join(triple)
        .join(profile.dir())
        .join(project.target.output_path(""));
    let app = project.generated_dir("ios").join(format!("{name}.app"));
    // Signing seals the whole bundle, so it is rebuilt from scratch.
    if app.exists() {
        std::fs::remove_dir_all(&app).with_context(|| format!("cannot clear {}", app.display()))?;
    }
    process::copy_if_changed(&executable, &app.join(name))?;
    process::write_if_changed(
        &app.join("Info.plist"),
        info_plist(config, name, destination),
    )?;
    assets::package(&files, &app, &[AssetManifestFormat::Binary])?;
    process::run(
        Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app),
    )?;
    Ok(app)
}

const ORIENTATIONS: &str = "UISupportedInterfaceOrientations";
const IPAD_ORIENTATIONS: &str = "UISupportedInterfaceOrientations~ipad";

/// The bundle's `Info.plist`: the keys every Incular app needs, then
/// `[ios.info]`, whose entries replace generated ones with the same key.
#[must_use]
pub fn info_plist(config: &AppConfig, executable: &str, destination: Destination) -> String {
    let escape = process::xml_escape;
    let string = |value: &str| format!("<string>{}</string>", escape(value));
    let generated = [
        ("CFBundleIdentifier", string(&config.ios_bundle_id())),
        ("CFBundleExecutable", string(executable)),
        ("CFBundleName", string(&config.name)),
        ("CFBundleDisplayName", string(&config.name)),
        ("CFBundlePackageType", string("APPL")),
        ("CFBundleShortVersionString", string(&config.version)),
        ("CFBundleVersion", string(&config.build.to_string())),
        ("CFBundleInfoDictionaryVersion", string("6.0")),
        (
            "CFBundleSupportedPlatforms",
            format!("<array>{}</array>", string(destination.platform())),
        ),
        ("LSRequiresIPhoneOS", "<true/>".to_owned()),
        ("MinimumOSVersion", string(&config.ios.deployment_target)),
        (
            "UIDeviceFamily",
            "<array><integer>1</integer><integer>2</integer></array>".to_owned(),
        ),
        ("UILaunchScreen", "<dict/>".to_owned()),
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
    ];
    let mut plist = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!-- Generated by `cargo incular` from Incular.toml; edits are overwritten. -->\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n",
    );
    let configured = config.ios.info.iter().map(|(key, value)| {
        let mut xml = String::new();
        plist_value(&mut xml, value);
        (key.as_str(), xml)
    });
    let entries = generated
        .into_iter()
        .chain(transport_security(&config.network).map(|xml| ("NSAppTransportSecurity", xml)))
        .filter(|(key, _)| {
            // The app's own orientations are for both kinds of device.
            let shadowed = *key == IPAD_ORIENTATIONS && config.ios.info.contains_key(ORIENTATIONS);
            !shadowed && !config.ios.info.contains_key(*key)
        })
        .chain(configured);
    for (key, value) in entries {
        // Writing to a `String` can't fail.
        let _ = writeln!(plist, "    <key>{}</key>{value}", escape(key));
    }
    plist.push_str("</dict>\n</plist>\n");
    plist
}

/// Appends `value` as a property list element.
fn plist_value(xml: &mut String, value: &PlistValue) {
    // Writing to a `String` can't fail.
    let _ = match value {
        PlistValue::String(text) => write!(xml, "<string>{}</string>", process::xml_escape(text)),
        PlistValue::Bool(value) => write!(xml, "<{value}/>"),
        PlistValue::Integer(number) => write!(xml, "<integer>{number}</integer>"),
        PlistValue::Real(number) => write!(xml, "<real>{number}</real>"),
        PlistValue::Array(items) => {
            xml.push_str("<array>");
            items.iter().for_each(|item| plist_value(xml, item));
            write!(xml, "</array>")
        }
        PlistValue::Dict(entries) => {
            xml.push_str("<dict>");
            for (key, value) in entries {
                let _ = write!(xml, "<key>{}</key>", process::xml_escape(key));
                plist_value(xml, value);
            }
            write!(xml, "</dict>")
        }
    };
}

/// App Transport Security's exceptions for `[network]`, if it asks for any.
fn transport_security(network: &NetworkConfig) -> Option<String> {
    if network.cleartext {
        return Some("<dict><key>NSAllowsArbitraryLoads</key><true/></dict>".to_owned());
    }
    if network.cleartext_domains.is_empty() {
        return None;
    }
    // iOS matches exceptions by name only. Hosts on the local network, which
    // are what an address usually is, have a switch of their own.
    let (addresses, names): (Vec<_>, Vec<_>) = network
        .cleartext_domains
        .iter()
        .partition(|domain| domain.parse::<Ipv4Addr>().is_ok());
    let mut xml = String::from("<dict>");
    if !addresses.is_empty() {
        xml.push_str("<key>NSAllowsLocalNetworking</key><true/>");
    }
    if !names.is_empty() {
        xml.push_str("<key>NSExceptionDomains</key><dict>");
        for name in names {
            // Writing to a `String` can't fail.
            let _ = write!(
                xml,
                "<key>{}</key><dict><key>NSIncludesSubdomains</key><true/>\
                 <key>NSExceptionAllowsInsecureHTTPLoads</key><true/></dict>",
                process::xml_escape(name)
            );
        }
        xml.push_str("</dict>");
    }
    xml.push_str("</dict>");
    Some(xml)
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
