//! `cargo incular size`: what makes a built app big.
//!
//! It builds the app the way `build` does, and the program once more with the
//! names of its functions left in. Those say which crate each function comes
//! from. Fonts, dictionaries and other files that crates embed have no name in
//! a program, so the lists of files that the compiler leaves beside each crate
//! are looked up in it.

mod archive;
mod embedded;
mod linker_map;
mod parts;
mod program;
mod report;

pub use embedded::EmbeddedFiles;
pub use linker_map::LinkerMap;
pub use parts::{PARTS, Part};
pub use program::crate_of;
pub use report::{Crate, Entry, File, Function, Program, Removable, Report, Section};

use crate::{
    android,
    cli::{Platform, SizeArgs},
    desktop, ios, process,
    project::{Profile, Project},
    web,
};
use anyhow::{Context, Result, bail};
use std::{ffi::OsString, fs, path::Path};

/// Runs `cargo incular size`.
pub fn run(args: &SizeArgs) -> Result<()> {
    // Read first: it may be the file that `--json` replaces.
    let before = args.compare.as_deref().map(Report::read).transpose()?;
    let report = match &args.file {
        Some(path) => inspect(path)?,
        None => build(args)?,
    };
    print!("{report}");
    if let (Some(before), Some(path)) = (before, &args.compare) {
        print!("\n{}", report.since(&before, &path.display().to_string()));
    }
    if let Some(path) = &args.json {
        let json = serde_json::to_vec_pretty(&report)?;
        process::write_if_changed(path, json)?;
        eprintln!("note: the whole report is in {}", path.display());
    }
    Ok(())
}

/// Reports on a program, an `.apk`, `.aab` or `.ipa`, or a folder with a
/// program in it, such as a web app or an `.app`.
pub fn inspect(path: &Path) -> Result<Report> {
    inspect_with(path, &EmbeddedFiles::default(), None)
}

/// [`inspect`], where `named` is the program in the package once more, with
/// the names of its functions.
fn inspect_with(path: &Path, files: &EmbeddedFiles, named: Option<&Path>) -> Result<Report> {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = name.to_string_lossy().into_owned();
    if path.is_dir() {
        let folder = archive::Folder::open(path)?;
        let (entries, program) = (folder.entries()?, folder.program()?);
        let size = entries.iter().map(|entry| entry.compressed).sum();
        let program = package_program(program, files, named)?;
        return Ok(Report::of_package(name, size, entries, program));
    }
    let bytes = read(path)?;
    if let Some(archive) = archive::Zip::open(&bytes)? {
        let program = package_program(archive.program()?, files, named)?;
        let size = bytes.len() as u64;
        return Ok(Report::of_package(name, size, archive.entries(), program));
    }
    let map = fs::read_to_string(path.with_extension("map")).ok();
    let program = program::inspect(name.clone(), &bytes, map.as_deref(), files)
        .with_context(|| format!("cannot look into {}", path.display()))?;
    Ok(Report::of_program(name, program))
}

/// Looks into the program of a package, or into `named` in its place.
fn package_program(
    found: Option<(String, Vec<u8>)>,
    files: &EmbeddedFiles,
    named: Option<&Path>,
) -> Result<Option<Program>> {
    let Some((name, bytes)) = found else {
        return Ok(None);
    };
    let Some(named) = named else {
        return program::inspect(name, &bytes, None, files).map(Some);
    };
    let mut program = program::inspect(name, &read(named)?, None, files)?;
    // What matters is whether the package has names, not that this one does.
    program.names = program::names(&bytes)?;
    Ok(Some(program))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

/// Builds the app, and its program with names, and reports on them.
fn build(args: &SizeArgs) -> Result<Report> {
    let platform = args.platform.unwrap_or(Platform::Desktop);
    if args.abi.is_some() && platform != Platform::Android {
        bail!("--abi is for Android builds");
    }
    let project = Project::find(&args.which.selection())?;
    let profile = if args.dist {
        Profile::Dist
    } else {
        Profile::Release
    };
    let features = args.features.as_deref();
    let files = |program: &Path| {
        project
            .libraries_of(program)
            .map_or_else(EmbeddedFiles::default, |libraries| {
                EmbeddedFiles::find(&libraries, project.workspace_root())
            })
    };
    match platform {
        Platform::Desktop => {
            let map = project.generated_dir("size").join("program.map");
            let mut rustc: Vec<OsString> = vec!["-C".into(), "strip=none".into()];
            // Windows' linker keeps names out of programs, but lists them.
            if cfg!(target_env = "msvc") {
                process::write_if_changed(&map, "")?;
                let mut argument = OsString::from("link-arg=/MAP:");
                argument.push(&map);
                rustc.extend(["-C".into(), argument]);
            }
            let program = desktop::compile_with(&project, profile, features, &rustc)?.executable;
            let map = fs::read_to_string(&map).ok();
            let name = project.target.name().to_owned();
            let bytes = read(&program)?;
            let program = program::inspect(name.clone(), &bytes, map.as_deref(), &files(&program))?;
            Ok(Report::of_program(name, program))
        }
        Platform::Android => {
            let sdk = android::Sdk::find()?;
            let abi = args.abi.unwrap_or(project.config.android.abis[0]);
            let package = android::PackageKind::Apk;
            let apk = android::build(&project, &sdk, profile, features, &[abi], package)?;
            let library = android::library_with_names(&project, &sdk, profile, features, abi)?;
            inspect_with(&apk, &files(&library), Some(&library))
        }
        Platform::Ios => {
            let app = ios::build(&project, profile, features, ios::Destination::Device)?;
            let program = ios::program_with_names(&project, profile, features)?;
            inspect_with(&app, &files(&program), Some(&program))
        }
        Platform::Web => {
            let site = web::build(&project, profile, features, web::Purpose::Publish)?;
            let program = web::program_with_names(&project, profile, features)?;
            inspect_with(
                &site,
                &files(&web::module(&project, profile)),
                Some(&program),
            )
        }
    }
}
