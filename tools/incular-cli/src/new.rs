//! `cargo incular new`: a counter app with an `Incular.toml`, ready for
//! `cargo incular run` on every platform.

use crate::{cli::NewArgs, config, process};
use anyhow::{Context, Result, bail};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

/// The Incular release this tool belongs to, which new apps depend on.
const INCULAR_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What to create.
#[derive(Clone, Debug)]
pub struct NewApp {
    /// The package name.
    pub package: String,
    /// Shown under the app icon.
    pub name: String,
    pub id: String,
    /// A local Incular checkout to depend on, instead of crates.io.
    pub incular_path: Option<PathBuf>,
}

impl NewApp {
    /// Fills in the name and id from the directory name where `args` leaves
    /// them out, and validates them.
    pub fn from_args(args: &NewArgs) -> Result<Self> {
        let package = args
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .context("the app's directory needs a UTF-8 name")?
            .to_owned();
        if !package.starts_with(|character: char| character.is_ascii_alphabetic())
            || !package
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character))
        {
            bail!(
                "{package:?} is not a package name: use ASCII letters, digits, - and _, \
                 starting with a letter"
            );
        }
        let id = args
            .id
            .clone()
            .unwrap_or_else(|| format!("com.example.{}", process::identifier(&package)));
        config::check_app_id(&id)?;
        let name = args.name.clone().unwrap_or_else(|| title(&package));
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            bail!("--name must be non-empty text on one line");
        }
        let incular_path = args
            .incular_path
            .as_deref()
            .map(|path| {
                std::fs::canonicalize(path)
                    .with_context(|| format!("cannot find Incular checkout {}", path.display()))
            })
            .transpose()?;
        Ok(Self {
            package,
            name,
            id,
            incular_path,
        })
    }

    /// The new app's files, by path relative to its directory.
    pub fn files(&self) -> Result<Vec<(&'static str, String)>> {
        Ok(vec![
            ("Cargo.toml", self.cargo_toml()?),
            (config::FILE_NAME, self.incular_toml()),
            ("src/main.rs", MAIN_RS.to_owned()),
            (".gitignore", "/target\n".to_owned()),
        ])
    }

    fn cargo_toml(&self) -> Result<String> {
        let features = "default-features = false, features = [\"controls\", \"material\"]";
        let mut dependency = format!("incular = {{ version = \"{INCULAR_VERSION}\", {features} }}");
        let mut patches = String::new();
        if let Some(checkout) = &self.incular_path {
            let facade = checkout.join("crates").join("incular");
            let facade = if facade.join("Cargo.toml").is_file() {
                facade
            } else {
                checkout.clone()
            };
            dependency = format!(
                "incular = {{ path = {}, {features} }}",
                toml_string(&process::portable(&facade))
            );
            patches = checkout_patches(checkout)?;
        }
        let package = &self.package;
        Ok(format!(
            r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"

[dependencies]
{dependency}

[features]
default = ["desktop"]
# The native desktop runner (Windows, macOS and Linux).
desktop = ["incular/desktop"]
# The Android and iOS embedders: `cargo incular` builds mobile targets with
# default features off and these on (build.mobile-features in Incular.toml).
mobile = ["incular/mobile"]
# Live code patching while `cargo incular run` serves a debug desktop build.
hot-reload = ["incular/hot-reload"]
{patches}"#
        ))
    }

    fn incular_toml(&self) -> String {
        let name = toml_string(&self.name);
        let id = &self.id;
        format!(
            r#"# How `cargo incular` builds and packages this app.

[app]
# Shown under the app icon.
name = {name}
# The Android applicationId, and the iOS bundle id with each _ as -.
id = "{id}"
# Android versionCode and iOS CFBundleVersion: raise it for every store upload.
build = 1
# The version people see; the package version when left out.
# version = "1.0.0"

[android]
min-sdk = 26
# <uses-permission>s beyond INTERNET, like "android.permission.CAMERA".
permissions = []

[ios]
deployment-target = "16.0"
# Info.plist entries, like NSCameraUsageDescription = "Scans receipts".
info = {{}}
"#
        )
    }
}

/// `[patch.crates-io]` entries of the checkout's workspace, pointed at the
/// checkout: Incular builds against the vendored crates its own workspace
/// patches in.
fn checkout_patches(checkout: &Path) -> Result<String> {
    let manifest = checkout.join("Cargo.toml");
    let Ok(text) = std::fs::read_to_string(&manifest) else {
        return Ok(String::new());
    };
    let table: toml::Table =
        toml::from_str(&text).with_context(|| format!("in {}", manifest.display()))?;
    let Some(patches) = table
        .get("patch")
        .and_then(|patch| patch.get("crates-io"))
        .and_then(toml::Value::as_table)
    else {
        return Ok(String::new());
    };
    let mut section = String::from(
        "\n# The crates the Incular checkout patches, as its own workspace does.\n\
         [patch.crates-io]\n",
    );
    for (name, entry) in patches {
        if let Some(path) = entry.get("path").and_then(toml::Value::as_str) {
            // Writing to a `String` can't fail.
            let _ = writeln!(
                section,
                "{name} = {{ path = {} }}",
                toml_string(&process::portable(&checkout.join(path)))
            );
        }
    }
    Ok(section)
}

/// `text` as a TOML basic string.
fn toml_string(text: &str) -> String {
    let mut quoted = String::from("\"");
    for character in text.chars() {
        match character {
            '"' | '\\' => {
                quoted.push('\\');
                quoted.push(character);
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// `my_app` → `My App`.
fn title(package: &str) -> String {
    package
        .split(['_', '-'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut characters = word.chars();
            characters
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + characters.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Creates the app in `args.path`, which must not exist or be empty.
pub fn create(args: &NewArgs) -> Result<()> {
    let app = NewApp::from_args(args)?;
    let dir = &args.path;
    if std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some()) {
        bail!("{} already exists and is not empty", dir.display());
    }
    for (path, contents) in app.files()? {
        process::write_if_changed(&dir.join(path), contents)?;
    }
    eprintln!(
        "Created {} in {}. Next:\n\n    cd {}\n    cargo incular run          # on this computer, with hot reload\n    cargo incular run android  # on a phone or emulator\n    cargo incular doctor       # what each platform still needs",
        app.name,
        dir.display(),
        dir.display()
    );
    Ok(())
}

const MAIN_RS: &str = r#"use incular::controls_prelude::PrimaryButton;
use incular::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // State lives outside the build closure and survives every rebuild and
    // hot reload.
    let count = Signal::new(0_u32);

    let app = Application::new(move |_cx| {
        let increment = count.clone();
        let rows: Vec<Widget> = vec![
            // Reading the signal subscribes this build to it.
            Text::new(format!("Clicked {} times", count.get())).into(),
            PrimaryButton::builder()
                .label("Click me")
                .on_click(move || increment.update(|n| *n += 1))
                .build()
                .into(),
        ];
        Directionality::new(
            TextDirection::Ltr,
            Container::builder()
                .alignment(Alignment::CENTER)
                .child(
                    Column::builder()
                        .main_axis_size(MainAxisSize::Min)
                        .spacing(12.0)
                        .children(rows)
                        .build(),
                )
                .build(),
        )
        .into()
    })?;

    incular::run(app)?;
    Ok(())
}
"#;
