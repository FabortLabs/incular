//! Retain release symbol files by app version and linked build identity.
//! Symbolization stays local: no crash or symbols are sent to a service.
pub mod archive;
mod bundle;
mod identity;
pub mod report;
mod tools;

use crate::{
    cli::SymbolizeArgs,
    project::{Profile, Project},
};
use anyhow::{Context, Result, bail};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

pub use archive::Strip;

pub fn enabled(profile: Profile) -> bool {
    profile != Profile::Debug
        && std::env::var_os("INCULAR_SYMBOLS").is_none_or(|value| value != "0")
}

fn profile_variable(profile: Profile, suffix: &str) -> String {
    format!(
        "CARGO_PROFILE_{}_{suffix}",
        profile.dir().to_ascii_uppercase()
    )
}

/// Build one linked image with debug info, then split symbols from that very
/// image. A separately recompiled "symbol build" might have different PCs.
pub fn configure(command: &mut Command, profile: Profile, web: bool) {
    if enabled(profile) {
        command.env(profile_variable(profile, "STRIP"), "none").env(
            profile_variable(profile, "DEBUG"),
            if web { "0" } else { "2" },
        );
    }
}

pub fn root(project: &Project) -> PathBuf {
    use sha2::{Digest, Sha256};
    // The dot-prefixed reserved directory cannot collide with an app binary
    // named "symbols", so ordinary per-app clean never deletes this store.
    let target = project.target.name();
    let key = identity::hex(&Sha256::digest(target.as_bytes())[..8]);
    project
        .generated_root()
        .join(".symbols")
        .join(&project.config.id)
        .join(format!("{}-{key}", crate::process::identifier(target)))
}

/// Preserve the usual release/dist strip policy (release leaves function
/// names; dist strips symbols), also honoring an explicit Cargo env override.
pub fn strip(project: &Project, profile: Profile) -> Strip {
    let explicit = std::env::var(profile_variable(profile, "STRIP")).ok();
    let mut manifest = project.manifest.clone();
    for ancestor in project.dir.ancestors() {
        let candidate = ancestor.join("Cargo.toml");
        if let Ok(text) = fs::read_to_string(&candidate)
            && let Ok(value) = text.parse::<toml::Value>()
            && value.get("workspace").is_some()
        {
            manifest = candidate;
            break;
        }
    }
    let configured = fs::read_to_string(manifest)
        .ok()
        .and_then(|text| text.parse::<toml::Value>().ok())
        .and_then(|value| {
            let strip = value.get("profile")?.get(profile.dir())?.get("strip")?;
            strip
                .as_str()
                .map(str::to_owned)
                .or_else(|| strip.as_bool().map(|on| on.to_string()))
        });
    match explicit.or(configured).as_deref() {
        Some("symbols" | "true") => Strip::Symbols,
        Some("none" | "false" | "debuginfo") => Strip::Debug,
        _ if profile == Profile::Dist => Strip::Symbols,
        _ => Strip::Debug,
    }
}

/// Archive actual native image symbols and return a stripped copy with the
/// same basename, outside Cargo's build cache.
pub fn native_artifact(
    project: &Project,
    profile: Profile,
    image: &Path,
    strip: Strip,
    objcopy: Option<&Path>,
) -> Result<PathBuf> {
    if !enabled(profile) {
        return Ok(image.to_path_buf());
    }
    let archived = archive::store(&root(project), &project.config.version, image, objcopy)?;
    let shipped = archive::stripped_copy(
        image,
        &project.generated_dir("symbolized"),
        &archived,
        strip,
        objcopy,
    )?;
    eprintln!(
        "note: symbols {} for {} archived in {}",
        archived.id(),
        archived.version(),
        archived.directory().display()
    );
    Ok(shipped)
}

/// Keep the actual post-bindgen module names and exact hash. A raw Cargo wasm
/// has different function indices; never use it to decode browser stacks.
pub fn web_artifact(project: &Project, profile: Profile, module: &Path, site: &Path) -> Result<()> {
    if enabled(profile) {
        let archived = archive::store(&root(project), &project.config.version, module, None)?;
        let manifest =
            serde_json::json!({"version": archived.version(), "build_id": archived.id()});
        crate::process::write_if_changed(
            &site.join("incular-build.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        eprintln!(
            "note: browser symbols {} for {} archived in {}",
            archived.id(),
            archived.version(),
            archived.directory().display()
        );
    }
    Ok(())
}

pub fn run(args: &SymbolizeArgs) -> Result<()> {
    let project = Project::find(&args.which.selection())?;
    let mut text = String::new();
    fs::File::open(&args.file)
        .with_context(|| format!("cannot open {}", args.file.display()))?
        .take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .context("crash report must be local UTF-8 text")?;
    if text.len() > 1024 * 1024 {
        bail!("crash report exceeds 1 MiB");
    }
    let report = report::parse(&text)?;
    let result = report::symbolize(&root(&project), &report);
    print!("{}", result.text);
    if result.unresolved != 0 {
        bail!(
            "{} frame(s) unresolved; no alternate build ID was used",
            result.unresolved
        );
    }
    Ok(())
}

pub fn build_id(path: &Path) -> Result<String> {
    Ok(identity::parse(&identity::image(path)?)?.id)
}

pub fn verify_android_bundle(path: &Path, library: &str, ids: &[(String, String)]) -> Result<()> {
    bundle::verify(path, library, ids)
}

pub fn copy_native_if_changed(from: &Path, to: &Path) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(to) {
        if !meta.file_type().is_file() {
            bail!(
                "generated native output must be a regular file: {}",
                to.display()
            );
        }
        if identity::digest(from)? == identity::digest(to)? {
            return Ok(());
        }
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = to.parent().context("generated library has no directory")?;
    let staging = tempfile::Builder::new()
        .prefix(".library-")
        .tempfile_in(parent)?;
    fs::copy(from, staging.path())?;
    staging.persist(to)?;
    Ok(())
}

/// Relocating a standalone desktop binary must not break native libraries
/// loaded beside it. Copy actual adjacent libraries, not arbitrary files, and
/// never follow links outside Cargo's output directory. Installer warnings
/// still inspect the original Cargo artifact before relocation.
pub fn copy_runtime_libraries(from: &Path, to: &Path) -> Result<()> {
    let (Some(source), Some(destination)) = (from.parent(), to.parent()) else {
        return Ok(());
    };
    if source == destination {
        return Ok(());
    }
    let canonical_source = source.canonicalize()?;
    let canonical_image = from.canonicalize()?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if ![".dll", ".dylib", ".so"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
            && !lower.contains(".so.")
        {
            continue;
        }
        let path = entry.path();
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if canonical == canonical_image
            || destination.join(&name) == to
            || !canonical.starts_with(&canonical_source)
            || !canonical.is_file()
        {
            continue;
        }
        let mut magic = [0; 4];
        if fs::File::open(&canonical)?.read_exact(&mut magic).is_err() {
            continue;
        }
        // No copying a secret or unrelated text file merely named .dll.
        if magic.starts_with(b"MZ")
            || magic == *b"\x7fELF"
            || matches!(
                magic,
                [0xFE, 0xED, 0xFA, 0xCE]
                    | [0xFE, 0xED, 0xFA, 0xCF]
                    | [0xCE, 0xFA, 0xED, 0xFE]
                    | [0xCF, 0xFA, 0xED, 0xFE]
                    | [0xCA, 0xFE, 0xBA, 0xBE]
                    | [0xBE, 0xBA, 0xFE, 0xCA]
            )
        {
            copy_native_if_changed(&canonical, &destination.join(name))?;
        }
    }
    Ok(())
}
