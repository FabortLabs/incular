//! `cargo incular package`: installers for desktop apps. Each format is made on
//! its own system, with that system's tools: MSIX on Windows, a DMG on macOS,
//! AppImage and Flatpak on Linux.
//!
//! Every package holds [`PackageInfo`], by which the app knows what it was
//! installed from and where its updates are.

pub mod branding;
pub mod config;
pub mod icons;
pub mod linux;
pub mod macos;
pub mod program;
pub mod windows;

use crate::{
    assets,
    cli::PackageArgs,
    config::AppConfig,
    desktop, process,
    project::{Profile, Project},
    updates::Updates,
};
use anyhow::{Context, Result, bail};
use icons::Icon;
use incular_assets::{AppFiles, AssetManifestFormat};
use incular_package::{PackageFormat, PackageInfo};
use std::{
    path::{Path, PathBuf},
    str::FromStr,
};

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

    /// What [`PackageInfo::FILE_NAME`] calls it. A DMG only carries the app, which has no
    /// more to do with it once it is copied out.
    const fn installed_as(self) -> PackageFormat {
        match self {
            Self::Msix => PackageFormat::Msix,
            Self::Dmg => PackageFormat::App,
            Self::AppImage => PackageFormat::AppImage,
            Self::Flatpak => PackageFormat::Flatpak,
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
            "web" => "a web app needs no installer: put what `cargo incular build web --dist` \
                 makes on a web host, and people get the newest version whenever they load it"
                .into(),
            _ => "the formats are msix, dmg, appimage and flatpak".into(),
        })
    }
}

/// [`PackageInfo::FILE_NAME`]'s contents for an app in `format`.
#[must_use]
pub fn info_json(config: &AppConfig, format: Format) -> String {
    let info = PackageInfo {
        id: config.id.clone(),
        version: config.version.clone(),
        build: config.build,
        format: format.installed_as(),
        updates: config.updates.as_ref().map(Updates::source),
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
    files: AppFiles,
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

/// What tells one release from another in a file name: `1.2.0`, or
/// `1.2.0-build6` once `app.build` is raised.
#[must_use]
pub fn release_label(config: &AppConfig) -> String {
    match config.build {
        1 => config.version.clone(),
        build => format!("{}-build{build}", config.version),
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
    let release = release_label(config);
    let words: Vec<_> = words
        .filter(|word| !word.is_empty())
        .chain([release.as_str(), arch])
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
    let files = assets::collect(&project)?;
    let icon = Icon::load(config, &project.dir)?;
    let profile = if args.dist {
        Profile::Dist
    } else {
        Profile::Release
    };
    let built = crate::symbols::NativeCapture::new(profile, true, cfg!(target_os = "macos"), None)
        .build(
            &project,
            profile,
            None,
            None,
            |capture| {
                desktop::compile_for_package(&project, profile, args.features.as_deref(), capture)
            },
            |built| &built.executable,
        )?;
    let executable = built.shipped;
    let built = built.original;
    let libraries = libraries_beside(&built);
    if !libraries.is_empty() {
        eprintln!(
            "note: only the executable is packaged, not what is beside it: {}. If the app loads \
             any of these it won't start elsewhere",
            libraries.join(", ")
        );
    }
    let packager = Packager {
        arch: program::arch_for(&executable, std::env::consts::OS)?,
        executable,
        name: project.target.name(),
        dir: project.generated_dir("package"),
        project: &project,
        config,
        files,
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

/// Copies the executable, and the app's files and [`PackageInfo::FILE_NAME`]
/// beside it.
fn install_executable(packager: &Packager<'_>, format: Format, path: &Path) -> Result<()> {
    process::copy_if_changed(&packager.executable, path)?;
    let directory = path.parent().context("the app has no directory")?;
    assets::package(&packager.files, directory, &[AssetManifestFormat::Binary])?;
    let info = info_json(packager.config, format);
    process::write_if_changed(&path.with_file_name(PackageInfo::FILE_NAME), info)
}
