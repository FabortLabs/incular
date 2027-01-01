//! `cargo incular package`: installers for desktop apps. Each format is made on
//! its own system, with that system's tools: MSIX on Windows, a DMG on macOS,
//! AppImage and Flatpak on Linux.
//!
//! Every package holds [`INFO_FILE`], by which the app knows what it was
//! installed from and where its updates are.

pub mod config;
pub mod icons;
pub mod linux;
pub mod macos;
pub mod program;
pub mod windows;

use crate::{
    cli::PackageArgs,
    config::AppConfig,
    desktop, process,
    project::{Profile, Project},
    updates::Updates,
};
use anyhow::{Context, Result, bail};
use icons::Icon;
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    str::FromStr,
};

/// The file in every package that tells the running app about it. It is beside
/// the executable, and in `Contents/Resources` on macOS.
pub const INFO_FILE: &str = "incular-package.json";

/// What to make.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Msix,
    Dmg,
    AppImage,
    Flatpak,
}

impl Format {
    /// What this computer makes when the command line names nothing.
    const DEFAULT: Option<Self> = if cfg!(windows) {
        Some(Self::Msix)
    } else if cfg!(target_os = "macos") {
        Some(Self::Dmg)
    } else if cfg!(target_os = "linux") {
        Some(Self::AppImage)
    } else {
        None
    };

    /// The file name's extension.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Msix => "msix",
            Self::Dmg => "dmg",
            Self::AppImage => "AppImage",
            Self::Flatpak => "flatpak",
        }
    }

    /// The system that has its tools, as `std::env::consts::OS` and people
    /// name it.
    const fn system(self) -> (&'static str, &'static str) {
        match self {
            Self::Msix => ("windows", "Windows"),
            Self::Dmg => ("macos", "macOS"),
            Self::AppImage | Self::Flatpak => ("linux", "Linux"),
        }
    }

    /// What [`INFO_FILE`] calls it. A DMG only carries the app, which has no
    /// more to do with it once it is copied out.
    const fn installed_as(self) -> &'static str {
        match self {
            Self::Msix => "msix",
            Self::Dmg => "app",
            Self::AppImage => "appimage",
            Self::Flatpak => "flatpak",
        }
    }
}

impl FromStr for Format {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Err(match name.to_ascii_lowercase().as_str() {
            "msix" => return Ok(Self::Msix),
            "dmg" => return Ok(Self::Dmg),
            "appimage" => return Ok(Self::AppImage),
            "flatpak" => return Ok(Self::Flatpak),
            "android" | "apk" | "aab" => "Android's package is a build: `cargo incular build \
                 android --release --bundle` makes the .aab for Google Play, and without --bundle \
                 an .apk"
                .into(),
            "ios" | "ipa" => "`cargo incular build ios --device --release` makes the app; sign it \
                 with your provisioning profile in Xcode, which uploads it to the App Store"
                .into(),
            "web" => "a web app needs no installer: put the page and its wasm on a web host, and \
                 people get the newest version whenever they load it"
                .into(),
            _ => "the formats are msix, dmg, appimage and flatpak".into(),
        })
    }
}

/// [`INFO_FILE`]'s contents.
#[derive(Debug, Serialize)]
struct Info<'a> {
    id: &'a str,
    version: &'a str,
    build: u32,
    format: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    updates: Option<&'a Updates>,
}

/// [`INFO_FILE`] for an app in `format`.
#[must_use]
pub fn info_json(config: &AppConfig, format: Format) -> String {
    let info = Info {
        id: &config.id,
        version: &config.version,
        build: config.build,
        format: format.installed_as(),
        updates: config.updates.as_ref(),
    };
    serde_json::to_string_pretty(&info).expect("strings and numbers are JSON") + "\n"
}

/// An app that is built and ready to be packaged.
struct Packager<'a> {
    project: &'a Project,
    config: &'a AppConfig,
    /// The Cargo target's name, which the executable keeps.
    name: &'a str,
    executable: PathBuf,
    /// The processor it is for, as Rust names it.
    arch: &'static str,
    icon: Icon,
    /// Where the packages go. Each format works in a directory below it.
    dir: PathBuf,
}

impl Packager<'_> {
    /// An empty directory for one format's files.
    fn staging(&self, name: &str) -> Result<PathBuf> {
        let dir = self.dir.join(".work").join(name);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)
                .with_context(|| format!("cannot clear {}", dir.display()))?;
        }
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        Ok(dir)
    }

    /// The finished package's path, with an older one there gone. Work on a
    /// file of the same name in a staging directory and [`publish`] it last:
    /// what is here is complete and signed, or missing.
    fn output(&self, extension: &str) -> Result<PathBuf> {
        let name = output_name(self.config, self.arch);
        let path = self.dir.join(format!("{name}.{extension}"));
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).with_context(|| format!("cannot replace {}", path.display()))
            }
            _ => Ok(path),
        }
    }
}

/// `output`'s name in the staging directory `dir`.
fn staged(output: &Path, dir: &Path) -> PathBuf {
    dir.join(output.file_name().unwrap_or_default())
}

/// Moves the finished `file` to where the user finds it.
fn publish(file: &Path, output: &Path) -> Result<()> {
    std::fs::rename(file, output).with_context(|| format!("cannot write {}", output.display()))
}

/// The shared libraries in the executable's directory that Cargo didn't put
/// there: a dependency's build script did, so the app may load them.
#[must_use]
pub fn libraries_beside(built: &desktop::Compiled) -> Vec<String> {
    let Some(entries) = built
        .executable
        .parent()
        .and_then(|dir| std::fs::read_dir(dir).ok())
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && !built.files.contains(path))
        .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            // `libfoo.so.1` too.
            [".dll", ".dylib", ".so"]
                .iter()
                .any(|end| lower.ends_with(end))
                || lower.contains(".so.")
        })
        .collect();
    names.sort();
    names
}

/// `My-App-1.2.0-x86_64`: a package's file name before its extension. It reads
/// well in an address too.
#[must_use]
pub fn output_name(config: &AppConfig, arch: &str) -> String {
    let words = config
        .name
        .split(|character: char| !character.is_alphanumeric());
    let words: Vec<_> = words
        .filter(|word| !word.is_empty())
        .chain([config.version.as_str(), arch])
        .collect();
    words.join("-")
}

/// The app's name as a file name that every system takes.
#[must_use]
pub fn file_name(name: &str) -> String {
    let name = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
    // Windows drops a dot or space at the end, and a dot in front hides files.
    name.trim_matches(['.', ' ']).to_owned()
}

/// Builds the app and makes the packages `args` asks for.
pub fn run(args: &PackageArgs) -> Result<()> {
    let mut formats = args.formats.clone();
    formats.dedup();
    if formats.is_empty() {
        formats.extend(Format::DEFAULT);
    }
    if formats.is_empty() {
        bail!("installers are made on Windows, macOS and Linux");
    }
    for format in &formats {
        let (os, name) = format.system();
        if os != std::env::consts::OS {
            bail!(
                "only {name} has the tools that make a .{} file; run this there, or on a CI \
                 runner with {name}",
                format.extension()
            );
        }
    }
    let project = Project::find(&args.which.selection())?;
    let config = &project.config;
    // Before the build, which takes longer than finding a mistake here.
    let icon = Icon::load(config, &project.dir)?;
    let profile = if args.dist {
        Profile::Dist
    } else {
        Profile::Release
    };
    let built = desktop::compile_for_package(&project, profile, args.features.as_deref())?;
    let libraries = libraries_beside(&built);
    if !libraries.is_empty() {
        eprintln!(
            "note: only the executable is packaged, not what is beside it: {}. If the app loads \
             any of these it won't start elsewhere",
            libraries.join(", ")
        );
    }
    let packager = Packager {
        arch: program::arch_for(&built.executable, std::env::consts::OS)?,
        executable: built.executable,
        name: project.target.name(),
        dir: project.generated_dir("package"),
        project: &project,
        config,
        icon,
    };
    for format in formats {
        let made = match format {
            Format::Msix => vec![windows::msix(&packager)?],
            Format::Dmg => macos::dmg(&packager)?,
            Format::AppImage => vec![linux::appimage(&packager)?],
            Format::Flatpak => vec![linux::flatpak(&packager)?],
        };
        for path in made {
            println!("{}", path.display());
        }
    }
    Ok(())
}

/// Copies the executable, and [`INFO_FILE`] beside it.
fn install_executable(packager: &Packager<'_>, format: Format, path: &Path) -> Result<()> {
    process::copy_if_changed(&packager.executable, path)?;
    let info = info_json(packager.config, format);
    process::write_if_changed(&path.with_file_name(INFO_FILE), info)
}
