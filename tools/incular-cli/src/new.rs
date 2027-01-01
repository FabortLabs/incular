//! `cargo incular new` and `cargo incular init`: a counter app with an
//! `Incular.toml`, ready for `cargo incular run` on every platform, or an
//! `Incular.toml` for a package that exists.

use crate::{
    cli::{InitArgs, NewArgs, TemplateArgs},
    config, process,
};
use anyhow::{Context, Result, bail};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

/// The Incular release this tool belongs to, which new apps depend on.
const INCULAR_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The last published version whose facade has no `testing` feature.
const WITHOUT_TESTING: &str = "0.1.6";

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
    /// The app `cargo incular new` creates in `args.path`, its name and id
    /// filled in from the directory name where `args` leaves them out.
    pub fn from_args(args: &NewArgs) -> Result<Self> {
        let package = match &args.template.package_name {
            Some(name) => name.clone(),
            None => directory_name(&args.path)?,
        };
        Self::with_package(package, &args.template)
    }

    /// Validates `package` and fills in the rest from `template`.
    pub fn with_package(package: String, template: &TemplateArgs) -> Result<Self> {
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
        let id = template
            .id
            .clone()
            .unwrap_or_else(|| format!("com.example.{}", process::identifier(&package)));
        config::check_app_id(&id)?;
        let name = template.name.clone().unwrap_or_else(|| title(&package));
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            bail!("--name must be non-empty text on one line");
        }
        let incular_path = template
            .incular_path
            .as_deref()
            .map(|path| {
                // Not `canonicalize`: Cargo takes none of the `\\?\` paths that
                // it makes on Windows.
                std::path::absolute(path)
                    .ok()
                    .filter(|path| path.is_dir())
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
            (AGENTS_FILE, AGENTS_MD.to_owned()),
            (CLIPPY_FILE, CLIPPY_TOML.to_owned()),
            (".gitignore", "/target\n".to_owned()),
        ])
    }

    fn cargo_toml(&self) -> Result<String> {
        let features = "default-features = false, features = [\"controls\", \"material\"]";
        let mut source = format!("version = \"{INCULAR_VERSION}\"");
        let mut patches = String::new();
        if let Some(checkout) = &self.incular_path {
            let facade = checkout.join("crates").join("incular");
            let facade = if facade.join("Cargo.toml").is_file() {
                facade
            } else {
                checkout.clone()
            };
            source = format!("path = {}", toml_string(&process::portable(&facade)));
            patches = checkout_patches(checkout)?;
        }
        let tests = format!(
            "[dev-dependencies]\nincular = {{ {source}, default-features = false, features = \
             [\"testing\"] }}"
        );
        let tests = if self.incular_path.is_none() && INCULAR_VERSION == WITHOUT_TESTING {
            // Cargo refuses a feature that the published crate does not have.
            let tests = tests.replace('\n', "\n# ");
            format!(" They need a release after {WITHOUT_TESTING}.\n# {tests}")
        } else {
            format!("\n{tests}")
        };
        let package = &self.package;
        Ok(format!(
            r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"

[dependencies]
incular = {{ {source}, {features} }}

# `TestApp` and picture tests.{tests}

[features]
default = ["desktop"]
# The native desktop runner (Windows, macOS and Linux).
desktop = ["incular/desktop"]
# The Android and iOS embedders: `cargo incular` builds mobile targets with
# default features off and these on (build.mobile-features in Incular.toml).
mobile = ["incular/mobile"]
# The browser: `cargo incular` builds the web with default features off and
# this on (build.web-features in Incular.toml).
web = ["incular/web"]
# Live code patching while `cargo incular run` serves a debug desktop build.
hot-reload = ["incular/hot-reload"]

[lints.clippy]
# The generated clippy.toml explains risky UI-thread/browser calls.
disallowed_methods = "warn"

# `cargo incular build --dist`: optimized for size, slower to compile.
[profile.dist]
inherits = "release"
opt-level = "s"
lto = "fat"
codegen-units = 1
strip = "symbols"
# A panic then ends the app at once instead of unwinding: about 2 MB smaller.
# panic = "abort"
{patches}"#
        ))
    }

    /// The new app's `Incular.toml`.
    #[must_use]
    pub fn incular_toml(&self) -> String {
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

# `cargo incular package`: installers for Windows, macOS and Linux.
[package]
# A square PNG of 512 pixels or more.
# icon = "icon.png"
category = "Utility"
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

/// The last component of `dir`, which may be `.`.
fn directory_name(dir: &Path) -> Result<String> {
    let absolute =
        std::path::absolute(dir).with_context(|| format!("cannot resolve {}", dir.display()))?;
    absolute
        .components()
        .next_back()
        .and_then(|component| component.as_os_str().to_str())
        .map(str::to_owned)
        .context("the app's directory needs a UTF-8 name")
}

/// Creates the app in `args.path`, which must not exist or be empty.
pub fn create(args: &NewArgs) -> Result<()> {
    let app = NewApp::from_args(args)?;
    let dir = &args.path;
    if std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some()) {
        bail!(
            "{} already exists and is not empty; `cargo incular init {}` sets up a directory \
             that has files",
            dir.display(),
            dir.display()
        );
    }
    for (path, contents) in app.files()? {
        process::write_if_changed(&dir.join(path), contents)?;
    }
    eprintln!("Created {} in {}.", app.name, dir.display());
    workspace_note(dir);
    eprintln!("\nNext:\n\n    cd {}\n{NEXT_STEPS}", dir.display());
    Ok(())
}

/// Makes `args.path` an app. With a `Cargo.toml` there, only an
/// `Incular.toml` is added and the manifest is left as it is; what it
/// still needs is printed. Without one, the counter app is created around
/// any `src/main.rs`, `AGENTS.md`, Clippy configuration and `.gitignore` already there.
pub fn init(args: &InitArgs) -> Result<()> {
    let dir = &args.path;
    if dir.join(config::FILE_NAME).exists() {
        bail!(
            "{} already has an {}; `cargo incular info` shows what it builds",
            dir.display(),
            config::FILE_NAME
        );
    }
    let manifest = dir.join("Cargo.toml");
    if manifest.is_file() {
        let existing = ExistingPackage::read(&manifest)?;
        if let Some(wanted) = &args.template.package_name
            && *wanted != existing.name
        {
            bail!(
                "{} names the package {}, not {wanted}",
                manifest.display(),
                existing.name
            );
        }
        let app = NewApp::with_package(existing.name.clone(), &args.template)?;
        process::write_if_changed(&dir.join(config::FILE_NAME), app.incular_toml())?;
        eprintln!(
            "Added {} for {} to {}.",
            config::FILE_NAME,
            app.name,
            place(&args.path, dir)
        );
        let missing = existing.missing();
        if !missing.is_empty() {
            eprintln!(
                "\n{} still needs these in its Cargo.toml (merge them into the tables it has):\n",
                existing.name
            );
            for line in missing {
                eprintln!("    {line}");
            }
        }
        eprintln!("\nNext:\n\n{NEXT_STEPS}");
        return Ok(());
    }
    let package = match &args.template.package_name {
        Some(name) => name.clone(),
        None => directory_name(dir)?,
    };
    let app = NewApp::with_package(package, &args.template)?;
    let mut kept = Vec::new();
    for (path, contents) in app.files()? {
        let file = dir.join(path);
        match path {
            "src/main.rs" | AGENTS_FILE | CLIPPY_FILE if file.exists() => kept.push(path),
            CLIPPY_FILE if dir.join(".clippy.toml").exists() => kept.push(".clippy.toml"),
            ".gitignore" if file.exists() => {
                let text = std::fs::read_to_string(&file)
                    .with_context(|| format!("cannot read {}", file.display()))?;
                if !text
                    .lines()
                    .any(|line| matches!(line.trim(), "/target" | "target" | "target/"))
                {
                    let separator = if text.is_empty() || text.ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    };
                    process::write_if_changed(&file, format!("{text}{separator}{contents}"))?;
                }
            }
            _ => process::write_if_changed(&file, contents)?,
        }
    }
    eprintln!("Created {} in {}.", app.name, place(&args.path, dir));
    for path in kept {
        eprintln!("Kept the {path} that was there.");
    }
    workspace_note(dir);
    eprintln!("\nNext:\n\n{NEXT_STEPS}");
    Ok(())
}

/// How `init` names the directory it wrote to: "the current directory" for
/// the default `.`, else the path.
fn place(path: &Path, dir: &Path) -> String {
    if path == Path::new(".") {
        "the current directory".to_owned()
    } else {
        dir.display().to_string()
    }
}

const NEXT_STEPS: &str = "    cargo incular run          # on this computer, like cargo run
    cargo incular hot-run      # the same, patching code edits into the running app
    cargo incular run android  # on a phone or emulator
    cargo incular run web      # in the browser
    cargo incular doctor       # what each platform still needs";

/// Says how to add the app to the workspace around it, which Cargo
/// otherwise refuses to build it in.
fn workspace_note(dir: &Path) {
    let Ok(dir) = std::path::absolute(dir) else {
        return;
    };
    let Some(root) = dir.ancestors().skip(1).find(|ancestor| {
        std::fs::read_to_string(ancestor.join("Cargo.toml"))
            .ok()
            .and_then(|text| text.parse::<toml::Table>().ok())
            .is_some_and(|table| table.contains_key("workspace"))
    }) else {
        return;
    };
    let member = dir
        .strip_prefix(root)
        .map_or(dir.clone(), Path::to_path_buf);
    eprintln!(
        "{} is inside the workspace in {}: add \"{}\" to its [workspace] members, or \
         [workspace] to the app's Cargo.toml to keep it apart.",
        dir.display(),
        root.display(),
        process::portable(&member)
    );
}

/// A package that `init` adds an `Incular.toml` to.
#[derive(Debug)]
pub struct ExistingPackage {
    pub name: String,
    has_incular: bool,
    features: Vec<String>,
}

impl ExistingPackage {
    /// Reads the package's manifest.
    pub fn read(manifest: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(manifest)
            .with_context(|| format!("cannot read {}", manifest.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", manifest.display()))
    }

    /// Parses a `Cargo.toml`.
    pub fn parse(text: &str) -> Result<Self> {
        let table: toml::Table = toml::from_str(text)?;
        let Some(name) = table
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
        else {
            bail!(
                "this Cargo.toml has no [package]; run `cargo incular init` in a member's \
                 directory, or `cargo incular new <dir>` for a new app"
            );
        };
        let has_incular = table
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .is_some_and(|dependencies| {
                dependencies.iter().any(|(key, value)| {
                    key == "incular"
                        || value.get("package").and_then(toml::Value::as_str) == Some("incular")
                })
            });
        let features = table
            .get("features")
            .and_then(toml::Value::as_table)
            .map(|features| features.keys().cloned().collect())
            .unwrap_or_default();
        Ok(Self {
            name: name.to_owned(),
            has_incular,
            features,
        })
    }

    /// The `Cargo.toml` lines the package lacks to build on every platform
    /// and hot reload.
    #[must_use]
    pub fn missing(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.has_incular {
            lines.push("[dependencies]".to_owned());
            lines.push(format!(
                "incular = {{ version = \"{INCULAR_VERSION}\", default-features = false, \
                 features = [\"controls\", \"material\"] }}"
            ));
        }
        let wanted = [
            ("default", "default = [\"desktop\"]"),
            ("desktop", "desktop = [\"incular/desktop\"]"),
            ("mobile", "mobile = [\"incular/mobile\"]"),
            ("web", "web = [\"incular/web\"]"),
            ("hot-reload", "hot-reload = [\"incular/hot-reload\"]"),
        ];
        let absent: Vec<&str> = wanted
            .iter()
            .filter(|(feature, _)| !self.features.iter().any(|have| have == feature))
            .map(|(_, line)| *line)
            .collect();
        if !absent.is_empty() {
            lines.push("[features]".to_owned());
            lines.extend(absent.into_iter().map(str::to_owned));
        }
        lines
    }
}

/// What coding agents read before they work on the app.
const AGENTS_FILE: &str = "AGENTS.md";
/// Agents load it into every session, so keep it short. The facade's
/// `agents_guide` test runs its Rust example.
const AGENTS_MD: &str = include_str!("templates/AGENTS.md");

const CLIPPY_FILE: &str = "clippy.toml";
const CLIPPY_TOML: &str = include_str!("templates/clippy.toml");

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
