//! The app bundle, signed for people outside the App Store, in a disk image.

use super::{Format, Packager, file_name, info_json, publish, staged};
use crate::{
    config::AppConfig,
    desktop,
    permissions::{Permissions, PhotosAccess},
    plist, process,
};
use anyhow::{Context, Result, bail};
use incular_package::PackageInfo;
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The icon's name in `Contents/Resources`.
const ICON: &str = "AppIcon";

/// Makes the DMG, and with `[updates]` the archive that the updater installs.
pub(super) fn dmg(packager: &Packager<'_>) -> Result<Vec<PathBuf>> {
    let config = packager.config;
    let macos = &config.package.macos;
    let image = packager.output(Format::Dmg.extension())?;
    let archive = packager.output("app.tar.gz")?;
    let finished = packager.staging("finished")?;
    let stage = packager.staging("dmg")?;
    let bundle = format!("{}.app", file_name(&config.name));
    let app = stage.join(&bundle);
    write_bundle(packager, &app)?;

    let identity = macos.identity.as_deref();
    let identity = identity
        .map(|identity| process::expand_variable(identity, "package.macos.identity"))
        .transpose()?;
    let entitlements = app.with_extension("entitlements");
    process::write_if_changed(&entitlements, self::entitlements(config))?;
    let mut sign = codesign(identity.as_deref());
    // Apple notarizes only apps with the hardened runtime.
    sign.args(["--options", "runtime", "--entitlements"])
        .arg(&entitlements);
    process::run_aside(sign.arg(&app))?;
    std::fs::remove_file(&entitlements)?;
    if identity.is_none() {
        eprintln!(
            "note: signed for this Mac only: others say that the app is damaged. Set \
             package.macos.identity to your Developer ID Application certificate"
        );
    } else if macos.notary_profile.is_none() {
        eprintln!(
            "note: not notarized, so Macs refuse the app when it is downloaded; see \
             package.macos.notary-profile"
        );
    }

    let staged_image = staged(&image, &finished);
    disk_image(&stage, &config.name, &staged_image, identity.as_deref())?;
    if let Some(profile) = &macos.notary_profile {
        let profile = process::expand_variable(profile, "package.macos.notary-profile")?;
        let answer = Command::new("xcrun")
            .args(["notarytool", "submit"])
            .arg(&staged_image)
            .args(["--keychain-profile", &profile, "--wait"])
            .args(["--output-format", "json"])
            .stderr(std::process::Stdio::inherit())
            .output()
            .context("cannot start xcrun")?;
        // Its status is no answer: Apple's refusal may count as a success.
        check_notarized(&answer.stdout, &profile)?;
        // The ticket covers the app too. With it inside, a Mac that is
        // offline opens the app as well.
        let staple = |path: &Path| {
            process::run_aside(Command::new("xcrun").args(["stapler", "staple"]).arg(path))
        };
        staple(&app)?;
        staple(&staged_image)?;
    }
    let staged_archive = staged(&archive, &finished);
    if config.updates.is_some() {
        process::run_aside(
            Command::new("tar")
                // Leaves out the files that hold a Mac's extra attributes.
                .env("COPYFILE_DISABLE", "1")
                .arg("-czf")
                .arg(&staged_archive)
                .arg("-C")
                .arg(&stage)
                .arg(&bundle),
        )?;
    }
    publish(&staged_image, &image)?;
    let mut made = vec![image];
    if config.updates.is_some() {
        publish(&staged_archive, &archive)?;
        made.push(archive);
    }
    Ok(made)
}

/// Fails unless `answer`, the JSON of `notarytool submit`, says that Apple
/// accepted the app, and says how to learn why not.
pub fn check_notarized(answer: &[u8], profile: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Answer {
        id: String,
        status: String,
    }
    let Ok(Answer { id, status }) = serde_json::from_slice(answer) else {
        bail!(
            "Apple's notary service gave no answer: {}",
            String::from_utf8_lossy(answer).trim()
        );
    };
    if status != "Accepted" {
        bail!(
            "Apple refused to notarize the app ({status}). Why: xcrun notarytool log {id} \
             --keychain-profile {profile}"
        );
    }
    Ok(())
}

fn write_bundle(packager: &Packager<'_>, app: &Path) -> Result<()> {
    let config = packager.config;
    desktop::write_bundle(
        app,
        &packager.files,
        packager.name,
        &packager.executable,
        info_plist(config, packager.name),
    )?;
    let resources = app.join("Contents/Resources");
    process::write_if_changed(
        &resources.join(ICON).with_extension("icns"),
        packager.icon.icns()?,
    )?;
    process::write_if_changed(
        &resources.join(PackageInfo::FILE_NAME),
        info_json(config, Format::Dmg),
    )
}

/// The packaged app's `Info.plist`.
#[must_use]
pub fn info_plist(config: &AppConfig, executable: &str) -> String {
    let mut entries = desktop::plist_entries(config, executable);
    entries.extend([
        ("CFBundleIconFile", plist::string(ICON)),
        (
            "LSMinimumSystemVersion",
            plist::string(config.macos_minimum_version()),
        ),
        (
            "LSApplicationCategoryType",
            plist::string(config.package.category.apple()),
        ),
    ]);
    plist::document(entries)
}

/// What the hardened runtime must let the app use: the declared permissions,
/// and `[package.macos] entitlements`.
#[must_use]
pub fn entitlements(config: &AppConfig) -> String {
    let Permissions {
        camera,
        microphone,
        location,
        photos,
        contacts,
        calendar,
        speech_recognition,
        ..
    } = &config.permissions;
    let reads_photos = photos
        .as_ref()
        .is_some_and(|photos| photos.access == PhotosAccess::Read);
    let own = &config.package.macos.entitlements;
    let derived = [
        ("com.apple.security.device.camera", camera.is_some()),
        (
            "com.apple.security.device.audio-input",
            microphone.is_some() || speech_recognition.is_some(),
        ),
        (
            "com.apple.security.personal-information.location",
            location.is_some(),
        ),
        (
            "com.apple.security.personal-information.photos-library",
            reads_photos,
        ),
        (
            "com.apple.security.personal-information.addressbook",
            contacts.is_some(),
        ),
        (
            "com.apple.security.personal-information.calendars",
            calendar.is_some(),
        ),
    ]
    .into_iter()
    .filter(|(key, needed)| *needed && !own.contains_key(*key))
    .map(|(key, _)| (key, "<true/>".to_owned()));
    let own = own.iter().map(|(key, value)| {
        let mut xml = String::new();
        plist::write_value(&mut xml, value);
        (key.as_str(), xml)
    });
    plist::document(derived.chain(own))
}

/// `codesign` with `identity`, or an ad hoc signature.
fn codesign(identity: Option<&str>) -> Command {
    let mut command = Command::new("codesign");
    command.args(["--force", "--sign", identity.unwrap_or("-")]);
    if identity.is_some() {
        command.arg("--timestamp");
    }
    command
}

/// Packs the app in `stage` beside a link to `/Applications`, to drag it to.
fn disk_image(stage: &Path, name: &str, image: &Path, identity: Option<&str>) -> Result<()> {
    let link = stage.join("Applications");
    #[cfg(unix)]
    std::os::unix::fs::symlink("/Applications", &link)?;
    process::run_aside(
        Command::new("hdiutil")
            .args(["create", "-quiet", "-ov", "-format", "UDZO", "-fs", "HFS+"])
            .args(["-volname", name, "-srcfolder"])
            .arg(stage)
            .arg(image),
    )?;
    let _ = std::fs::remove_file(link);
    if identity.is_some() {
        process::run_aside(codesign(identity).arg(image))?;
    }
    Ok(())
}
