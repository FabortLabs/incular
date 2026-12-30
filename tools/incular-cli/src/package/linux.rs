//! AppImage: one file that runs on most distributions. Flatpak: a bundle that
//! installs with its sandbox.

use super::{Format, Packager, install_executable, publish, staged};
use crate::{config::AppConfig, desktop, process};
use anyhow::{Context, Result, bail};
use sha2::{Digest as _, Sha256};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

/// The release of <https://github.com/AppImage/type2-runtime> that starts the
/// AppImages, and the digests of its files.
const RUNTIME_VERSION: &str = "20251108";
const RUNTIME_X86_64: &str = "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d";
const RUNTIME_AARCH64: &str = "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444";

/// The `org.freedesktop.Platform` that Flatpaks run on by default.
const FLATPAK_RUNTIME: &str = "25.08";
const FLATHUB: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// Makes the AppImage.
pub(super) fn appimage(packager: &Packager<'_>) -> Result<PathBuf> {
    let output = packager.output(Format::AppImage.extension())?;
    let app_dir = packager.staging("AppDir")?;
    let (id, name) = (&packager.config.id, packager.name);
    let executable = app_dir.join("usr/bin").join(name);
    install_executable(packager, Format::AppImage, &executable)?;
    share(packager, &app_dir.join("usr"), Path::new(name))?;
    // Desktops that integrate AppImages look for these at the top.
    let entry = format!("{id}.desktop");
    process::copy_if_changed(
        &app_dir.join("usr/share/applications").join(&entry),
        &app_dir.join(&entry),
    )?;
    let icon = packager.icon.png(256)?;
    process::write_if_changed(&app_dir.join(format!("{id}.png")), &icon)?;
    process::write_if_changed(&app_dir.join(".DirIcon"), icon)?;
    let app_run = app_dir.join("AppRun");
    process::write_if_changed(&app_run, app_run_script(name))?;
    make_executable(&app_run)?;

    let files = app_dir.with_extension("squashfs");
    process::or_missing(
        process::run_aside(
            Command::new("mksquashfs")
                .args([&app_dir, &files])
                .args(["-noappend", "-root-owned", "-no-xattrs", "-comp", "zstd"])
                .args(["-quiet", "-no-progress"]),
        ),
        "AppImages need mksquashfs: install the squashfs-tools package",
    )?;
    // An AppImage is the runtime with a file system behind it.
    let read = |path: &Path| {
        std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
    };
    let mut image = read(&runtime(packager)?)?;
    image.append(&mut read(&files)?);
    let staged = staged(&output, packager.dir.join(".work").as_path());
    process::write_if_changed(&staged, image)?;
    make_executable(&staged)?;
    publish(&staged, &output)?;
    if let Some((major, minor)) = newest_glibc(&read(&executable)?) {
        eprintln!(
            "note: the app runs on distributions with glibc {major}.{minor} or newer; build it on \
             an older one to reach more"
        );
    }
    Ok(output)
}

/// The script an AppImage starts.
#[must_use]
pub fn app_run_script(name: &str) -> String {
    format!(
        "#!/bin/sh\n\
         here=\"${{APPDIR:-$(dirname \"$(readlink -f \"$0\")\")}}\"\n\
         exec \"$here/usr/bin/{name}\" \"$@\"\n"
    )
}

/// The newest `GLIBC_2.x` symbol version a program names.
#[must_use]
pub fn newest_glibc(program: &[u8]) -> Option<(u32, u32)> {
    const PREFIX: &[u8] = b"GLIBC_";
    program
        .windows(PREFIX.len() + 8)
        .filter(|window| window.starts_with(PREFIX))
        .filter_map(|window| {
            let version = window[PREFIX.len()..].split(|byte| *byte == 0).next()?;
            let mut parts = std::str::from_utf8(version).ok()?.split('.');
            Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
        })
        .max()
}

/// The AppImage runtime for this computer, downloaded once.
fn runtime(packager: &Packager<'_>) -> Result<PathBuf> {
    let (arch, digest) = match packager.arch {
        "x86_64" => ("x86_64", RUNTIME_X86_64),
        "aarch64" => ("aarch64", RUNTIME_AARCH64),
        other => bail!("AppImages for {other} are not supported yet"),
    };
    let matches = |bytes: &[u8]| {
        let mut actual = String::new();
        for byte in Sha256::digest(bytes) {
            // Writing to a `String` can't fail.
            let _ = write!(actual, "{byte:02x}");
        }
        actual == digest
    };
    let path = packager
        .project
        .generated_root()
        .join(format!("appimage-runtime-{RUNTIME_VERSION}-{arch}"));
    if std::fs::read(&path).is_ok_and(|bytes| matches(&bytes)) {
        return Ok(path);
    }
    let url = format!(
        "https://github.com/AppImage/type2-runtime/releases/download/{RUNTIME_VERSION}/runtime-{arch}"
    );
    if packager.project.is_offline() {
        bail!(
            "AppImages need {url}, which --offline leaves out; run once without it, or put the \
             file at {}",
            path.display()
        );
    }
    let bytes = process::http_agent(true)
        .get(&url)
        .call()
        .and_then(|mut response| response.body_mut().read_to_vec())
        .with_context(|| format!("cannot download {url}"))?;
    if !matches(&bytes) {
        bail!("{url} is not the file this tool was made for, so it was not used");
    }
    process::write_if_changed(&path, bytes)?;
    Ok(path)
}

/// Makes the Flatpak bundle.
pub(super) fn flatpak(packager: &Packager<'_>) -> Result<PathBuf> {
    let config = packager.config;
    let id = &config.id;
    if id.split('.').count() < 3 {
        bail!("Flatpak wants an app.id of three parts or more, like \"com.example.{id}\"");
    }
    let arch = flatpak_arch(packager.arch);
    let output = packager.output(Format::Flatpak.extension())?;
    let work = packager.staging("flatpak")?;
    let build = work.join("build");
    let files = build.join("files");
    let executable = files.join("bin").join(packager.name);
    install_executable(packager, Format::Flatpak, &executable)?;
    share(packager, &files, Path::new(packager.name))?;
    // What `flatpak build-init` writes, which wants the runtime and its SDK
    // installed although nothing is compiled.
    process::write_if_changed(
        &build.join("metadata"),
        flatpak_metadata(config, packager.name, arch),
    )?;
    std::fs::create_dir_all(build.join("var/tmp"))?;
    let flatpak = |arguments: &[&str]| {
        let mut command = Command::new("flatpak");
        command.args(arguments).current_dir(&work);
        process::or_missing(
            process::output(&mut command),
            "Flatpaks need the flatpak package",
        )
    };
    let mut finish = vec!["build-finish".to_owned(), "build".to_owned()];
    finish.extend(flatpak_permissions(config));
    flatpak(&finish.iter().map(String::as_str).collect::<Vec<_>>())?;
    let arch = format!("--arch={arch}");
    flatpak(&["build-export", &arch, "repo", "build"])?;
    let staged = staged(&output, &work);
    let file = staged.file_name().and_then(|name| name.to_str());
    let file = file.context("the app's name is not UTF-8")?;
    let runtime_repo = format!("--runtime-repo={FLATHUB}");
    flatpak(&["build-bundle", &arch, "repo", file, id, &runtime_repo])?;
    publish(&staged, &output)?;
    let program = std::fs::read(&packager.executable)
        .with_context(|| format!("cannot read {}", packager.executable.display()))?;
    if let Some((major, minor)) = newest_glibc(&program) {
        eprintln!(
            "note: this computer's compiler and libraries built the app, so it needs a \
             org.freedesktop.Platform with glibc {major}.{minor} or newer; it asks for version {}",
            flatpak_runtime(config)
        );
    }
    Ok(output)
}

/// A processor as Flatpak names it.
fn flatpak_arch(arch: &str) -> &str {
    if arch == "x86" { "i386" } else { arch }
}

fn flatpak_runtime(config: &AppConfig) -> &str {
    let runtime = config.package.linux.flatpak_runtime.as_deref();
    runtime.unwrap_or(FLATPAK_RUNTIME)
}

/// A Flatpak's `metadata` before `build-finish` adds the permissions.
#[must_use]
pub fn flatpak_metadata(config: &AppConfig, command: &str, arch: &str) -> String {
    let version = flatpak_runtime(config);
    format!(
        "[Application]\nname={}\nruntime=org.freedesktop.Platform/{arch}/{version}\n\
         sdk=org.freedesktop.Sdk/{arch}/{version}\ncommand={command}\n",
        config.id
    )
}

/// What the sandbox lets the app do: draw, play sound, use the network, show
/// notifications and a tray icon, and what `[permissions]` declares. Files the user picks need nothing.
#[must_use]
pub fn flatpak_permissions(config: &AppConfig) -> Vec<String> {
    let declared = &config.permissions;
    let mut options = vec![
        "--share=ipc",
        "--share=network",
        "--socket=wayland",
        "--socket=fallback-x11",
        "--socket=pulseaudio",
        // Cameras have no permission of their own.
        if declared.camera.is_some() {
            "--device=all"
        } else {
            "--device=dri"
        },
        // Elsewhere on a desktop these need no declaration either, and the
        // app is told that they work.
        "--talk-name=org.freedesktop.Notifications",
        "--talk-name=org.kde.StatusNotifierWatcher",
    ];
    if declared.bluetooth.is_some() {
        options.extend(["--allow=bluetooth", "--system-talk-name=org.bluez"]);
    }
    if declared.biometrics.is_some() {
        options.push("--system-talk-name=net.reactivated.Fprint");
    }
    options
        .into_iter()
        .map(str::to_owned)
        .chain(config.package.linux.flatpak_permissions.iter().cloned())
        .collect()
}

/// Writes what desktops read about the app below `prefix`: the entry in the
/// menu, which starts `command`, the icon and the description.
fn share(packager: &Packager<'_>, prefix: &Path, command: &Path) -> Result<()> {
    let config = packager.config;
    let id = &config.id;
    let share = prefix.join("share");
    process::write_if_changed(
        &share.join("applications").join(format!("{id}.desktop")),
        // A packaged app's windows have its id; see `application_id` in
        // `incular-desktop`.
        desktop::desktop_entry(config, command, id),
    )?;
    process::write_if_changed(
        &share.join("metainfo").join(format!("{id}.metainfo.xml")),
        metainfo(config),
    )?;
    for size in [48, 128, 256, 512] {
        process::write_if_changed(
            &share
                .join("icons/hicolor")
                .join(format!("{size}x{size}/apps/{id}.png")),
            packager.icon.png(size)?,
        )?;
    }
    Ok(())
}

/// What software centers show, in AppStream's format.
#[must_use]
pub fn metainfo(config: &AppConfig) -> String {
    let escape = process::xml_escape;
    let (id, name) = (escape(&config.id), escape(&config.name));
    let description = config.package.description.as_deref();
    let description = escape(description.unwrap_or(&config.name));
    let summary = description.trim_end_matches('.');
    let publisher = escape(config.publisher());
    // The id without its last part names whoever makes the app.
    let developer = escape(config.id.rsplit_once('.').map_or(&*config.id, |(id, _)| id));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- Generated by `cargo incular` from Incular.toml; edits are overwritten. -->
<component type="desktop-application">
  <id>{id}</id>
  <metadata_license>CC0-1.0</metadata_license>
  <name>{name}</name>
  <summary>{summary}</summary>
  <description><p>{description}</p></description>
  <developer id="{developer}"><name>{publisher}</name></developer>
  <launchable type="desktop-id">{id}.desktop</launchable>
  <content_rating type="oars-1.1" />
</component>
"#
    )
}

fn make_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .with_context(|| format!("cannot make {} executable", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
